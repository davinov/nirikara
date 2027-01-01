//! Sound glow: a soft, prismatic light that rises from the bottom of each
//! screen while sound plays. It sits on niri's bottom layer: in front of the
//! background, behind the windows. A shader draws it; it costs nothing while
//! silent, because its windows hide.

use gtk::prelude::*;
use gtk::{gdk, glib};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use nirikara_core::{Module, Observable, Registry, Shell, cmd};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

pub const MODULE: Module = Module { id: "glow", title: "Sound Glow", icon: "audio-x-generic-symbolic", description: "A soft light at the bottom of the screen that moves with the sound.", start, prefs: |_| {} };

/// Its own name, so the niri blur rule for the glass does not match it.
const NAMESPACE: &str = "nirikara-glow";
/// A band above this level is sound, not silence.
const LOUD: f32 = 0.02;
/// The glow fades out after this much silence.
const QUIET: std::time::Duration = std::time::Duration::from_millis(1500);
/// Share of the screen height the glow can rise to.
const HEIGHT: f64 = 0.25;
/// The shader draws at 1/2 of the resolution, a quarter of the pixels. The glow
/// is soft, so the GPU's smooth upscale does not show.
const DOWNSCALE: i32 = 2;
const FRAGMENT: &str = include_str!("glow.frag");

/// A built program: (program, vertex array, uniforms).
type Program = (u32, u32, [i32; 4]);

/// The small texture the shader draws into: (framebuffer, texture, width, height).
type Target = (u32, u32, i32, i32);

/// SAFETY: the area's GL context is current.
unsafe fn target(old: Option<Target>, w: i32, h: i32) -> Target {
    unsafe {
        if let Some(t) = old {
            if (t.2, t.3) == (w, h) {
                return t;
            }
            gl::DeleteFramebuffers(1, &t.0);
            gl::DeleteTextures(1, &t.1);
        }
        let (mut fbo, mut tex) = (0, 0);
        gl::GenTextures(1, &mut tex);
        gl::BindTexture(gl::TEXTURE_2D, tex);
        gl::TexImage2D(gl::TEXTURE_2D, 0, gl::RGBA8 as i32, w, h, 0, gl::RGBA, gl::UNSIGNED_BYTE, std::ptr::null());
        gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::LINEAR as i32);
        gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::LINEAR as i32);
        gl::GenFramebuffers(1, &mut fbo);
        gl::BindFramebuffer(gl::FRAMEBUFFER, fbo);
        gl::FramebufferTexture2D(gl::FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::TEXTURE_2D, tex, 0);
        (fbo, tex, w, h)
    }
}

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    let playing = Observable::new(false);
    watch_streams(&playing);
    // The meter runs only while an app plays sound.
    let levels = crate::sound::levels::shared();
    let l = levels.clone();
    playing.subscribe(move |on| l.want("glow", *on));
    let l = levels.clone();
    nirikara_core::on_drop(move || l.want("glow", false));

    let app = shell.app.clone();
    reg.screen_windows(move |monitor| vec![window(&app, monitor, &playing, &levels)]);
}

/// `playing`: an app has an uncorked output stream. Read again on each stream event.
fn watch_streams(playing: &Rc<Observable<bool>>) {
    let refresh = {
        let playing = Rc::downgrade(playing);
        move || {
            let playing = playing.clone();
            nirikara_core::spawn(async move {
                let out = cmd::run(&["pactl", "-f", "json", "list", "sink-inputs"]).await.unwrap_or_default();
                if let Some(p) = playing.upgrade() {
                    p.update(any_uncorked(&out));
                }
            });
        }
    };
    refresh();
    let weak = Rc::downgrade(playing);
    cmd::watch_lines(&["pactl", "subscribe"], move |line| {
        if weak.upgrade().is_none() {
            return false;
        }
        if line.contains("sink-input") {
            refresh();
        }
        true
    });
}

fn any_uncorked(json: &str) -> bool {
    let Ok(Value::Array(streams)) = serde_json::from_str(json) else { return false };
    streams.iter().any(|s| s.get("corked").and_then(Value::as_bool) == Some(false))
}

fn window(
    app: &adw::Application,
    monitor: &gdk::Monitor,
    playing: &Rc<Observable<bool>>,
    levels: &Rc<crate::sound::levels::Levels>,
) -> gtk::Window {
    let area = gtk::GLArea::builder().hexpand(true).vexpand(true).can_target(false).build();
    let w = gtk::Window::builder().application(app).css_classes(["shell"]).child(&area).build();
    w.init_layer_shell();
    w.set_namespace(Some(NAMESPACE));
    w.set_layer(Layer::Bottom);
    w.set_monitor(Some(monitor));
    w.set_keyboard_mode(KeyboardMode::None);
    for edge in [Edge::Bottom, Edge::Left, Edge::Right] {
        w.set_anchor(edge, true);
    }
    w.set_exclusive_zone(-1);
    w.set_default_size(-1, (monitor.geometry().height() as f64 * HEIGHT) as i32);
    // Clicks go through to the desktop.
    w.connect_realize(|w| {
        if let Some(s) = w.surface() {
            s.set_input_region(Some(&gtk::cairo::Region::create()));
        }
    });

    let program: Rc<RefCell<Option<Program>>> = Rc::default();
    let small: Rc<Cell<Option<Target>>> = Rc::default();
    let prog = program.clone();
    area.connect_realize(move |a| {
        a.make_current();
        let built = match a.error() {
            Some(e) => Err(e.to_string()),
            None if let Some(Err(e)) = a.context().map(|c| crate::gl::check_version(&c)) => Err(e),
            None if !crate::gl::load() => Err("cannot load libEGL".into()),
            // SAFETY: the context was just made current.
            None => unsafe { crate::gl::program(FRAGMENT) }.map(|(id, vao)| {
                (id, vao, unsafe { crate::gl::uniforms(id, ["u_size", "u_time", "u_bands", "u_fade"]) })
            }),
        };
        match built {
            Ok(p) => drop(prog.replace(Some(p))),
            Err(e) => eprintln!("glow: no GPU drawing: {e}"),
        }
    });
    let (prog, sm) = (program.clone(), small.clone());
    area.connect_unrealize(move |a| {
        a.make_current();
        // SAFETY: the context was just made current.
        unsafe {
            if let Some((id, vao, _)) = prog.take() {
                gl::DeleteVertexArrays(1, &vao);
                gl::DeleteProgram(id);
            }
            if let Some((fbo, tex, _, _)) = sm.take() {
                gl::DeleteFramebuffers(1, &fbo);
                gl::DeleteTextures(1, &tex);
            }
        }
    });

    // Smoothed state, eased each frame toward the meter and `playing`.
    let shown = Rc::new(Cell::new([0.0f32; 3]));
    let fade = Rc::new(Cell::new(0.0f32));
    let start = Instant::now();
    let (s, f) = (shown.clone(), fade.clone());
    area.connect_render(move |a, _| {
        if let Some((id, vao, [size, time, bands, fade])) = *program.borrow() {
            let scale = a.scale_factor();
            let (w, h) = (a.width() * scale, a.height() * scale);
            let (sw, sh) = ((w / DOWNSCALE).max(1), (h / DOWNSCALE).max(1));
            let b = s.get();
            // SAFETY: GTK makes the context current before `render`.
            unsafe {
                // GTK's own framebuffer, to stretch the small picture into.
                let mut screen = 0;
                gl::GetIntegerv(gl::DRAW_FRAMEBUFFER_BINDING, &mut screen);
                let t = target(small.take(), sw, sh);
                small.set(Some(t));
                gl::BindFramebuffer(gl::FRAMEBUFFER, t.0);
                gl::Viewport(0, 0, sw, sh);
                gl::UseProgram(id);
                gl::BindVertexArray(vao);
                gl::Uniform2f(size, sw as f32, sh as f32);
                gl::Uniform1f(time, start.elapsed().as_secs_f32() % 3600.0);
                gl::Uniform3f(bands, b[0], b[1], b[2]);
                gl::Uniform1f(fade, f.get());
                gl::DrawArrays(gl::TRIANGLES, 0, 3);
                gl::BindFramebuffer(gl::READ_FRAMEBUFFER, t.0);
                gl::BindFramebuffer(gl::DRAW_FRAMEBUFFER, screen as u32);
                gl::BlitFramebuffer(0, 0, sw, sh, 0, 0, w, h, gl::COLOR_BUFFER_BIT, gl::LINEAR);
                gl::BindFramebuffer(gl::FRAMEBUFFER, screen as u32);
            }
        }
        glib::Propagation::Stop
    });

    // Last time the meter heard sound. A stream can play silence (a paused
    // video, a call on mute): then the glow goes away too.
    let heard: Rc<Cell<Option<Instant>>> = Rc::default();
    let on = {
        let (p, h) = (playing.clone(), heard.clone());
        move || p.get() && h.get().is_some_and(|t| t.elapsed() < QUIET)
    };

    // Each frame while shown: ease the values, redraw, and hide once faded out.
    let (l, win, is_on) = (levels.clone(), w.downgrade(), on.clone());
    area.add_tick_callback(move |a, _| {
        let target = l.bands.get();
        let mut b = shown.get();
        b.iter_mut().zip(target).for_each(|(v, t)| *v += (t - *v) * 0.12);
        shown.set(b);
        let on = is_on();
        let next = fade.get() + if on { 0.03 } else { -0.02 };
        fade.set(next.clamp(0.0, 1.0));
        a.queue_render();
        if !on && fade.get() <= 0.0 {
            win.upgrade().into_iter().for_each(|w| w.set_visible(false));
        }
        glib::ControlFlow::Continue
    });
    // Shows the window again when sound comes back.
    let win = w.downgrade();
    levels.bands.subscribe(move |b| {
        if b.iter().any(|v| *v > LOUD) {
            heard.set(Some(Instant::now()));
            if on() {
                win.upgrade().into_iter().for_each(|w| w.set_visible(true));
            }
        }
    });
    w
}

#[cfg(test)]
mod tests {
    #[test]
    fn plays_when_a_stream_is_uncorked() {
        assert!(super::any_uncorked(r#"[{"corked":true},{"corked":false}]"#));
        assert!(!super::any_uncorked(r#"[{"corked":true}]"#));
        assert!(!super::any_uncorked("[]"));
        assert!(!super::any_uncorked("not json"));
    }
}

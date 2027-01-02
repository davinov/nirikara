//! Draws the generative background on the GPU, in a `GLArea`.

use super::generative::{self, Params};
use gtk::prelude::*;
use gtk::glib;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

/// The motion is slow: 15 frames a second look smooth and save power.
const FRAME: Duration = Duration::from_millis(66);

const FRAGMENT: &str = include_str!("generative.frag");

pub(super) struct Program {
    id: u32,
    vao: u32,
    uniforms: [i32; 13],
    /// The custom shader asked for, even when it failed and the built-in one runs.
    pub(super) custom: Option<String>,
}

const UNIFORMS: [&str; 13] = [
    "u_size", "u_count", "u_colors", "u_top", "u_bottom", "u_swirl", "u_phase", "u_wave", "u_glass", "u_hex", "u_time",
    "u_stripes", "u_drift",
];

impl Program {
    /// The custom shader, or the built-in one if there is none or it does not build.
    /// SAFETY (all methods): the area's GL context is current.
    pub(super) unsafe fn new(custom: Option<&str>) -> Result<Self, String> {
        unsafe {
            let built = custom.map(|c| crate::gl::program(c));
            if let Some(Err(e)) = &built {
                eprintln!("background: cannot build the custom shader: {e}");
            }
            let (id, vao) = match built {
                Some(Ok(p)) => p,
                _ => crate::gl::program(FRAGMENT)?,
            };
            let uniforms = crate::gl::uniforms(id, UNIFORMS);
            Ok(Self { id, vao, uniforms, custom: custom.map(String::from) })
        }
    }

    pub(super) unsafe fn draw(&self, p: &Params, width: i32, height: i32) {
        let f = generative::now(p);
        let n = p.colors.len() as i32;
        let [size, count, colors, top, bottom, swirl, phase, wave, glass, hex, time, stripes, drift] = self.uniforms;
        unsafe {
            gl::Viewport(0, 0, width, height);
            gl::UseProgram(self.id);
            gl::BindVertexArray(self.vao);
            gl::Uniform2f(size, width as f32, height as f32);
            gl::Uniform1i(count, n);
            gl::Uniform3fv(colors, n, p.colors.as_ptr().cast());
            gl::Uniform2fv(top, n, f.top.as_ptr().cast());
            gl::Uniform2fv(bottom, n, f.bottom.as_ptr().cast());
            gl::Uniform1f(swirl, p.swirl);
            gl::Uniform4f(phase, f.phase[0], f.phase[1], f.phase[2], f.phase[3]);
            gl::Uniform1f(wave, f.wave);
            gl::Uniform1i(glass, p.hexagons as i32);
            gl::Uniform4fv(hex, f.hex.len() as i32, f.hex.as_ptr().cast());
            gl::Uniform1f(time, f.time);
            gl::Uniform1i(stripes, p.stripes);
            gl::Uniform3f(drift, f.stripes[0], f.stripes[1], f.stripes[2]);
            gl::DrawArrays(gl::TRIANGLES, 0, 3);
        }
    }

    pub(super) unsafe fn delete(&self) {
        unsafe {
            gl::DeleteVertexArrays(1, &self.vao);
            gl::DeleteProgram(self.id);
        }
    }
}

/// The area draws `params` while it holds some, and moves while their speed is above 0
/// and `moving()` says so. Without GL it hides itself, and the background color shows.
pub fn area(params: Rc<RefCell<Option<Params>>>, moving: impl Fn() -> bool + 'static) -> gtk::GLArea {
    let area = gtk::GLArea::builder().hexpand(true).vexpand(true).can_target(false).build();
    let program: Rc<RefCell<Option<Program>>> = Rc::default();

    let prog = program.clone();
    area.connect_realize(move |a| {
        a.make_current();
        let result = match a.error() {
            Some(e) => Err(e.to_string()),
            None if let Some(Err(e)) = a.context().map(|c| crate::gl::check_version(&c)) => Err(e),
            None if !crate::gl::load() => Err("cannot load libEGL".into()),
            // SAFETY: the context was just made current.
            None => unsafe { Program::new(None) },
        };
        match result {
            Ok(p) => drop(prog.replace(Some(p))),
            Err(e) => {
                eprintln!("background: no GPU drawing: {e}");
                let a = a.downgrade();
                glib::idle_add_local_once(move || a.upgrade().into_iter().for_each(|a| a.set_visible(false)));
            }
        }
    });
    let prog = program.clone();
    area.connect_unrealize(move |a| {
        a.make_current();
        if let Some(p) = prog.take() {
            // SAFETY: the context was just made current.
            unsafe { p.delete() };
        }
    });
    let p = params.clone();
    area.connect_render(move |a, _| {
        let mut program = program.borrow_mut();
        if let (Some(prog), Some(params)) = (&*program, &*p.borrow())
            && prog.custom != params.shader
        {
            // SAFETY: GTK makes the context current before `render`.
            unsafe {
                prog.delete();
                *program = Program::new(params.shader.as_deref()).inspect_err(|e| eprintln!("background: {e}")).ok();
            }
        }
        if let (Some(prog), Some(params)) = (&*program, &*p.borrow()) {
            let scale = a.scale_factor();
            // SAFETY: GTK makes the context current before `render`.
            unsafe { prog.draw(params, a.width() * scale, a.height() * scale) };
        }
        glib::Propagation::Stop
    });

    let weak = area.downgrade();
    glib::timeout_add_local(FRAME, move || {
        let Some(a) = weak.upgrade() else { return glib::ControlFlow::Break };
        if a.is_mapped() && params.borrow().as_ref().is_some_and(|p| p.speed > 0.0) && moving() {
            a.queue_render();
        }
        glib::ControlFlow::Continue
    });
    area
}

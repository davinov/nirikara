//! Sound: volume and mute, through PipeWire (wpctl).
//! Status icon, volume slider, and the OSD on each change.

mod devices;
mod gallery;
pub mod levels;
mod page;
mod service;
mod streams;

pub use service::*;

use gtk::prelude::*;
use nirikara_core::widgets::slider::Slider;
use nirikara_core::{Module, Registry, Shell};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "sound", title: "Sound", icon: "audio-volume-high-symbolic", description: "The volume and microphone sliders, the volume popup, and a page to pick sound devices.", start, prefs: |_| {} };

pub fn icon(s: Option<AudioState>) -> &'static str {
    match s {
        None => "audio-volume-muted-symbolic",
        Some(s) if s.muted || s.volume <= 0.0 => "audio-volume-muted-symbolic",
        Some(s) if s.volume < 0.34 => "audio-volume-low-symbolic",
        Some(s) if s.volume < 0.67 => "audio-volume-medium-symbolic",
        Some(_) => "audio-volume-high-symbolic",
    }
}

/// The key of the notice for a new output: a newer one replaces it.
pub(crate) const OUTPUT_NOTICE: &str = "audio-output";

/// The symbolic icon of a device, like "audio-headphones-symbolic".
pub(crate) fn output_icon(icon: &str) -> String {
    let name = format!("{icon}-symbolic");
    let theme = gtk::gdk::Display::default().map(|d| gtk::IconTheme::for_display(&d));
    match theme {
        Some(t) if t.has_icon(&name) => name,
        _ => "audio-card-symbolic".into(),
    }
}

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    let audio = Audio::new();
    if nirikara_core::is_fake() {
        gallery::add(&audio, reg);
    }

    // The first call of subscribe is the current state, not a change.
    let started = Cell::new(false);
    let weak = Rc::downgrade(shell);
    audio.state.subscribe(move |a| {
        let (Some(shell), Some(a)) = (weak.upgrade(), a) else { return };
        if started.replace(true) {
            shell.flash_osd(icon(Some(*a)), if a.muted { 0.0 } else { a.volume });
        }
    });

    // The default output changes: a headset connects, or a device goes away.
    // Show the new one. Not when the user picked it in the Sound page.
    let last = RefCell::new(audio.devices.get().default_output);
    let (weak, au) = (Rc::downgrade(shell), Rc::downgrade(&audio));
    audio.devices.subscribe(move |d| {
        let (Some(shell), Some(au)) = (weak.upgrade(), au.upgrade()) else { return };
        // Wait until the new output is in the list: we need its name.
        let Some(out) = d.outputs.iter().find(|o| o.name == d.default_output) else { return };
        let before = last.replace(out.name.clone());
        if before.is_empty() || before == out.name || au.take_picked(&out.name) {
            return;
        }
        shell.flash_notice(OUTPUT_NOTICE, &output_icon(&out.icon), &out.title);
    });

    let au = audio.clone();
    reg.status_icon(move |_| {
        let img = gtk::Image::new();
        let i = img.clone();
        au.state.subscribe(move |a| {
            i.set_visible(a.is_some());
            i.set_icon_name(Some(icon(*a)));
        });
        // Scroll to change the volume, right click to mute; a left click still opens quick settings.
        let scroll = gtk::EventControllerScroll::new(
            gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE,
        );
        let a = au.clone();
        scroll.connect_scroll(move |_, _, dy| {
            if let Some(s) = a.state.get() {
                a.set_volume((s.volume - 0.05 * dy).clamp(0.0, 1.0));
            }
            gtk::glib::Propagation::Stop
        });
        img.add_controller(scroll);
        let right = gtk::GestureClick::builder().button(gtk::gdk::BUTTON_SECONDARY).build();
        let a = au.clone();
        right.connect_released(move |_, _, _, _| a.toggle_mute());
        img.add_controller(right);
        img.upcast()
    });

    reg.find_quick_page("Sound Devices", "sound audio volume speakers headphones microphone output input", "audio-speakers-symbolic", "sound");
    let au = audio.clone();
    reg.quick_page("sound", move |ctx| {
        crate::with_settings_link(page::page(&au, ctx.quick_page_opener("main")), ctx, "Sound Settings", "sound")
    });

    reg.quick_slider(move |ctx| {
        let volume = Slider::new("audio-volume-high-symbolic", "Volume");
        nirikara_core::widgets::name(&volume.icon, "Mute");
        volume.add_arrow("Sound Devices", ctx.quick_page_opener("sound"));
        let a = audio.clone();
        volume.on_change(move |v| a.set_volume(v));
        let a = audio.clone();
        volume.icon.connect_clicked(move |_| a.toggle_mute());
        let v = volume.clone();
        audio.state.subscribe(move |a| {
            v.root.set_visible(a.is_some());
            v.icon.set_icon_name(icon(*a));
            if let Some(a) = a {
                let muted = if a.muted { gtk::AccessibleTristate::True } else { gtk::AccessibleTristate::False };
                v.icon.update_state(&[gtk::accessible::State::Pressed(muted)]);
                v.set(a.volume);
            }
        });
        volume.root.upcast()
    });
}

//! Sound: volume and mute, through PipeWire (wpctl).
//! Status icon, volume slider, and the OSD on each change.

mod devices;
mod gallery;
pub mod levels;
mod page;
mod service;

pub use service::*;

use gtk::prelude::*;
use niri_shell_core::widgets::slider::Slider;
use niri_shell_core::{Module, Registry, Shell};
use std::cell::Cell;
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

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    let audio = Audio::new();
    if niri_shell_core::is_fake() {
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

    let au = audio.clone();
    reg.status_icon(move |_| {
        let img = gtk::Image::new();
        let i = img.clone();
        au.state.subscribe(move |a| {
            i.set_visible(a.is_some());
            i.set_icon_name(Some(icon(*a)));
        });
        img.upcast()
    });

    let au = audio.clone();
    reg.quick_page("sound", move |ctx| page::page(&au, ctx.quick_page_opener("main")).upcast());

    reg.quick_slider(move |ctx| {
        let volume = Slider::new("audio-volume-high-symbolic");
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
                v.set(a.volume);
            }
        });
        volume.root.upcast()
    });
}

//! Security key: a key icon in the island while a YubiKey or another security
//! key waits for a touch. `yubikey-touch-detector` finds the waits.

mod service;

pub use service::*;

use adw::prelude::*;
use nirikara_core::{Module, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module {
    id: "security_key",
    title: "Security Key",
    icon: "dialog-password-symbolic",
    description: "A key icon in the island while a security key waits for a touch. Needs yubikey-touch-detector.",
    start,
    prefs: |_| {},
};

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    let key = SecurityKey::new();
    if nirikara_core::is_fake() {
        let st = key.state.clone();
        let knob = nirikara_core::knobs::switch("Security key waits for a touch", false, move |on| {
            st.update(Waiting { u2f: on, ..Waiting::default() });
        });
        // The story turns it on too: keep the switch in step.
        let k = knob.clone();
        key.state.subscribe(move |w| k.set_active(w.any()));
        reg.gallery_row("hardware", "", &knob);
        let k = key.clone();
        reg.gallery_story("Island: security key", move |_| k.state.update(Waiting { gpg: true, ..Waiting::default() }));
    }
    reg.status_zone(None, move |_| {
        let text = "Security key: touch to confirm";
        let img = gtk::Image::builder().icon_name("dialog-password-symbolic").css_classes(["accent"]).tooltip_text(text).build();
        nirikara_core::widgets::name(&img, text);
        let i = img.clone();
        key.state.subscribe(move |w| i.set_visible(w.any()));
        img.upcast()
    });
}

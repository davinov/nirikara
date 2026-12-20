//! Gallery: a dock that waits for approval, without boltd.

use super::{Device, PAGE, Prompt, Thunderbolt};
use nirikara_core::Registry;
use std::rc::Rc;

fn dock() -> Device {
    Device {
        path: "/org/freedesktop/bolt/devices/fake_dock".into(),
        uid: "fake-dock".into(),
        name: "ThinkPad Thunderbolt 4 Dock".into(),
        vendor: "Lenovo".into(),
        status: "connected".into(),
        stored: false,
    }
}

/// Gallery: boltd authorizes the device after a second.
pub(super) fn fake_allow(tb: &Thunderbolt, uid: &str) {
    let (weak, uid) = (tb.me.clone(), uid.to_string());
    gtk::glib::timeout_add_seconds_local_once(1, move || {
        let Some(tb) = weak.upgrade() else { return };
        let mut list = tb.devices.get();
        list.iter_mut().filter(|d| d.uid == uid).for_each(|d| d.status = "authorized".into());
        tb.set_devices(list);
        tb.done(&uid);
    });
}

pub fn add(tb: &Rc<Thunderbolt>, reg: &mut Registry) {
    let t = tb.clone();
    reg.gallery_story("Thunderbolt: new device", move |i| {
        // From the start: no question left from another story.
        t.prompt.set(None);
        t.set_devices(Vec::new());
        t.set_devices(vec![dock()]);
        i.show(PAGE);
    });
    let t = tb.clone();
    reg.gallery_story("Thunderbolt: not allowed", move |i| {
        t.set_devices(vec![dock()]);
        t.prompt.set(Some(Prompt { device: dock(), busy: false, error: "Not authorized.".into() }));
        i.show(PAGE);
    });
}

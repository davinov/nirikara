//! Gallery: a drive knob, and a story for a drive being plugged in.

use super::{Drive, Drives};
use adw::prelude::*;
use nirikara_core::Registry;
use nirikara_core::knobs::{Apply, on_enable, on_switch, section, switch_row};
use std::rc::Rc;

pub fn add(drives: &Rc<Drives>, reg: &mut Registry) {
    let usb = Drive { block: "/fake/sdb1".into(), drive: "/fake/usb".into(), name: "USB Stick".into(), mount: None };
    let row = section("Removable Drive");
    let mounted = switch_row("Mounted", true);
    row.add_row(&mounted);
    let (r, m, st, u) = (row.clone(), mounted.clone(), drives.list.clone(), usb.clone());
    let apply: Apply = Rc::new(move || {
        let mount = m.is_active().then(|| "/run/media/me/USB".to_string());
        st.update(if r.enables_expansion() { vec![Drive { mount, ..u.clone() }] } else { Vec::new() });
    });
    apply();
    on_enable(&row, &apply);
    on_switch(&mounted, &apply);
    reg.gallery_row("hardware", "", &row);
    let d = drives.clone();
    reg.gallery_story("Island: drive plugged in", move |_| {
        d.list.update(vec![usb.clone()]);
        d.plugged.set(Some(usb.clone()));
    });
}

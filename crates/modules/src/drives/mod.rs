//! Removable drives (UDisks2): a notification to open or eject a drive
//! when it is plugged in, and an eject button while one is mounted.

mod service;

pub use service::*;

use adw::prelude::*;
use nirikara_core::knobs::{Apply, on_enable, on_switch, section, switch_row};
use nirikara_core::{Module, Registry, Shell};
use std::cell::RefCell;
use std::rc::Rc;

pub const MODULE: Module = Module {
    id: "drives",
    title: "Removable Drives",
    icon: "drive-removable-media-symbolic",
    description: "A notification to open or eject a USB drive or SD card when you plug it in.",
    start,
    prefs: |_| {},
};

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    let drives = Drives::new();
    if nirikara_core::is_fake() {
        gallery(&drives, reg);
    }

    // The notification goes through the notifications module: none while it is off.
    // (drive block, notification id) of the notifications on screen.
    let shown: Rc<RefCell<Vec<(String, u32)>>> = Rc::default();
    let (d, sh) = (drives.clone(), shown.clone());
    drives.plugged.subscribe(move |drive| {
        let (Some(drive), Some(notes)) = (drive.clone(), crate::notifications::current()) else { return };
        let (d, block, name) = (d.clone(), drive.block.clone(), drive.name.clone());
        let actions = [("open", "Open"), ("eject", "Eject")];
        let id =
            notes.post("Drives", "drive-removable-media-symbolic", &name, "Drive connected", &actions, move |key| {
                match key {
                    "open" => d.open(&drive),
                    _ => d.eject(&drive),
                }
            });
        sh.borrow_mut().push((block, id));
    });
    // A drive that goes away takes its notification with it.
    drives.list.subscribe(move |l| {
        let Some(notes) = crate::notifications::current() else { return };
        let gone: Vec<_> =
            shown.borrow().iter().filter(|(b, _)| !l.iter().any(|x| &x.block == b)).map(|s| s.1).collect();
        shown.borrow_mut().retain(|(_, id)| !gone.contains(id));
        for id in gone {
            if notes.list.get().iter().any(|n| n.id == id) {
                notes.close(id, crate::notifications::DISMISSED);
            }
        }
    });

    // Shown while a drive is mounted. A click ejects every mounted drive.
    reg.status_zone(None, move |_| {
        let button = gtk::Button::builder().icon_name("media-eject-symbolic").css_classes(["flat"]).build();
        nirikara_core::widgets::name(&button, "Eject");
        let d = drives.clone();
        button.connect_clicked(move |_| {
            let mut done = Vec::new();
            for x in d.list.get().into_iter().filter(|x| x.mount.is_some()) {
                if !done.contains(&x.drive) {
                    d.eject(&x);
                    done.push(x.drive);
                }
            }
        });
        let b = button.clone();
        drives.list.subscribe(move |l| {
            let mounted: Vec<_> = l.iter().filter(|x| x.mount.is_some()).map(|x| x.name.as_str()).collect();
            b.set_visible(!mounted.is_empty());
            let text = format!("Eject {}", mounted.join(", "));
            b.set_tooltip_text(Some(&text));
            nirikara_core::widgets::name(&b, &text);
        });
        button.upcast()
    });
}

/// Gallery: a drive knob, and a story for a drive being plugged in.
fn gallery(drives: &Rc<Drives>, reg: &mut Registry) {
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

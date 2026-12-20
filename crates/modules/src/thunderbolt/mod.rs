//! Thunderbolt and USB4 (boltd): asks before a new device connects. The prompt
//! shows in the island, with the device name, to allow it once or always.

mod gallery;
mod page;
mod service;

pub use service::*;

use nirikara_core::{Module, Registry, Shell, css};
use std::cell::RefCell;
use std::rc::Rc;

pub const PAGE: &str = "thunderbolt";

pub const MODULE: Module = Module {
    id: "thunderbolt",
    title: "Thunderbolt",
    icon: "thunderbolt-symbolic",
    description: "Asks before a new Thunderbolt or USB4 device, like a dock, connects.",
    start,
    prefs: |_| {},
};

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("thunderbolt/style.css"));
    let tb = Thunderbolt::new();
    if nirikara_core::is_fake() {
        gallery::add(&tb, reg);
    }

    // Opens the page for a new question, or for an error. Closes it when the question goes.
    let shell = Rc::downgrade(shell);
    let shown: RefCell<Option<(String, String)>> = RefCell::default();
    tb.prompt.subscribe(move |p| {
        let Some(shell) = shell.upgrade() else { return };
        match p {
            None => {
                shown.replace(None);
                shell.islands().iter().for_each(|i| i.close(PAGE));
            }
            // A password prompt from polkit may hide it: show it again with the result.
            Some(p) if p.busy => {
                shown.replace(None);
            }
            Some(p) => {
                let key = Some((p.device.uid.clone(), p.error.clone()));
                if shown.replace(key.clone()) != key {
                    shell.focused_island().into_iter().for_each(|i| i.show(PAGE));
                }
            }
        }
    });
    reg.page(PAGE, true, move |_| page::build(&tb));
}

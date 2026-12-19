//! Gallery: a knob for the number of workspaces.

use nirikara_core::knobs::spin;
use nirikara_core::niri::fake;
use nirikara_core::{Registry, Shell};
use std::rc::Rc;

pub fn add(shell: &Rc<Shell>, reg: &mut Registry) {
    let niri = shell.niri.state.clone();
    let row = spin("Workspaces", 0.0, 9.0, 1.0, 4.0, move |v| {
        let mut s = niri.get();
        s.workspaces = fake::workspaces(v as u8);
        niri.update(s);
    });
    reg.gallery_row("shell", "Wings", &row);
}

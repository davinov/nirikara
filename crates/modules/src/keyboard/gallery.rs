//! Gallery: a number of fake layouts. One layout hides the label.

use nirikara_core::knobs::spin;
use nirikara_core::niri::fake;
use nirikara_core::{Registry, Shell};
use std::rc::Rc;

pub fn add(shell: &Rc<Shell>, reg: &mut Registry) {
    let niri = shell.niri.state.clone();
    let row = spin("Keyboard Layouts", 0.0, fake::LAYOUTS.len() as f64, 1.0, 2.0, move |v| {
        let mut s = niri.get();
        s.keyboard = fake::keyboard(v as usize);
        niri.update(s);
    });
    reg.gallery_row("hardware", "", &row);
}

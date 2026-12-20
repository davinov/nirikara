//! Gallery: a few windows of common apps, and whether one is under the dock.

use nirikara_core::knobs::{spin, switch};
use nirikara_core::niri::fake;
use nirikara_core::{Observable, Registry, Shell};
use std::rc::Rc;

pub fn add(shell: &Rc<Shell>, reg: &mut Registry, cover: &Rc<Observable<bool>>) {
    let niri = shell.niri.state.clone();
    let set = move |v: f64| {
        let mut s = niri.get();
        s.windows = fake::windows(v as usize);
        niri.update(s);
    };
    reg.gallery_row("shell", "Dock", &spin("Open Windows", 0.0, 8.0, 1.0, 3.0, set));
    let c = cover.clone();
    reg.gallery_row("shell", "Dock", &switch("A Window Has the Focus", false, move |on| c.update(on)));
}

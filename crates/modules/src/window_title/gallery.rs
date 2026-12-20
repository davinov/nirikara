//! Gallery: the first window is in view, with a short or a long title.

use nirikara_core::knobs::switch;
use nirikara_core::niri::fake;
use nirikara_core::{Registry, Shell};
use std::rc::Rc;

pub fn add(shell: &Rc<Shell>, reg: &mut Registry) {
    let niri = shell.niri.state.clone();
    let set = move |long: bool| {
        let mut s = niri.get();
        let Some(ws) = s.workspaces.iter_mut().find(|w| w.is_active) else { return };
        ws.active_window_id = Some(1);
        let id = ws.id;
        if let Some(w) = s.windows.iter_mut().find(|w| w.id == 1) {
            w.workspace_id = Some(id);
            w.title = Some(if long { "Quarterly report — final version (2) — reviewed by the whole team.odt" } else { fake::TITLE }.into());
        }
        niri.update(s);
    };
    reg.gallery_row("shell", "Wings", &switch("Long Window Title", false, set));
}

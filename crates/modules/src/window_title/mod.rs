//! The title of the window in view, with its app icon, in the top-left wing.
//! Each screen shows the active window of its own workspace.

use adw::prelude::*;
use nirikara_core::knobs::switch;
use nirikara_core::layer::Side;
use nirikara_core::niri::{NiriState, Win};
use nirikara_core::prefs::{Prefs, spin_row, switch_row};
use nirikara_core::{Module, Registry, Shell};
use std::rc::Rc;

use crate::dock::Finder;

pub const MODULE: Module = Module { id: "window-title", title: "Window Title", icon: "focus-windows-symbolic", description: "The title of the window in view, in a wing on the top left.", start, prefs };

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    if nirikara_core::is_fake() {
        gallery(shell, reg);
    }
    let finder = Finder::new();
    reg.wing_item(Side::TopLeft, move |ctx| {
        let icon = gtk::Image::builder().pixel_size(16).build();
        // Two labels that take turns: the stack fades from one title to the next,
        // and its width follows them, like the island between pages.
        let label = || gtk::Label::builder().ellipsize(gtk::pango::EllipsizeMode::End).xalign(0.0).build();
        let labels = gtk::Stack::builder()
            .hhomogeneous(false)
            .interpolate_size(true)
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(200)
            .build();
        labels.add_child(&label());
        labels.add_child(&label());
        let item = gtk::Box::builder().spacing(8).margin_start(10).margin_end(10).build();
        item.append(&icon);
        item.append(&labels);
        let (i, l) = (icon.clone(), labels.clone());
        ctx.shell.config.subscribe(move |c| {
            i.set_visible(c.window_title.icon);
            let max = c.window_title.max_length as i32;
            l.observe_children().into_iter().flatten().filter_map(|c| c.downcast::<gtk::Label>().ok()).for_each(|l| l.set_max_width_chars(max));
        });
        let (i, finder, connector) = (item.clone(), finder.clone(), ctx.connector.clone());
        ctx.shell.niri.state.subscribe(move |s| {
            let win = in_view(s, connector.as_deref());
            let title = win.and_then(|w| w.title.as_deref()).filter(|t| !t.is_empty());
            // Hidden with nothing in view: the wing hides with it.
            i.set_visible(title.is_some());
            let Some(title) = title else { return };
            show_title(&labels, title);
            let app = win.and_then(|w| w.app_id.as_deref()).and_then(|id| finder.find(id));
            icon.set_from_gicon(&app.and_then(|a| a.icon()).unwrap_or_else(|| gtk::gio::ThemedIcon::new("application-x-executable-symbolic").upcast()));
        });
        item.upcast()
    });
}

fn prefs(p: &mut Prefs) {
    let w = p.config.window_title.clone();
    let length = spin_row("Maximum Length", 10.0, 120.0, 5.0, w.max_length.into(), p.set(|c, v: f64| c.window_title.max_length = v as u32));
    length.set_subtitle("In characters. Longer titles end with an ellipsis");
    p.row("shell", "Appearance", &length);
    let icon = switch_row("App Icon", w.icon, p.set(|c, on: bool| c.window_title.icon = on));
    icon.set_subtitle("The app's icon before the title");
    p.row("shell", "Appearance", &icon);
}

/// Shows `title` in the hidden label of `labels`, which fades in.
fn show_title(labels: &gtk::Stack, title: &str) {
    let shown = labels.visible_child().and_downcast::<gtk::Label>();
    if shown.as_ref().is_some_and(|l| l.label() == title) {
        return;
    }
    let next = labels.observe_children().into_iter().flatten().filter_map(|c| c.downcast::<gtk::Label>().ok()).find(|l| Some(l) != shown.as_ref());
    if let Some(next) = next {
        next.set_label(title);
        labels.set_visible_child(&next);
    }
}

/// The active window of the workspace in view on `connector`.
fn in_view<'a>(s: &'a NiriState, connector: Option<&str>) -> Option<&'a Win> {
    let ws = s.workspaces.iter().find(|w| w.is_active && w.output.as_deref() == connector)?;
    s.windows.iter().find(|w| Some(w.id) == ws.active_window_id)
}

/// Gallery: the first window is in view, with a short or a long title.
fn gallery(shell: &Rc<Shell>, reg: &mut Registry) {
    let niri = shell.niri.state.clone();
    let set = move |long: bool| {
        let mut s = niri.get();
        let Some(ws) = s.workspaces.iter_mut().find(|w| w.is_active) else { return };
        ws.active_window_id = Some(1);
        let id = ws.id;
        if let Some(w) = s.windows.iter_mut().find(|w| w.id == 1) {
            w.workspace_id = Some(id);
            w.title = Some(if long { "Quarterly report — final version (2) — reviewed by the whole team.odt" } else { "Documents" }.into());
        }
        niri.update(s);
    };
    set(false);
    reg.gallery_row("shell", "Wings", &switch("Long Window Title", false, set));
}

#[cfg(test)]
mod tests {
    use super::*;
    use niri_ipc::Workspace;

    fn ws(id: u64, output: &str, active: bool, window: Option<u64>) -> Workspace {
        Workspace { id, idx: id as u8, name: None, output: Some(output.into()), is_urgent: false, is_active: active, is_focused: false, active_window_id: window }
    }

    #[test]
    fn each_screen_shows_its_own_window() {
        let s = NiriState {
            workspaces: vec![ws(1, "DP-1", true, Some(10)), ws(2, "DP-1", false, Some(11)), ws(3, "HDMI-1", true, None)],
            windows: vec![Win { id: 10, ..Default::default() }, Win { id: 11, ..Default::default() }],
            ..Default::default()
        };
        assert_eq!(in_view(&s, Some("DP-1")).map(|w| w.id), Some(10));
        assert!(in_view(&s, Some("HDMI-1")).is_none());
    }
}

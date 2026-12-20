//! niri compositor state (workspaces, focus) through its IPC socket.

use crate::Observable;
use gtk::glib;
use niri_ipc::state::{EventStreamState, EventStreamStatePart};
use niri_ipc::{Action, KeyboardLayouts, Request, Window, Workspace, socket::Socket};
use std::rc::Rc;

pub use niri_ipc::{Action as NiriAction, WorkspaceReferenceArg};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct NiriState {
    /// Sorted by output, then index.
    pub workspaces: Vec<Workspace>,
    pub focused_output: Option<String>,
    /// Sorted by id.
    pub windows: Vec<Win>,
    pub overview: bool,
    /// The layouts set in niri's config, and the current one.
    pub keyboard: Option<KeyboardLayouts>,
}

/// A window, with what the shell uses of it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Win {
    pub id: u64,
    pub app_id: Option<String>,
    pub title: Option<String>,
    pub workspace_id: Option<u64>,
    pub is_focused: bool,
    pub is_floating: bool,
    /// Its tile's place in the workspace's view, and size (logical pixels).
    pub pos: Option<(f64, f64)>,
    pub size: (f64, f64),
    /// The window's own size, without its border (logical pixels).
    pub window_size: (i32, i32),
    /// When it was last focused (seconds, nanoseconds), for "most recent first".
    pub focused_at: Option<(u64, u32)>,
}

impl From<&Window> for Win {
    fn from(w: &Window) -> Self {
        Win {
            id: w.id,
            app_id: w.app_id.clone(),
            title: w.title.clone(),
            workspace_id: w.workspace_id,
            is_focused: w.is_focused,
            is_floating: w.is_floating,
            pos: w.layout.tile_pos_in_workspace_view,
            size: w.layout.tile_size,
            window_size: w.layout.window_size,
            focused_at: w.focus_timestamp.map(|t| (t.secs, t.nanos)),
        }
    }
}

impl NiriState {
    /// Whether the window in view on `connector` fills its screen of `size`: fullscreen.
    /// niri's IPC has no fullscreen flag, so the size tells it. Never in the overview.
    pub fn fullscreen(&self, connector: &str, size: (i32, i32)) -> bool {
        if self.overview {
            return false;
        }
        let Some(ws) = self.workspaces.iter().find(|w| w.is_active && w.output.as_deref() == Some(connector)) else {
            return false;
        };
        // One pixel off: a fractional scale rounds the screen and the window apart.
        let fills = |w: &Win| (w.window_size.0 - size.0).abs() <= 1 && (w.window_size.1 - size.1).abs() <= 1;
        self.windows.iter().find(|w| Some(w.id) == ws.active_window_id).is_some_and(fills)
    }
}

pub struct Niri {
    pub state: Rc<Observable<NiriState>>,
}

impl Niri {
    pub fn new() -> Rc<Self> {
        if crate::is_fake() {
            return Rc::new(Self { state: Observable::new(fake::state()) });
        }
        let state = Observable::new(NiriState::default());
        let (tx, rx) = async_channel::unbounded();
        // The event stream blocks, so it gets its own thread.
        std::thread::spawn(move || {
            let mut socket = match Socket::connect() {
                Ok(s) => s,
                Err(e) => return eprintln!("niri: {e} (is NIRI_SOCKET set?)"),
            };
            if !matches!(socket.send(Request::EventStream), Ok(Ok(_))) {
                return eprintln!("niri: event stream refused");
            }
            let mut read = socket.read_events();
            let mut es = EventStreamState::default();
            while let Ok(event) = read() {
                es.apply(event);
                let mut workspaces: Vec<Workspace> = es.workspaces.workspaces.values().cloned().collect();
                workspaces.sort_by(|a, b| a.output.cmp(&b.output).then(a.idx.cmp(&b.idx)));
                let focused_output = workspaces.iter().find(|w| w.is_focused).and_then(|w| w.output.clone());
                let mut windows: Vec<Win> = es.windows.windows.values().map(Win::from).collect();
                windows.sort_by_key(|w| w.id);
                let state = NiriState { workspaces, focused_output, windows, overview: es.overview.is_open, keyboard: es.keyboard_layouts.keyboard_layouts.clone() };
                if tx.send_blocking(state).is_err() {
                    break;
                }
            }
        });
        let s = state.clone();
        glib::spawn_future_local(async move {
            while let Ok(new) = rx.recv().await {
                s.update(new);
            }
        });
        Rc::new(Self { state })
    }

    /// Sends an action to niri. Runs in a thread: the socket call blocks.
    pub fn action(&self, action: Action) {
        if crate::is_fake() {
            return eprintln!("fake mode: niri action skipped");
        }
        std::thread::spawn(move || {
            let res = Socket::connect().and_then(|mut s| s.send(Request::Action(action)));
            if let Err(e) = res {
                eprintln!("niri: {e}");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_is_the_active_window_filling_the_screen() {
        let ws = Workspace {
            id: 1,
            idx: 1,
            name: None,
            output: Some("eDP-1".into()),
            is_urgent: false,
            is_active: true,
            is_focused: true,
            active_window_id: Some(7),
        };
        let win = |id, window_size| Win { id, window_size, ..Default::default() };
        let mut s = NiriState {
            workspaces: vec![ws],
            windows: vec![win(7, (1646, 1028)), win(8, (800, 600))],
            ..Default::default()
        };
        assert!(s.fullscreen("eDP-1", (1645, 1028)));
        assert!(!s.fullscreen("DP-1", (1645, 1028)));
        s.workspaces[0].active_window_id = Some(8);
        assert!(!s.fullscreen("eDP-1", (1645, 1028)));
        s.workspaces[0].active_window_id = Some(7);
        s.overview = true;
        assert!(!s.fullscreen("eDP-1", (1645, 1028)));
    }
}

/// Gallery: the fake niri state. Each module's knobs change only their own part
/// of it, so the order of the modules does not matter.
pub mod fake {
    use super::{NiriState, Win};
    use niri_ipc::{KeyboardLayouts, Workspace};

    pub const APPS: [&str; 4] = ["org.gnome.Nautilus", "firefox", "org.gnome.Console", "org.gnome.Calculator"];
    /// A title for each app's window, in the same order.
    pub const TITLES: [&str; 4] = [TITLE, "Documentation — Mozilla Firefox", "~/Projects", "Calculator"];
    pub const LAYOUTS: [&str; 4] = ["English (US)", "English (UK)", "French", "German"];
    pub const TITLE: &str = "Documents";

    /// 4 workspaces, 3 windows and 2 keyboard layouts. The first window is in view.
    pub fn state() -> NiriState {
        let mut s = NiriState { workspaces: workspaces(4), windows: windows(3), keyboard: keyboard(2), ..Default::default() };
        s.workspaces[0].active_window_id = Some(1);
        s.windows[0].workspace_id = Some(1);
        s
    }

    /// `count` workspaces on the gallery's screen (no connector), the first one active.
    pub fn workspaces(count: u8) -> Vec<Workspace> {
        let ws = |idx: u8| Workspace {
            id: idx.into(),
            idx,
            name: None,
            output: None,
            is_urgent: false,
            is_active: idx == 1,
            is_focused: idx == 1,
            active_window_id: None,
        };
        (1..=count).map(ws).collect()
    }

    /// `n` windows of common apps, with titles, the first one focused.
    pub fn windows(n: usize) -> Vec<Win> {
        (0..n)
            .map(|i| Win {
                id: i as u64 + 1,
                app_id: Some(APPS[i % APPS.len()].into()),
                title: Some(TITLES[i % TITLES.len()].into()),
                is_focused: i == 0,
                ..Default::default()
            })
            .collect()
    }

    /// The first `n` layouts. None with no layout.
    pub fn keyboard(n: usize) -> Option<KeyboardLayouts> {
        (n > 0).then(|| KeyboardLayouts { names: LAYOUTS[..n].iter().map(|n| n.to_string()).collect(), current_idx: 0 })
    }
}

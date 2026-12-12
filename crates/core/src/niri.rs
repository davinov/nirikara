//! niri compositor state (workspaces, focus) through its IPC socket.

use crate::Observable;
use gtk::glib;
use niri_ipc::state::{EventStreamState, EventStreamStatePart};
use niri_ipc::{Action, Request, Workspace, socket::Socket};
use std::rc::Rc;

pub use niri_ipc::{Action as NiriAction, WorkspaceReferenceArg};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct NiriState {
    /// Sorted by output, then index.
    pub workspaces: Vec<Workspace>,
    pub focused_output: Option<String>,
}

pub struct Niri {
    pub state: Rc<Observable<NiriState>>,
}

impl Niri {
    pub fn new() -> Rc<Self> {
        let state = Observable::new(NiriState::default());
        if crate::is_fake() {
            return Rc::new(Self { state });
        }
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
                if tx.send_blocking(NiriState { workspaces, focused_output }).is_err() {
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

//! Idle time from niri, with ext-idle-notify-v1. GTK does not expose this
//! protocol, so it uses its own Wayland connection, read in its own thread.
//! niri respects idle inhibitors (a video in full screen), so no idle event then.

use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1::{self, ExtIdleNotificationV1};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1;

/// Sends `(timer index, idle)` when a timer fires and when input comes back.
type Events = async_channel::Sender<(usize, bool)>;
/// Where events go: the running lock module's channel, or nowhere.
type Target = Arc<Mutex<Option<Events>>>;

pub struct Idle {
    conn: Connection,
    qh: QueueHandle<State>,
    seat: WlSeat,
    notifier: ExtIdleNotifierV1,
    timers: Mutex<Vec<ExtIdleNotificationV1>>,
    target: Target,
}

struct State(Target);

thread_local! {
    static SHARED: OnceCell<Option<Rc<Idle>>> = const { OnceCell::new() };
}

/// One connection and thread for the whole shell: its thread cannot be stopped,
/// so the lock module reuses it each time it starts.
pub fn shared() -> Option<Rc<Idle>> {
    SHARED.with(|s| s.get_or_init(|| Idle::start().map(Rc::new).map_err(|e| eprintln!("idle: {e}")).ok()).clone())
}

impl Idle {
    fn start() -> Result<Self, String> {
        let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
        let qh = queue.handle();
        let seat = globals.bind(&qh, 1..=1, ()).map_err(|e| e.to_string())?;
        let notifier = globals.bind(&qh, 1..=1, ()).map_err(|e| e.to_string())?;
        let target = Target::default();
        let mut state = State(target.clone());
        std::thread::spawn(move || while queue.blocking_dispatch(&mut state).is_ok() {});
        Ok(Self { conn, qh, seat, notifier, timers: Mutex::new(Vec::new()), target })
    }

    /// Sends the events to `events`, or drops them with `None`.
    pub fn send_to(&self, events: Option<Events>) {
        *self.target.lock().expect("not poisoned") = events;
    }

    /// Replaces the timers, in seconds. 0 is off. Events carry the index.
    pub fn set(&self, seconds: &[u32]) {
        let mut timers = self.timers.lock().expect("not poisoned");
        timers.drain(..).for_each(|t| t.destroy());
        for (i, s) in seconds.iter().enumerate().filter(|(_, s)| **s > 0) {
            timers.push(self.notifier.get_idle_notification(s * 1000, &self.seat, &self.qh, i));
        }
        if let Err(e) = self.conn.flush() {
            eprintln!("idle: {e}");
        }
    }
}

impl Dispatch<ExtIdleNotificationV1, usize> for State {
    fn event(
        state: &mut Self,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let idle = matches!(event, ext_idle_notification_v1::Event::Idled);
        if let Some(tx) = state.0.lock().expect("not poisoned").as_ref() {
            let _ = tx.send_blocking((*index, idle));
        }
    }
}

macro_rules! ignore {
    ($($t:ty, $d:ty);*) => {$(
        impl Dispatch<$t, $d> for State {
            fn event(_: &mut Self, _: &$t, _: <$t as wayland_client::Proxy>::Event, _: &$d, _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
ignore!(wl_registry::WlRegistry, GlobalListContents; WlSeat, (); ExtIdleNotifierV1, ());

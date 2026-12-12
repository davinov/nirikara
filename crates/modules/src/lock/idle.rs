//! Idle time from niri, with ext-idle-notify-v1. GTK does not expose this
//! protocol, so it uses its own Wayland connection, read in its own thread.
//! niri respects idle inhibitors (a video in full screen), so no idle event then.

use std::sync::Mutex;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1::{self, ExtIdleNotificationV1};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1;

/// Sends `(timer index, idle)` when a timer fires and when input comes back.
type Events = async_channel::Sender<(usize, bool)>;

pub struct Idle {
    conn: Connection,
    qh: QueueHandle<State>,
    seat: WlSeat,
    notifier: ExtIdleNotifierV1,
    timers: Mutex<Vec<ExtIdleNotificationV1>>,
}

struct State(Events);

impl Idle {
    pub fn start(events: Events) -> Result<Self, String> {
        let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
        let qh = queue.handle();
        let seat = globals.bind(&qh, 1..=1, ()).map_err(|e| e.to_string())?;
        let notifier = globals.bind(&qh, 1..=1, ()).map_err(|e| e.to_string())?;
        let mut state = State(events);
        std::thread::spawn(move || while queue.blocking_dispatch(&mut state).is_ok() {});
        Ok(Self { conn, qh, seat, notifier, timers: Mutex::new(Vec::new()) })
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
        let _ = state.0.send_blocking((*index, idle));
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

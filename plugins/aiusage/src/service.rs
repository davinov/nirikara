//! Follows the usage while the plugin is on. A thread of its own runs
//! ai-usagebar (it needs tokio and blocks on the network), every few minutes
//! or when asked, and sends each result to the GTK thread.
//!
//! Nothing runs until ai-usagebar's config file exists: the plugin is on by
//! default, and must not read anyone's credentials unless they set it up.

use crate::report::{self, Report};
use gtk::glib;
use gtk::{gio, prelude::*};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::mpsc;
use std::time::Duration;

/// How often to fetch again: `[tray] refresh_minutes` in ai-usagebar's file, like
/// its own tray (5 when not set). Read before each wait, so a change applies at
/// once: the file's monitor wakes the thread. ai-usagebar keeps its own cache,
/// so a page that opens in between gets a cached answer, not a new request.
fn every() -> Duration {
    let minutes = ai_usagebar::config::Config::load().map_or(5, |c| c.tray.refresh_minutes());
    Duration::from_secs(minutes * 60)
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum State {
    #[default]
    Loading,
    /// ai-usagebar's config file does not exist.
    NotSetUp,
    /// ai-usagebar could not make a report at all (a broken config file).
    Failed(String),
    /// `updated`: Unix time.
    Ready { report: Report, updated: i64 },
}

/// ai-usagebar's config file. Shared with its own tools.
pub fn config_path() -> Option<PathBuf> {
    ai_usagebar::config::resolved_path()
}

type Watcher = Box<dyn Fn(&State)>;

pub struct Usage {
    state: RefCell<State>,
    watchers: RefCell<Vec<Watcher>>,
    /// Wakes the thread. Dropping it stops the thread.
    wake: Option<mpsc::Sender<()>>,
    /// Watches the config file: a change fetches again.
    monitor: RefCell<Option<gio::FileMonitor>>,
}

thread_local! {
    static USAGE: RefCell<Weak<Usage>> = RefCell::default();
}

impl Usage {
    /// The shared state: made by the first user, gone with the last one.
    pub fn get() -> Rc<Usage> {
        if let Some(u) = USAGE.with(|u| u.borrow().upgrade()) {
            return u;
        }
        let gallery = nirikara_plugin::is_gallery();
        let (wake, results) = match gallery {
            true => (None, None),
            false => {
                let (wake, rx) = mpsc::channel();
                let (tx, results) = async_channel::bounded(1);
                std::thread::Builder::new()
                    .name("ai-usage".into())
                    .spawn(move || worker(rx, tx))
                    .map_err(|e| eprintln!("aiusage: cannot start: {e}"))
                    .ok();
                (Some(wake), Some(results))
            }
        };
        let usage = Rc::new(Usage {
            state: RefCell::new(if gallery { crate::gallery::state(crate::gallery::initial()) } else { State::Loading }),
            watchers: RefCell::default(),
            wake,
            monitor: RefCell::default(),
        });
        USAGE.with(|u| u.replace(Rc::downgrade(&usage)));
        if let Some(results) = results {
            let weak = Rc::downgrade(&usage);
            glib::spawn_future_local(async move {
                // Ends when the thread stops, which follows the last user.
                while let Ok(state) = results.recv().await {
                    match weak.upgrade() {
                        Some(u) => u.set(state),
                        None => break,
                    }
                }
            });
            if let Some(path) = config_path() {
                let file = gio::File::for_path(path);
                let monitor = file.monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE).ok();
                if let Some(m) = &monitor {
                    let weak = Rc::downgrade(&usage);
                    m.connect_changed(move |_, _, _, event| {
                        use gio::FileMonitorEvent as E;
                        let done = matches!(event, E::ChangesDoneHint | E::Created | E::Deleted | E::MovedIn | E::Renamed);
                        if let (true, Some(u)) = (done, weak.upgrade()) {
                            u.refresh();
                        }
                    });
                }
                usage.monitor.replace(monitor);
            }
        }
        usage
    }

    /// Calls `f` now and on each change. Watchers stay until the plugin turns
    /// off; they hold weak widgets only.
    pub fn watch(&self, f: impl Fn(&State) + 'static) {
        f(&self.state.borrow());
        self.watchers.borrow_mut().push(Box::new(f));
    }

    pub fn state(&self) -> State {
        self.state.borrow().clone()
    }

    pub fn set(&self, state: State) {
        if *self.state.borrow() != state {
            self.state.replace(state);
            let s = self.state.borrow();
            self.watchers.borrow().iter().for_each(|f| f(&s));
        }
    }

    /// Fetches again now (from ai-usagebar's cache when it is recent).
    pub fn refresh(&self) {
        if let Some(wake) = &self.wake {
            let _ = wake.send(());
        }
    }
}

/// The thread: fetch, send, wait for the timer or a wake-up, until the GTK side is gone.
fn worker(wake: mpsc::Receiver<()>, results: async_channel::Sender<State>) {
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => return eprintln!("aiusage: no tokio runtime: {e}"),
    };
    loop {
        let state = match config_path().is_some_and(|p| p.exists()) {
            false => State::NotSetUp,
            true => match rt.block_on(ai_usagebar::report::collect_json()) {
                Ok(json) => match report::parse(&json) {
                    Ok(report) => State::Ready { report, updated: glib::real_time() / 1_000_000 },
                    Err(e) => State::Failed(e),
                },
                Err(e) => State::Failed(e),
            },
        };
        if results.send_blocking(state).is_err() {
            return;
        }
        match wake.recv_timeout(every()) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        // Several wake-ups while it fetched: one more fetch is enough.
        while wake.try_recv().is_ok() {}
    }
}

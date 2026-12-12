//! Starts `niri-gtk-shell-lock`, once at a time, and knows when it holds the lock.

use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// The lock binary: next to the shell (cargo builds, ~/.local/bin), else from PATH.
pub fn exe() -> std::path::PathBuf {
    std::env::current_exe()
        .map(|e| e.with_file_name("niri-gtk-shell-lock"))
        .ok()
        .filter(|e| e.exists())
        .unwrap_or_else(|| "niri-gtk-shell-lock".into())
}

#[derive(Default)]
pub struct Locker {
    child: RefCell<Option<gio::Subprocess>>,
    locked: Cell<bool>,
}

impl Locker {
    /// Locks the screen, unless the lock already runs.
    pub fn lock(self: &Rc<Self>) {
        if self.child.borrow().is_some() {
            return;
        }
        let exe = exe();
        let proc = match gio::Subprocess::newv(&[exe.as_os_str()], gio::SubprocessFlags::STDOUT_PIPE) {
            Ok(p) => p,
            Err(e) => return eprintln!("lock: {e}"),
        };
        let stdout = gio::DataInputStream::new(&proc.stdout_pipe().expect("stdout is piped"));
        self.child.replace(Some(proc));
        let this = self.clone();
        glib::spawn_future_local(async move {
            // It prints "locked" once niri confirms the lock, and exits on unlock.
            while let Ok(Some(line)) = stdout.read_line_utf8_future(glib::Priority::DEFAULT).await {
                if line.trim() == "locked" {
                    this.locked.set(true);
                }
            }
            this.locked.set(false);
            this.child.replace(None);
        });
    }

    /// Locks, and waits until the lock holds (at most 3 s), for before sleep.
    pub async fn lock_and_wait(self: &Rc<Self>) {
        self.lock();
        for _ in 0..60 {
            // No child: another lock already holds the screen (the new one exited), or it failed to start.
            if self.locked.get() || self.child.borrow().is_none() {
                return;
            }
            glib::timeout_future(Duration::from_millis(50)).await;
        }
        eprintln!("lock: not locked after 3 s, sleeping anyway");
    }
}

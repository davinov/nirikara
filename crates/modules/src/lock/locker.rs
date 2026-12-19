//! Starts `nirikara-lock`, once at a time, and knows when it holds the lock.

use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use nirikara_config::Config;
use nirikara_core::{Observable, Scope};

/// The lock binary: next to the shell (cargo builds, ~/.local/bin), else from PATH.
pub fn exe() -> std::path::PathBuf {
    std::env::current_exe()
        .map(|e| e.with_file_name("nirikara-lock"))
        .ok()
        .filter(|e| e.exists())
        .unwrap_or_else(|| "nirikara-lock".into())
}

/// The command that starts the lock. Under systemd, the lock gets its own scope:
/// in the shell's cgroup, systemd would kill it when the shell crashes, and
/// niri would then show its red screen. systemd-run execs the lock in place,
/// so the pipes and the pid stay the same. Quick skips the screenshots, for before sleep.
fn argv(exe: &std::path::Path, under_systemd: bool, quick: bool) -> Vec<&std::ffi::OsStr> {
    const SCOPE: [&str; 6] = ["systemd-run", "--user", "--scope", "--collect", "--quiet", "--"];
    let scope: &[&str] = if under_systemd { &SCOPE } else { &[] };
    let quick: &[&str] = if quick { &["--quick"] } else { &[] };
    let scope = scope.iter().map(std::ffi::OsStr::new);
    scope.chain([exe.as_os_str()]).chain(quick.iter().map(std::ffi::OsStr::new)).collect()
}

pub struct Locker {
    child: RefCell<Option<gio::Subprocess>>,
    locked: Cell<bool>,
    config: Rc<Observable<Config>>,
    /// Holds the notification feed to the lock; dropped when the lock exits.
    feed: RefCell<Option<Rc<Scope>>>,
    /// Lines to the lock's stdin, while it runs.
    to_lock: RefCell<Option<async_channel::Sender<String>>>,
}

impl Locker {
    pub fn new(config: Rc<Observable<Config>>) -> Self {
        Self { child: RefCell::default(), locked: Cell::default(), config, feed: RefCell::default(), to_lock: RefCell::default() }
    }

    /// Locks the screen, unless the lock already runs.
    pub fn lock(self: &Rc<Self>) {
        self.start(false, true);
    }

    /// The first try runs in its own scope. If the lock fails or crashes, one more
    /// try starts it directly: systemd-run may be what failed. After a crash, niri
    /// keeps the screen locked, and the new lock takes over from the dead one.
    fn start(self: &Rc<Self>, quick: bool, first: bool) {
        if self.child.borrow().is_some() {
            return;
        }
        let exe = exe();
        let scoped = first && std::env::var_os("INVOCATION_ID").is_some();
        let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDIN_PIPE;
        let proc = match gio::Subprocess::newv(&argv(&exe, scoped, quick), flags) {
            Ok(p) => p,
            Err(e) => return eprintln!("lock: {e}"),
        };
        let stdout = gio::DataInputStream::new(&proc.stdout_pipe().expect("stdout is piped"));
        let stdin = proc.stdin_pipe().expect("stdin is piped");
        let (tx, rx) = async_channel::unbounded::<String>();
        // One writer: a gio stream takes one write at a time. It ends when the senders go.
        nirikara_core::spawn(async move {
            while let Ok(line) = rx.recv().await {
                let bytes = glib::Bytes::from_owned(line.into_bytes());
                if stdin.write_bytes_future(&bytes, glib::Priority::DEFAULT).await.is_err() {
                    return;
                }
            }
        });
        self.feed.replace(Some(self.feed_notifications(tx.clone())));
        self.to_lock.replace(Some(tx));
        self.child.replace(Some(proc.clone()));
        let this = self.clone();
        nirikara_core::spawn(async move {
            // It prints "locked" once niri confirms the lock, and exits on unlock.
            while let Ok(Some(line)) = stdout.read_line_utf8_future(glib::Priority::DEFAULT).await {
                if line.trim() == "locked" {
                    this.locked.set(true);
                }
            }
            // A clean exit is an unlock, or niri refused a second lock.
            let ok = proc.wait_future().await.is_ok() && proc.is_successful();
            this.locked.set(false);
            this.child.replace(None);
            this.feed.replace(None);
            this.to_lock.replace(None);
            if !ok && first {
                eprintln!("lock: the lock failed or crashed, starting it again");
                this.start(quick, false);
            }
        });
    }

    /// Sends the lock what it may show of the notifications, on each change.
    fn feed_notifications(&self, tx: async_channel::Sender<String>) -> Rc<Scope> {
        let scope = Scope::new();
        let Some(notes) = crate::notifications::current() else { return scope };
        let config = self.config.clone();
        scope.run(|| {
            let last = Rc::new(RefCell::new(String::new()));
            let send = Rc::new(move |list: &[crate::notifications::Notification], level: &str| {
                let line = crate::notifications::lock_screen::line(list, level) + "\n";
                if *last.borrow() != line {
                    last.replace(line.clone());
                    let _ = tx.try_send(line);
                }
            });
            let (s, c) = (send.clone(), config.clone());
            notes.list.subscribe(move |list| s(list, &c.get().notifications.lock_screen));
            config.subscribe(move |c| send(&notes.list.get(), &c.notifications.lock_screen));
        });
        scope
    }

    /// Sends a line to the running lock (like "fade-to-black"). Nothing without one.
    pub fn send(&self, line: &str) {
        if let Some(tx) = &*self.to_lock.borrow() {
            let _ = tx.try_send(format!("{line}\n"));
        }
    }

    /// Locks, and waits until the lock holds, for before sleep. At most 5 s:
    /// logind does not wait longer by default (InhibitDelayMaxSec).
    pub async fn lock_and_wait(self: &Rc<Self>) {
        self.start(true, true);
        for _ in 0..100 {
            // No child: another lock already holds the screen (the new one exited), or it failed to start.
            if self.locked.get() || self.child.borrow().is_none() {
                return;
            }
            glib::timeout_future(Duration::from_millis(50)).await;
        }
        eprintln!("lock: not locked after 5 s, sleeping anyway");
    }
}

#[cfg(test)]
mod tests {
    use super::argv;
    use std::path::Path;

    #[test]
    fn own_scope_only_under_systemd() {
        let exe = Path::new("/bin/nirikara-lock");
        assert_eq!(argv(exe, false, false), [exe.as_os_str()]);
        assert_eq!(argv(exe, false, true).last().unwrap().to_str(), Some("--quick"));
        let wrapped = argv(exe, true, false);
        assert_eq!(wrapped.first().unwrap().to_str(), Some("systemd-run"));
        assert!(wrapped.iter().any(|a| a.to_str() == Some("--scope")));
        assert_eq!(wrapped.last(), Some(&exe.as_os_str()));
    }
}

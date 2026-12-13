//! Clipboard history: watches the clipboard with `wl-paste --watch` (niri
//! supports wlr-data-control), keeps the last entries in memory, and copies
//! one back with `wl-copy`. Nothing is written to disk.

use gtk::{gdk, gio, glib};
use niri_shell_core::{Observable, cmd};
use std::rc::Rc;

const MAX_ENTRIES: usize = 50;
/// Bigger copies are not kept.
const MAX_BYTES: usize = 5 * 1024 * 1024;
/// Password managers (KeePassXC, Bitwarden…) mark secrets with this type.
const SECRET_HINT: &str = "x-kde-passwordManagerHint";

#[derive(Clone)]
pub enum Entry {
    Text(String),
    Image { mime: String, bytes: glib::Bytes, texture: gdk::Texture },
}

impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Entry::Text(a), Entry::Text(b)) => a == b,
            (Entry::Image { bytes: a, .. }, Entry::Image { bytes: b, .. }) => a == b,
            _ => false,
        }
    }
}

pub struct History {
    pub entries: Rc<Observable<Vec<Entry>>>,
    /// True while `wl-paste` is not installed: the page then says so.
    pub missing: Rc<Observable<bool>>,
}

impl History {
    pub fn new() -> Rc<Self> {
        let this = Rc::new(Self { entries: Observable::new(Vec::new()), missing: Observable::new(false) });
        this.watch();
        this
    }

    /// Follows the clipboard. If `wl-paste` stops or is missing, tries again later,
    /// so installing wl-clipboard works without restarting the shell.
    fn watch(self: &Rc<Self>) {
        self.missing.update(glib::find_program_in_path("wl-paste").is_none());
        let (on_line, on_exit) = (Rc::downgrade(self), Rc::downgrade(self));
        // `echo` only signals a change; the content is read next, by type.
        cmd::watch_lines_then(
            &["wl-paste", "--watch", "echo"],
            move |_| {
                let Some(this) = on_line.upgrade() else { return false };
                niri_shell_core::spawn(async move { this.read().await });
                true
            },
            move || {
                // A task, not a timer: it stops with the module.
                niri_shell_core::spawn(async move {
                    glib::timeout_future_seconds(5).await;
                    if let Some(this) = on_exit.upgrade() {
                        this.watch();
                    }
                });
            },
        );
    }

    async fn read(&self) {
        let Ok(types) = cmd::run(&["wl-paste", "--list-types"]).await else { return };
        let types: Vec<&str> = types.lines().collect();
        if types.contains(&SECRET_HINT) {
            return;
        }
        let text = types.iter().any(|t| t.starts_with("text/plain") || *t == "UTF8_STRING" || *t == "STRING");
        let entry = if text {
            match cmd::run(&["wl-paste", "--no-newline", "--type", "text"]).await {
                Ok(s) if !s.trim().is_empty() && s.len() <= MAX_BYTES => Entry::Text(s),
                _ => return,
            }
        } else if let Some(mime) = types.iter().find(|t| t.starts_with("image/")) {
            match read_bytes(&["wl-paste", "--type", mime]).await {
                Some(bytes) if bytes.len() <= MAX_BYTES => match gdk::Texture::from_bytes(&bytes) {
                    Ok(texture) => Entry::Image { mime: mime.to_string(), bytes, texture },
                    Err(_) => return,
                },
                _ => return,
            }
        } else {
            return;
        };
        self.push(entry);
    }

    /// Adds `entry` on top. A copy already in the list moves to the top.
    pub fn push(&self, entry: Entry) {
        let mut list = self.entries.get();
        list.retain(|e| *e != entry);
        list.insert(0, entry);
        list.truncate(MAX_ENTRIES);
        self.entries.set(list);
    }

    /// Puts `entry` back on the clipboard. The watch then moves it to the top.
    pub fn copy(&self, entry: &Entry) {
        if niri_shell_core::is_fake() {
            return self.push(entry.clone());
        }
        let (mime, bytes) = match entry {
            Entry::Text(s) => ("text/plain;charset=utf-8".to_string(), glib::Bytes::from(s.as_bytes())),
            Entry::Image { mime, bytes, .. } => (mime.clone(), bytes.clone()),
        };
        niri_shell_core::spawn(async move {
            let args = ["wl-copy", "--type", mime.as_str()];
            let argv: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
            let result = match gio::Subprocess::newv(&argv, gio::SubprocessFlags::STDIN_PIPE) {
                Ok(p) => p.communicate_future(Some(&bytes)).await.map(|_| ()),
                Err(e) => Err(e),
            };
            if let Err(e) = result {
                eprintln!("clipboard: wl-copy: {e}");
            }
        });
    }

    pub fn clear(&self) {
        self.entries.set(Vec::new());
    }
}

/// Stdout as bytes, for images.
async fn read_bytes(args: &[&str]) -> Option<glib::Bytes> {
    let argv: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
    let proc =
        gio::Subprocess::newv(&argv, gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE).ok()?;
    let (out, _) = proc.communicate_future(None).await.ok()?;
    out
}

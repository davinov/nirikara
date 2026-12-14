//! Clipboard history: watches the clipboard with `wl-paste --watch` (niri
//! supports wlr-data-control), keeps the last entries in memory, and copies
//! one back with `wl-copy`. Nothing is written to disk.

use gtk::{gdk, gdk_pixbuf, gio, glib, prelude::*};
use nirikara_core::{Observable, cmd};
use std::rc::Rc;

const MAX_ENTRIES: usize = 50;
/// Images cost much more than text: only the last ones are kept.
const MAX_IMAGES: usize = 10;
/// Height of the list thumbnail: 72 px, twice for HiDPI.
const THUMB_HEIGHT: i32 = 144;
/// Bigger copies are not kept.
const MAX_BYTES: usize = 5 * 1024 * 1024;
/// Password managers (KeePassXC, Bitwarden…) mark secrets with this type.
const SECRET_HINT: &str = "x-kde-passwordManagerHint";

#[derive(Clone, Debug)]
pub enum Entry {
    Text(String),
    /// `bytes` is the copy as is; `texture` is only a small thumbnail of it.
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
    /// Pinned entries: shown first, never pushed out, kept by Clear History.
    /// In memory only, like the rest: they go away when the shell restarts.
    pub pinned: Rc<Observable<Vec<Entry>>>,
    /// True while `wl-paste` is not installed: the page then says so.
    pub missing: Rc<Observable<bool>>,
}

impl History {
    pub fn new() -> Rc<Self> {
        let this = Rc::new(Self { entries: Observable::new(Vec::new()), pinned: Observable::new(Vec::new()), missing: Observable::new(false) });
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
                nirikara_core::spawn(async move { this.read().await });
                true
            },
            move || {
                // A task, not a timer: it stops with the module.
                nirikara_core::spawn(async move {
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
                Some(bytes) if bytes.len() <= MAX_BYTES => match thumbnail(&bytes) {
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

    /// Adds `entry` on top. A copy already in the list moves to the top; a pinned
    /// one stays where it is.
    pub fn push(&self, entry: Entry) {
        if self.pinned.get().contains(&entry) {
            return;
        }
        let mut list = self.entries.get();
        list.retain(|e| *e != entry);
        list.insert(0, entry);
        list.truncate(MAX_ENTRIES);
        let mut images = 0;
        list.retain(|e| {
            let Entry::Image { .. } = e else { return true };
            images += 1;
            images <= MAX_IMAGES
        });
        self.entries.set(list);
    }

    /// Puts `entry` back on the clipboard. The watch then moves it to the top.
    pub fn copy(&self, entry: &Entry) {
        if nirikara_core::is_fake() {
            return self.push(entry.clone());
        }
        let (mime, bytes) = match entry {
            Entry::Text(s) => ("text/plain;charset=utf-8".to_string(), glib::Bytes::from(s.as_bytes())),
            Entry::Image { mime, bytes, .. } => (mime.clone(), bytes.clone()),
        };
        nirikara_core::spawn(async move {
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

    /// Clears the history. Pinned entries stay.
    pub fn clear(&self) {
        self.entries.set(Vec::new());
    }

    /// Pins `entry`, or unpins it back to the top of the history.
    pub fn toggle_pin(&self, entry: &Entry) {
        let mut pinned = self.pinned.get();
        if pinned.contains(entry) {
            pinned.retain(|e| e != entry);
            self.pinned.set(pinned);
            self.push(entry.clone());
        } else {
            pinned.insert(0, entry.clone());
            self.pinned.set(pinned);
            let mut list = self.entries.get();
            list.retain(|e| e != entry);
            self.entries.set(list);
        }
    }

    /// Removes `entry`, pinned or not.
    pub fn remove(&self, entry: &Entry) {
        for list in [&self.entries, &self.pinned] {
            let mut l = list.get();
            l.retain(|e| e != entry);
            list.set(l);
        }
    }
}

/// A small texture for the list. A full decoded screenshot weighs tens of MB.
fn thumbnail(bytes: &glib::Bytes) -> Result<gdk::Texture, glib::Error> {
    let stream = gio::MemoryInputStream::from_bytes(bytes);
    let pb = gdk_pixbuf::Pixbuf::from_stream_at_scale(&stream, -1, THUMB_HEIGHT, true, gio::Cancellable::NONE)?;
    let format = if pb.has_alpha() { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 };
    Ok(gdk::MemoryTexture::new(pb.width(), pb.height(), format, &pb.read_pixel_bytes(), pb.rowstride() as usize).upcast())
}

/// Stdout as bytes, for images.
async fn read_bytes(args: &[&str]) -> Option<glib::Bytes> {
    let argv: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
    let proc =
        gio::Subprocess::newv(&argv, gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE).ok()?;
    let (out, _) = proc.communicate_future(None).await.ok()?;
    out
}

#[cfg(test)]
mod tests {
    use super::{Entry, History};
    use nirikara_core::Observable;

    fn history() -> History {
        History { entries: Observable::new(Vec::new()), pinned: Observable::new(Vec::new()), missing: Observable::new(false) }
    }

    #[test]
    fn pins_stay_apart_from_the_history() {
        let h = history();
        let (a, b) = (Entry::Text("a".into()), Entry::Text("b".into()));
        h.push(a.clone());
        h.push(b.clone());
        h.toggle_pin(&a);
        assert_eq!(h.pinned.get(), vec![a.clone()]);
        assert_eq!(h.entries.get(), vec![b.clone()]);
        // Copying a pinned entry back does not add it to the history.
        h.push(a.clone());
        assert_eq!(h.entries.get(), vec![b.clone()]);
        h.clear();
        assert_eq!(h.pinned.get(), vec![a.clone()]);
        h.toggle_pin(&a);
        assert_eq!((h.pinned.get(), h.entries.get()), (vec![], vec![a.clone()]));
        h.push(b.clone());
        h.remove(&a);
        assert_eq!(h.entries.get(), vec![b]);
    }

    #[test]
    fn keeps_only_the_last_images() {
        use gtk::{gdk, glib, prelude::*};
        let h = history();
        for i in 0..super::MAX_IMAGES + 3 {
            let bytes = glib::Bytes::from_owned(vec![i as u8; 3]);
            let texture = gdk::MemoryTexture::new(1, 1, gdk::MemoryFormat::R8g8b8, &bytes, 3).upcast();
            h.push(Entry::Image { mime: "image/png".into(), bytes, texture });
            h.push(Entry::Text(i.to_string()));
        }
        let images = h.entries.get().iter().filter(|e| matches!(e, Entry::Image { .. })).count();
        assert_eq!(images, super::MAX_IMAGES);
        assert_eq!(h.entries.get().len(), 2 * super::MAX_IMAGES + 3);
    }
}

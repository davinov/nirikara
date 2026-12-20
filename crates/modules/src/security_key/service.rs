//! Reads the events of `yubikey-touch-detector` from its unix socket. It writes
//! messages such as `U2F_1` (a wait starts) and `U2F_0` (it ends), with no
//! separator. When the detector is missing, the icon just never shows.

use gtk::{gio, glib};
use gio::prelude::*;
use nirikara_core::{Observable, Scope};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

/// What waits for a touch now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Waiting {
    pub gpg: bool,
    pub u2f: bool,
    pub hmac: bool,
}

impl Waiting {
    pub fn any(&self) -> bool {
        self.gpg || self.u2f || self.hmac
    }

    fn set(&mut self, kind: &str, on: bool) {
        match kind {
            "GPG" => self.gpg = on,
            "U2F" => self.u2f = on,
            "MAC" => self.hmac = on,
            _ => {}
        }
    }
}

pub struct SecurityKey {
    pub state: Rc<Observable<Waiting>>,
    connected: Cell<bool>,
    // The module's scope. The listener runs in it, so it stops with the module.
    scope: Option<Weak<Scope>>,
    // Kept alive: it tells us when the detector makes its socket.
    _monitor: Option<gio::FileMonitor>,
}

impl SecurityKey {
    pub fn new() -> Rc<Self> {
        let state = Observable::new(Waiting::default());
        if nirikara_core::is_fake() {
            return Rc::new(Self { state, connected: Cell::new(false), scope: None, _monitor: None });
        }
        let path = glib::user_runtime_dir().join("yubikey-touch-detector.socket");
        let monitor = gio::File::for_path(&path).monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE).ok();
        let scope = Scope::current().as_ref().map(Rc::downgrade);
        let key = Rc::new(Self { state, connected: Cell::new(false), scope, _monitor: monitor.clone() });
        if let Some(m) = &monitor {
            let (k, p) = (Rc::downgrade(&key), path.clone());
            m.connect_changed(move |_, _, _, event| {
                if let (Some(k), gio::FileMonitorEvent::Created) = (k.upgrade(), event) {
                    k.connect(p.clone());
                }
            });
        }
        key.connect(path);
        key
    }

    /// Connects to the socket, unless we already are, and reads its events.
    /// The monitor and the timer call us outside the module's scope, so we
    /// enter it again. When the module has stopped, we do nothing.
    fn connect(self: &Rc<Self>, path: PathBuf) {
        let scope = match self.scope.as_ref().map(Weak::upgrade) {
            Some(None) => return,
            s => s.flatten(),
        };
        if self.connected.replace(true) {
            return;
        }
        let key = self.clone();
        let listen = async move {
            let read = key.listen(&path).await;
            key.connected.set(false);
            key.state.update(Waiting::default());
            // The detector stopped. If it restarts, its new socket may come
            // before we saw the end of the old one: try once more.
            if read {
                let k = Rc::downgrade(&key);
                glib::timeout_add_seconds_local_once(2, move || {
                    if let Some(k) = k.upgrade() {
                        k.connect(path);
                    }
                });
            }
        };
        match scope {
            Some(s) => s.run(|| nirikara_core::spawn(listen)),
            None => nirikara_core::spawn(listen),
        }
    }

    /// Reads events until the detector goes away. False when it never connected.
    async fn listen(&self, path: &Path) -> bool {
        let address = gio::UnixSocketAddress::new(path);
        let Ok(conn) = gio::SocketClient::new().connect_future(&address).await else { return false };
        let input = conn.input_stream();
        let mut parser = Parser::default();
        while let Ok(bytes) = input.read_bytes_future(64, glib::Priority::DEFAULT).await {
            if bytes.is_empty() {
                break;
            }
            let mut w = self.state.get();
            for (kind, on) in parser.feed(&bytes) {
                w.set(kind, on);
            }
            self.state.update(w);
        }
        true
    }
}

// The detector calls HMAC waits "MAC", so that each message has 5 bytes.
const KINDS: [&str; 3] = ["GPG", "U2F", "MAC"];

/// Splits the stream into events. A message may come in pieces.
#[derive(Default)]
struct Parser {
    buf: Vec<u8>,
}

impl Parser {
    fn feed(&mut self, bytes: &[u8]) -> Vec<(&'static str, bool)> {
        self.buf.extend_from_slice(bytes);
        let mut events = Vec::new();
        let mut start = 0;
        while start < self.buf.len() {
            let rest = &self.buf[start..];
            let full = KINDS.iter().find_map(|k| {
                let head = rest.strip_prefix(k.as_bytes())?.strip_prefix(b"_")?;
                match head.first() {
                    Some(b'0') => Some(Some((*k, false))),
                    Some(b'1') => Some(Some((*k, true))),
                    _ => None,
                }
            });
            if let Some(Some((k, on))) = full {
                events.push((k, on));
                start += k.len() + 2;
                continue;
            }
            // A message cut in two: wait for the rest.
            let partial = KINDS.iter().any(|k| {
                let m = format!("{k}_");
                rest.len() <= m.len() && m.as_bytes().starts_with(rest)
            });
            if partial {
                break;
            }
            // Bytes we do not know: skip one and look again.
            start += 1;
        }
        self.buf.drain(..start);
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_events() {
        let mut p = Parser::default();
        assert_eq!(p.feed(b"U2F_1GPG_1"), [("U2F", true), ("GPG", true)]);
        assert_eq!(p.feed(b"MAC_0U2F_0"), [("MAC", false), ("U2F", false)]);
    }

    #[test]
    fn waits_for_cut_messages() {
        let mut p = Parser::default();
        assert_eq!(p.feed(b"GPG_1MA"), [("GPG", true)]);
        assert_eq!(p.feed(b"C"), []);
        assert_eq!(p.feed(b"_1"), [("MAC", true)]);
        assert_eq!(p.feed(b"U2F_"), []);
        assert_eq!(p.feed(b"0"), [("U2F", false)]);
    }

    #[test]
    fn skips_unknown_bytes() {
        let mut p = Parser::default();
        assert_eq!(p.feed(b"xyU2F_2GPG_1"), [("GPG", true)]);
        assert!(p.buf.is_empty());
    }
}

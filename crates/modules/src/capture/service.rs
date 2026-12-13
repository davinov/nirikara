//! Recording: GStreamer's `gst-launch-1.0` writes the file, so no GStreamer
//! bindings are needed. Screen: the portal's PipeWire stream and the desktop
//! sound, in H.264 and Opus (MP4). Sound: the default microphone, in Opus (Ogg).
//! Stop sends SIGINT: `gst-launch -e` then finishes the file cleanly.

use super::portal::{self, Cast};
use gtk::gio::{self, prelude::*};
use gtk::glib;
use nirikara_core::Observable;
use std::cell::RefCell;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Screen,
    Sound,
}

/// What the tiles and the island show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub kind: Option<Kind>,
    /// The portal's dialog is open.
    pub asking: bool,
    pub secs: u64,
}

struct Running {
    kind: Kind,
    started: Instant,
    /// None in the gallery.
    proc: Option<gio::Subprocess>,
    path: PathBuf,
    /// Closes the portal session when dropped.
    _cast: Option<Cast>,
}

pub struct Capture {
    pub status: Rc<Observable<Status>>,
    running: RefCell<Option<Running>>,
}

impl Capture {
    pub fn new() -> Rc<Self> {
        let this = Rc::new(Self { status: Observable::new(Status::default()), running: RefCell::default() });
        // The elapsed time, while recording.
        let weak = Rc::downgrade(&this);
        nirikara_core::spawn(async move {
            loop {
                glib::timeout_future_seconds(1).await;
                let Some(this) = weak.upgrade() else { return };
                let secs = this.running.borrow().as_ref().map(|r| r.started.elapsed().as_secs());
                if let Some(secs) = secs {
                    this.status.update(Status { secs, ..this.status.get() });
                }
            }
        });
        // Turned off while recording: finish the file.
        let weak = Rc::downgrade(&this);
        nirikara_core::on_drop(move || {
            if let Some(this) = weak.upgrade() {
                this.stop();
            }
        });
        this
    }

    pub fn recording(&self) -> bool {
        self.running.borrow().is_some() || self.status.get().asking
    }

    pub fn start(self: &Rc<Self>, kind: Kind) {
        if self.recording() {
            return;
        }
        if nirikara_core::is_fake() {
            return self.begin(Running { kind, started: Instant::now(), proc: None, path: PathBuf::new(), _cast: None });
        }
        let this = self.clone();
        nirikara_core::spawn(async move {
            let result = match kind {
                Kind::Screen => {
                    this.status.update(Status { asking: true, ..Status::default() });
                    let cast = portal::start().await;
                    this.status.update(Status::default());
                    match cast {
                        Ok(cast) => record_screen(cast),
                        Err(e) if e == "cancelled" => return,
                        Err(e) => Err(format!("screencast: {e}")),
                    }
                }
                Kind::Sound => record_sound(),
            };
            match result {
                Ok(running) => this.begin(running),
                Err(e) => {
                    eprintln!("capture: {e}");
                    notify("Recording failed", &e);
                }
            }
        });
    }

    fn begin(self: &Rc<Self>, running: Running) {
        let proc = running.proc.clone();
        let kind = running.kind;
        self.running.replace(Some(running));
        self.status.update(Status { kind: Some(kind), asking: false, secs: 0 });
        let Some(proc) = proc else { return };
        // The file is done when gst-launch exits: after a stop, or when the
        // stream ends (the recorded window closed).
        let this = self.clone();
        nirikara_core::spawn(async move {
            let ok = proc.wait_check_future().await.is_ok();
            let Some(r) = this.running.take() else { return };
            this.status.update(Status::default());
            let saved = ok && std::fs::metadata(&r.path).is_ok_and(|m| m.len() > 0);
            let name = r.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match (saved, r.kind) {
                (true, Kind::Screen) => notify("Screen recording saved", &name),
                (true, Kind::Sound) => notify("Sound recording saved", &name),
                (false, _) => notify("Recording failed", "GStreamer stopped with an error"),
            }
        });
    }

    pub fn stop(&self) {
        let running = self.running.borrow();
        match running.as_ref().map(|r| r.proc.clone()) {
            Some(Some(proc)) => proc.send_signal(2), // SIGINT
            Some(None) => {
                drop(running);
                self.running.take();
                self.status.update(Status::default());
            }
            None => {}
        }
    }
}

/// A new file in the user's folder: `<folder>/<sub>/<prefix> from <date>.<ext>`.
fn new_file(dir: glib::UserDirectory, sub: &str, prefix: &str, ext: &str) -> Result<PathBuf, String> {
    let base = glib::user_special_dir(dir).unwrap_or_else(glib::home_dir).join(sub);
    std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    let date = glib::DateTime::now_local().and_then(|d| d.format("%Y-%m-%d %H-%M-%S")).map_err(|e| e.to_string())?;
    Ok(base.join(format!("{prefix} from {date}.{ext}")))
}

fn record_screen(cast: Cast) -> Result<Running, String> {
    let path = new_file(glib::UserDirectory::Videos, "Screencasts", "Screencast", "mp4")?;
    let node = format!("path={}", cast.node);
    let location = format!("location={}", path.display());
    #[rustfmt::skip]
    let args = [
        "pipewiresrc", "fd=3", &node, "do-timestamp=true", "keepalive-time=1000", "!",
        // niri may offer only GPU buffers (DMA-BUF): glupload takes those and plain ones.
        "glupload", "!", "glcolorconvert", "!", "gldownload", "!",
        "videoconvert", "!", "videorate", "!", "video/x-raw,format=I420,framerate=30/1", "!",
        "queue", "!", "openh264enc", "bitrate=8000000", "complexity=low", "!", "h264parse", "!",
        "queue", "!", "mp4mux", "name=mux", "!", "filesink", &location,
        // The desktop sound: what the speakers play.
        "pulsesrc", "device=@DEFAULT_MONITOR@", "!", "audioconvert", "!", "audioresample", "!",
        "opusenc", "!", "queue", "!", "mux.",
    ];
    let fd = cast.fd.try_clone().map_err(|e| e.to_string())?;
    let proc = launch(&args, Some(fd)).map_err(|e| e.to_string())?;
    Ok(Running { kind: Kind::Screen, started: Instant::now(), proc: Some(proc), path, _cast: Some(cast) })
}

fn record_sound() -> Result<Running, String> {
    let path = new_file(glib::UserDirectory::Music, "Recordings", "Recording", "ogg")?;
    let location = format!("location={}", path.display());
    // The default microphone.
    let args = ["pulsesrc", "!", "audioconvert", "!", "audioresample", "!", "opusenc", "!", "oggmux", "!", "filesink", &location];
    let proc = launch(&args, None).map_err(|e| e.to_string())?;
    Ok(Running { kind: Kind::Sound, started: Instant::now(), proc: Some(proc), path, _cast: None })
}

/// Starts `gst-launch-1.0 -e <args>`, with `fd` as fd 3. If the shell dies, the
/// recorder gets SIGINT, so it still finishes the file.
fn launch(args: &[&str], fd: Option<OwnedFd>) -> Result<gio::Subprocess, glib::Error> {
    let mut argv: Vec<&str> = Vec::new();
    if glib::find_program_in_path("setpriv").is_some() {
        argv.extend(["setpriv", "--pdeathsig", "INT", "--"]);
    }
    argv.extend(["gst-launch-1.0", "-q", "-e"]);
    argv.extend(args);
    let launcher = gio::SubprocessLauncher::new(gio::SubprocessFlags::STDOUT_SILENCE);
    if let Some(fd) = fd {
        // SAFETY: 3 is only a number here: the fd the child gets.
        launcher.take_fd(fd, unsafe { BorrowedFd::borrow_raw(3) });
    }
    let argv: Vec<&std::ffi::OsStr> = argv.iter().map(|a| a.as_ref()).collect();
    launcher.spawn(&argv)
}

/// A desktop notification, through whatever daemon runs (ours, usually).
pub fn notify(summary: &str, body: &str) {
    let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else { return };
    let hints = std::collections::HashMap::<String, glib::Variant>::new();
    let args = ("Screen Capture", 0u32, "media-record-symbolic", summary, body, Vec::<String>::new(), hints, -1i32).to_variant();
    conn.call(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Notify",
        Some(&args),
        None,
        gio::DBusCallFlags::NONE,
        -1,
        gio::Cancellable::NONE,
        |_| {},
    );
}

//! Default output volume through PipeWire's `wpctl`, and the device lists.
//! `pactl subscribe` (pipewire-pulse) tells us when to read again.

use super::devices::{self, Devices};
use super::streams::{self, Stream};
use nirikara_core::{Observable, cmd};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct AudioState {
    /// 0.0 to 1.0 (wpctl allows more; we cap at 1.0 when setting).
    pub volume: f64,
    pub muted: bool,
}

const SINK: &str = "@DEFAULT_AUDIO_SINK@";

pub struct Audio {
    /// `None` until the first read, or if PipeWire is not there.
    pub state: Rc<Observable<Option<AudioState>>>,
    pub devices: Rc<Observable<Devices>>,
    /// The apps that play sound.
    pub streams: Rc<Observable<Vec<Stream>>>,
    /// A read of the streams waits: their volume changes often.
    streams_pending: Cell<bool>,
    /// When the user last moved an app's slider.
    stream_moved: Cell<Option<Instant>>,
    /// The output the user last picked in the Sound page.
    picked_output: RefCell<Option<String>>,
}

/// Wait this long after a stream changes before we read them again.
const STREAMS_WAIT: Duration = Duration::from_millis(300);

/// Parses `Volume: 0.45` or `Volume: 0.45 [MUTED]`.
fn parse(out: &str) -> Option<AudioState> {
    let rest = out.trim().strip_prefix("Volume:")?.trim();
    let volume = rest.split_whitespace().next()?.parse().ok()?;
    Some(AudioState { volume, muted: rest.contains("[MUTED]") })
}

impl Audio {
    pub fn new() -> Rc<Self> {
        let this = Rc::new(Self {
            state: Observable::new(None),
            devices: Observable::new(Devices::default()),
            streams: Observable::new(Vec::new()),
            streams_pending: Cell::new(false),
            stream_moved: Cell::new(None),
            picked_output: RefCell::new(None),
        });
        this.refresh();
        this.refresh_devices();
        this.refresh_streams();
        let weak = Rc::downgrade(&this);
        cmd::watch_lines(&["pactl", "subscribe"], move |line| {
            let Some(this) = weak.upgrade() else { return false };
            // An app starts or stops playing: read now. Its volume changes: these
            // events fire all the time, so wait a bit.
            if line.contains("on sink-input #") {
                match line.contains("'change'") {
                    true => Audio::refresh_streams_later(&weak),
                    false => this.refresh_streams(),
                }
            }
            if line.contains("on sink #") || line.contains("on server") {
                this.refresh();
            }
            // Devices come and go, the default or a profile changes. Not on a
            // volume change ("'change' on sink"): that would read the lists each time.
            let added = line.contains("'new'") || line.contains("'remove'");
            let device = line.contains("on sink #") || line.contains("on source #") || line.contains("on card #");
            if (added && device) || line.contains("on server") || line.contains("'change' on card") {
                this.refresh_devices();
            }
            true
        });
        this
    }

    fn refresh(&self) {
        let state = self.state.clone();
        nirikara_core::spawn(async move {
            if let Ok(out) = cmd::run(&["wpctl", "get-volume", SINK]).await {
                state.update(parse(&out));
            }
        });
    }

    fn refresh_devices(&self) {
        let devices = self.devices.clone();
        nirikara_core::spawn(async move {
            if let Some(d) = devices::read().await {
                devices.update(d);
            }
        });
    }

    fn refresh_streams(&self) {
        let streams = self.streams.clone();
        nirikara_core::spawn(async move {
            if let Ok(out) = cmd::run(&["pactl", "-f", "json", "list", "sink-inputs"]).await {
                streams.update(streams::parse(&out));
            }
        });
    }

    /// Reads the streams after a short wait, and not while the user drags a
    /// slider: the old volume would make it jump back.
    fn refresh_streams_later(weak: &Weak<Self>) {
        let Some(this) = weak.upgrade() else { return };
        if this.streams_pending.replace(true) {
            return;
        }
        let weak = weak.clone();
        gtk::glib::timeout_add_local_once(STREAMS_WAIT, move || {
            let Some(this) = weak.upgrade() else { return };
            this.streams_pending.set(false);
            match this.stream_moved.get() {
                Some(t) if t.elapsed() < STREAMS_WAIT * 2 => Audio::refresh_streams_later(&weak),
                _ => this.refresh_streams(),
            }
        });
    }

    /// One app's volume, capped at 100% like the main volume.
    pub fn set_stream_volume(&self, index: u32, volume: f64) {
        let volume = volume.clamp(0.0, 1.0);
        self.stream_moved.set(Some(Instant::now()));
        let mut list = self.streams.get();
        list.iter_mut().filter(|s| s.index == index).for_each(|s| s.volume = volume);
        self.streams.update(list);
        let percent = format!("{}%", (volume * 100.0).round());
        cmd::spawn(&["pactl", "set-sink-input-volume", &index.to_string(), &percent]);
    }

    /// Mutes or unmutes one app.
    pub fn toggle_stream_mute(&self, index: u32) {
        let mut list = self.streams.get();
        list.iter_mut().filter(|s| s.index == index).for_each(|s| s.muted = !s.muted);
        self.streams.update(list);
        cmd::spawn(&["pactl", "set-sink-input-mute", &index.to_string(), "toggle"]);
    }

    /// Plays to this output from now on.
    pub fn set_output(&self, name: &str) {
        self.picked_output.replace(Some(name.into()));
        self.set_default(name, true);
    }

    /// The user picked this output just now. Call it once for each change
    /// of the default output: it forgets the pick, so an old pick (for
    /// example a click on the output already in use) hides no later change.
    pub fn take_picked(&self, name: &str) -> bool {
        self.picked_output.take().as_deref() == Some(name)
    }

    /// Records from this input from now on.
    pub fn set_input(&self, name: &str) {
        self.set_default(name, false);
    }

    fn set_default(&self, name: &str, output: bool) {
        let mut d = self.devices.get();
        match output {
            true => d.default_output = name.into(),
            false => d.default_input = name.into(),
        }
        self.devices.update(d);
        cmd::spawn(&["pactl", if output { "set-default-sink" } else { "set-default-source" }, name]);
    }

    /// A Bluetooth card's profile: A2DP with a codec, or headset (with a microphone).
    pub fn set_profile(&self, card: &str, profile: &str) {
        let mut d = self.devices.get();
        d.cards.iter_mut().filter(|c| c.name == card).for_each(|c| c.active = profile.into());
        self.devices.update(d);
        cmd::spawn(&["pactl", "set-card-profile", card, profile]);
    }

    pub fn set_volume(&self, volume: f64) {
        let v = format!("{:.2}", volume.clamp(0.0, 1.0));
        cmd::spawn(&["wpctl", "set-volume", SINK, &v]);
        if let Some(mut s) = self.state.get() {
            s.volume = volume;
            self.state.update(Some(s));
        }
    }

    pub fn toggle_mute(&self) {
        if nirikara_core::is_fake()
            && let Some(mut s) = self.state.get()
        {
            s.muted = !s.muted;
            return self.state.update(Some(s));
        }
        cmd::spawn(&["wpctl", "set-mute", SINK, "toggle"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wpctl() {
        assert_eq!(parse("Volume: 0.45\n"), Some(AudioState { volume: 0.45, muted: false }));
        assert_eq!(parse("Volume: 1.00 [MUTED]"), Some(AudioState { volume: 1.0, muted: true }));
        assert_eq!(parse("garbage"), None);
    }
}

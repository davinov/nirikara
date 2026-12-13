//! Default output volume through PipeWire's `wpctl`, and the device lists.
//! `pactl subscribe` (pipewire-pulse) tells us when to read again.

use super::devices::{self, Devices};
use gtk::glib;
use niri_shell_core::{Observable, cmd};
use std::rc::Rc;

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
}

/// Parses `Volume: 0.45` or `Volume: 0.45 [MUTED]`.
fn parse(out: &str) -> Option<AudioState> {
    let rest = out.trim().strip_prefix("Volume:")?.trim();
    let volume = rest.split_whitespace().next()?.parse().ok()?;
    Some(AudioState { volume, muted: rest.contains("[MUTED]") })
}

impl Audio {
    pub fn new() -> Rc<Self> {
        let this = Rc::new(Self { state: Observable::new(None), devices: Observable::new(Devices::default()) });
        this.refresh();
        this.refresh_devices();
        let weak = Rc::downgrade(&this);
        cmd::watch_lines(&["pactl", "subscribe"], move |line| {
            let Some(this) = weak.upgrade() else { return false };
            // Ignore per-stream events ("sink-input"): they fire all the time.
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
        glib::spawn_future_local(async move {
            if let Ok(out) = cmd::run(&["wpctl", "get-volume", SINK]).await {
                state.update(parse(&out));
            }
        });
    }

    fn refresh_devices(&self) {
        let devices = self.devices.clone();
        glib::spawn_future_local(async move {
            if let Some(d) = devices::read().await {
                devices.update(d);
            }
        });
    }

    /// Plays to this output from now on.
    pub fn set_output(&self, name: &str) {
        self.set_default(name, true);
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
        if niri_shell_core::is_fake()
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

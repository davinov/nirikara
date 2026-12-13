//! Default output volume through PipeWire's `wpctl`.
//! `pactl subscribe` (pipewire-pulse) tells us when to read again.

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
}

/// Parses `Volume: 0.45` or `Volume: 0.45 [MUTED]`.
fn parse(out: &str) -> Option<AudioState> {
    let rest = out.trim().strip_prefix("Volume:")?.trim();
    let volume = rest.split_whitespace().next()?.parse().ok()?;
    Some(AudioState { volume, muted: rest.contains("[MUTED]") })
}

impl Audio {
    pub fn new() -> Rc<Self> {
        let this = Rc::new(Self { state: Observable::new(None) });
        this.refresh();
        let weak = Rc::downgrade(&this);
        cmd::watch_lines(&["pactl", "subscribe"], move |line| {
            let Some(this) = weak.upgrade() else { return false };
            // Ignore per-stream events ("sink-input"): they fire all the time.
            if line.contains("on sink #") || line.contains("on server") {
                this.refresh();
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

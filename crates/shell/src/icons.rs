//! Icon names for service states.

use niri_shell_services::audio::AudioState;
use niri_shell_services::network::{NetworkState, Primary};

pub fn volume(s: Option<AudioState>) -> &'static str {
    match s {
        None => "audio-volume-muted-symbolic",
        Some(s) if s.muted || s.volume <= 0.0 => "audio-volume-muted-symbolic",
        Some(s) if s.volume < 0.34 => "audio-volume-low-symbolic",
        Some(s) if s.volume < 0.67 => "audio-volume-medium-symbolic",
        Some(_) => "audio-volume-high-symbolic",
    }
}

pub fn wifi_signal(signal: u8) -> &'static str {
    match signal {
        76.. => "network-wireless-signal-excellent-symbolic",
        51.. => "network-wireless-signal-good-symbolic",
        26.. => "network-wireless-signal-ok-symbolic",
        _ => "network-wireless-signal-weak-symbolic",
    }
}

pub fn network(s: &NetworkState) -> &'static str {
    match &s.primary {
        Primary::Wired => "network-wired-symbolic",
        Primary::Wifi { signal, .. } => wifi_signal(*signal),
        Primary::None if !s.wifi_device => "network-offline-symbolic",
        Primary::None if s.wifi_enabled => "network-wireless-offline-symbolic",
        Primary::None => "network-wireless-disabled-symbolic",
    }
}

pub const BRIGHTNESS: &str = "display-brightness-symbolic";

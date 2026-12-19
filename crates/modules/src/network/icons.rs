//! Icon names for service states.

use super::{NetworkState, Primary};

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

#[cfg(test)]
mod tests {
    #[test]
    fn wifi_signal_levels() {
        let level = |s| super::wifi_signal(s).split('-').nth(3).unwrap();
        assert_eq!([0, 25, 26, 50, 51, 75, 76, 100].map(level), ["weak", "weak", "ok", "ok", "good", "good", "excellent", "excellent"]);
    }
}

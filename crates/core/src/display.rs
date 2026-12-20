//! Names of screens that a user knows: "Built-in display" or the model, not `eDP-1`.

use gtk::gdk;
use gtk::prelude::*;

/// The name of the screen on `connector`. A screen that is gone is an "External display".
pub fn title(connector: &str) -> String {
    let monitors = gdk::Display::default().map(|d| d.monitors());
    let monitor = monitors.iter().flat_map(|m| m.iter::<gdk::Monitor>().flatten()).find(|m| m.connector().as_deref() == Some(connector));
    name(connector, monitor.and_then(|m| m.model()).as_deref())
}

/// The name of a screen from its connector and the model it reports.
pub fn name(connector: &str, model: Option<&str>) -> String {
    let internal = ["eDP", "LVDS", "DSI"].iter().any(|p| connector.starts_with(p));
    if internal {
        return "Built-in display".into();
    }
    // Some screens report a raw id like "0x1234".
    match model {
        Some(m) if !m.is_empty() && !m.starts_with("0x") => m.into(),
        _ => "External display".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::name;

    #[test]
    fn names() {
        assert_eq!(name("eDP-1", Some("0x0bca")), "Built-in display");
        assert_eq!(name("DP-2", Some("DELL U2723QE")), "DELL U2723QE");
        assert_eq!(name("HDMI-A-1", Some("0x1234")), "External display");
        assert_eq!(name("HDMI-A-1", None), "External display");
    }
}

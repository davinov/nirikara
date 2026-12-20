//! Apps that play sound ("sink inputs"), through `pactl`.

use serde_json::Value;

/// One app that plays sound.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Stream {
    /// The sink input index, for `pactl set-sink-input-volume`.
    pub index: u32,
    pub name: String,
    pub icon: String,
    /// 0.0 to 1.0 (can be more; the slider stops at 1.0).
    pub volume: f64,
    pub muted: bool,
}

/// PulseAudio's 100% volume.
const NORM: f64 = 65536.0;

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
}

/// `pactl -f json list sink-inputs`.
pub fn parse(json: &str) -> Vec<Stream> {
    let Ok(Value::Array(inputs)) = serde_json::from_str(json) else { return Vec::new() };
    inputs
        .iter()
        .filter_map(|s| {
            let p = s.get("properties").cloned().unwrap_or_default();
            // The loudest channel, like pavucontrol's single slider.
            let volume = s
                .get("volume")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .filter_map(|(_, c)| c.get("value").and_then(Value::as_f64))
                .fold(0.0, f64::max);
            Some(Stream {
                index: s.get("index")?.as_u64()? as u32,
                name: text(&p, "application.name").or_else(|| text(&p, "media.name")).unwrap_or("Unknown".into()),
                icon: text(&p, "application.icon_name").unwrap_or("audio-x-generic".into()),
                volume: volume / NORM,
                muted: s.get("mute").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sink_inputs() {
        let json = r#"[
          {"index":42,"mute":false,
           "volume":{"front-left":{"value":32768,"value_percent":"50%"},"front-right":{"value":49152,"value_percent":"75%"}},
           "properties":{"application.name":"Firefox","application.icon_name":"firefox","media.name":"Video"}},
          {"index":7,"mute":true,"volume":{"mono":{"value":65536}},"properties":{"media.name":"Playback"}},
          {"mute":false,"properties":{}}
        ]"#;
        let s = parse(json);
        assert_eq!(s.len(), 2);
        assert_eq!(
            s[0],
            Stream { index: 42, name: "Firefox".into(), icon: "firefox".into(), volume: 0.75, muted: false }
        );
        assert_eq!(
            s[1],
            Stream { index: 7, name: "Playback".into(), icon: "audio-x-generic".into(), volume: 1.0, muted: true }
        );
        assert!(parse("not json").is_empty());
    }
}

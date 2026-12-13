//! Audio outputs and inputs, and Bluetooth profiles (codecs), through `pactl`.

use niri_shell_core::cmd;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct AudioDevice {
    /// The PipeWire node name, for `pactl set-default-sink`.
    pub name: String,
    /// "Speaker", "Headphones"…
    pub title: String,
    /// The card, when it says more than the title.
    pub subtitle: String,
    pub icon: String,
    /// The card it belongs to (`device.name`), to find its profiles.
    pub card: String,
}

/// A Bluetooth card and its profiles: A2DP with each codec, headset (HFP)…
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Card {
    pub name: String,
    pub title: String,
    pub active: String,
    /// (name, description), like ("a2dp-sink-aac", "High Fidelity Playback (A2DP Sink, codec AAC)").
    pub profiles: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Devices {
    pub outputs: Vec<AudioDevice>,
    pub inputs: Vec<AudioDevice>,
    pub default_output: String,
    pub default_input: String,
    pub cards: Vec<Card>,
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// `pactl -f json list sinks` or `sources`. Monitors of outputs are skipped.
pub fn parse_nodes(json: &str) -> Vec<AudioDevice> {
    let Ok(Value::Array(nodes)) = serde_json::from_str(json) else { return Vec::new() };
    nodes
        .iter()
        .filter(|n| n.get("monitor_of_sink").is_none_or(Value::is_null) && !text(n, "name").ends_with(".monitor"))
        .map(|n| {
            let p = n.get("properties").cloned().unwrap_or_default();
            let description = text(n, "description");
            let card_title = text(&p, "device.description");
            let title = Some(text(&p, "node.nick")).filter(|t| !t.is_empty()).unwrap_or(description);
            AudioDevice {
                name: text(n, "name"),
                subtitle: if card_title == title { String::new() } else { card_title },
                title,
                icon: Some(text(&p, "device.icon_name")).filter(|i| !i.is_empty()).unwrap_or("audio-card".into()),
                card: text(&p, "device.name"),
            }
        })
        .collect()
}

/// `pactl -f json list cards`: Bluetooth cards only, with their usable profiles.
pub fn parse_cards(json: &str) -> Vec<Card> {
    let Ok(Value::Array(cards)) = serde_json::from_str(json) else { return Vec::new() };
    cards
        .iter()
        .filter(|c| text(c, "name").starts_with("bluez_card."))
        .map(|c| {
            let p = c.get("properties").cloned().unwrap_or_default();
            let mut profiles: Vec<(String, String, u64)> = c
                .get("profiles")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .filter(|(name, pr)| *name != "off" && pr.get("available").and_then(Value::as_bool) != Some(false))
                .map(|(name, pr)| {
                    let priority = pr.get("priority").and_then(Value::as_u64).unwrap_or(0);
                    (name.clone(), short_profile(&text(pr, "description")), priority)
                })
                .collect();
            // Best first, like PipeWire's own choice.
            profiles.sort_by_key(|p| std::cmp::Reverse(p.2));
            Card {
                name: text(c, "name"),
                title: text(&p, "device.description"),
                active: text(c, "active_profile"),
                profiles: profiles.into_iter().map(|(n, d, _)| (n, d)).collect(),
            }
        })
        .collect()
}

/// "High Fidelity Playback (A2DP Sink, codec AAC)" → "High Fidelity · AAC": the
/// codec is what differs between profiles, and a long name hides it.
fn short_profile(description: &str) -> String {
    let kind = match description {
        d if d.contains("A2DP") => "High Fidelity",
        d if d.contains("HSP") || d.contains("HFP") || d.contains("Head") => "Headset",
        d => return d.to_string(),
    };
    let codec = description.split("codec ").nth(1).map(|c| c.trim_end_matches(')').trim());
    match codec {
        Some(c) if !c.is_empty() => format!("{kind} · {c}"),
        _ => kind.to_string(),
    }
}

pub async fn read() -> Option<Devices> {
    let run = |args: &'static [&'static str]| cmd::run(args);
    Some(Devices {
        outputs: parse_nodes(&run(&["pactl", "-f", "json", "list", "sinks"]).await.ok()?),
        inputs: parse_nodes(&run(&["pactl", "-f", "json", "list", "sources"]).await.ok()?),
        default_output: run(&["pactl", "get-default-sink"]).await.ok()?.trim().to_string(),
        default_input: run(&["pactl", "get-default-source"]).await.ok()?.trim().to_string(),
        cards: parse_cards(&run(&["pactl", "-f", "json", "list", "cards"]).await.ok()?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nodes_skip_monitors_and_use_short_names() {
        let json = r#"[
          {"name":"alsa_output.speaker","description":"HD Audio Speaker","monitor_of_sink":null,
           "properties":{"node.nick":"Speaker","device.description":"HD Audio","device.icon_name":"audio-speakers","device.name":"alsa_card.x"}},
          {"name":"alsa_output.speaker.monitor","description":"Monitor of HD Audio Speaker","monitor_of_sink":"alsa_output.speaker","properties":{}},
          {"name":"bluez_output.AA","description":"Moncasque","properties":{"node.nick":"Moncasque","device.description":"Moncasque"}}
        ]"#;
        let nodes = parse_nodes(json);
        assert_eq!(nodes.len(), 2);
        assert_eq!((nodes[0].title.as_str(), nodes[0].subtitle.as_str()), ("Speaker", "HD Audio"));
        assert_eq!(
            (nodes[1].title.as_str(), nodes[1].subtitle.as_str(), nodes[1].icon.as_str()),
            ("Moncasque", "", "audio-card")
        );
        assert!(parse_nodes("not json").is_empty());
    }

    #[test]
    fn profiles_get_short_names() {
        assert_eq!(short_profile("High Fidelity Playback (A2DP Sink, codec AAC)"), "High Fidelity · AAC");
        assert_eq!(short_profile("Headset Head Unit (HSP/HFP, codec mSBC)"), "Headset · mSBC");
        assert_eq!(short_profile("Headset Head Unit (HSP/HFP)"), "Headset");
        assert_eq!(short_profile("Something else"), "Something else");
    }

    #[test]
    fn cards_keep_bluetooth_profiles_best_first() {
        let json = r#"[
          {"name":"alsa_card.x","active_profile":"HiFi","profiles":{"HiFi":{"description":"HiFi","available":true,"priority":1}}},
          {"name":"bluez_card.AA","active_profile":"a2dp-sink-sbc","properties":{"device.description":"Moncasque"},
           "profiles":{"off":{"description":"Off","available":true,"priority":0},
                       "a2dp-sink-sbc":{"description":"A2DP, codec SBC","available":true,"priority":18},
                       "a2dp-sink-aac":{"description":"A2DP, codec AAC","available":true,"priority":20},
                       "headset-head-unit":{"description":"Headset","available":false,"priority":1}}}
        ]"#;
        let cards = parse_cards(json);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].title, "Moncasque");
        let names: Vec<_> = cards[0].profiles.iter().map(|p| p.0.as_str()).collect();
        assert_eq!(names, ["a2dp-sink-aac", "a2dp-sink-sbc"]);
    }
}

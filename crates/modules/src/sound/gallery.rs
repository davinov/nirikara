//! Gallery: a sound section, and the volume OSD and output notice stories.

use super::devices::{AudioDevice, Card, Devices};
use super::streams::Stream;
use super::{Audio, AudioState};
use adw::prelude::*;
use nirikara_core::Registry;
use nirikara_core::knobs::{Apply, on_enable, on_spin, on_switch, section, spin_row, switch_row};
use std::rc::Rc;

pub fn add(audio: &Rc<Audio>, reg: &mut Registry) {
    audio.state.set(Some(AudioState { volume: 0.6, muted: false }));
    audio.devices.set(sample());
    audio.streams.set(sample_streams());
    let row = section("Sound");
    let volume = spin_row("Volume", 1.0, 0.05, 0.6);
    let muted = switch_row("Muted", false);
    row.add_row(&volume);
    row.add_row(&muted);
    let (r, v, m, st) = (row.clone(), volume.clone(), muted.clone(), audio.state.clone());
    // Like on the real shell, a change shows the volume OSD.
    let (devices, streams) = (audio.devices.clone(), audio.streams.clone());
    let apply: Apply = Rc::new(move || {
        st.update(r.enables_expansion().then(|| AudioState { volume: v.value(), muted: m.is_active() }));
        if !r.enables_expansion() {
            devices.update(Devices::default());
            streams.update(Vec::new());
        } else if devices.get().outputs.is_empty() {
            devices.update(sample());
            streams.update(sample_streams());
        }
    });
    on_enable(&row, &apply);
    on_spin(&volume, &apply);
    on_switch(&muted, &apply);
    audio.state.subscribe(move |a| {
        if let Some(a) = a {
            volume.set_value(a.volume);
            muted.set_active(a.muted);
        }
    });
    reg.gallery_row("hardware", "", &row);
    reg.gallery_story("Island: volume OSD", |i| i.flash_osd("audio-volume-medium-symbolic", 0.6));
    reg.gallery_story("Island: audio output notice", |i| {
        i.flash_notice(super::OUTPUT_NOTICE, &super::output_icon("audio-headphones"), "WF-C510")
    });
    let st = audio.streams.clone();
    reg.gallery_story("Sound: apps", move |i| {
        st.update(sample_streams());
        i.open_quick("sound");
    });
    let st = audio.streams.clone();
    reg.gallery_story("Sound: no app plays", move |i| {
        st.update(Vec::new());
        i.open_quick("sound");
    });
}

/// A browser and a music player; the music is muted.
fn sample_streams() -> Vec<Stream> {
    let app = |index, name: &str, icon: &str, volume, muted| Stream {
        index,
        name: name.into(),
        icon: icon.into(),
        volume,
        muted,
    };
    vec![app(41, "Firefox", "web-browser", 0.8, false), app(57, "Music", "multimedia-player", 0.45, true)]
}

/// Built-in speakers and microphone, a screen, and Bluetooth headphones with codecs.
fn sample() -> Devices {
    let dev = |name: &str, title: &str, subtitle: &str, icon: &str, card: &str| AudioDevice {
        name: name.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        icon: icon.into(),
        card: card.into(),
    };
    let profiles = [
        ("a2dp-sink-ldac", "High Fidelity · LDAC"),
        ("a2dp-sink-aac", "High Fidelity · AAC"),
        ("a2dp-sink-sbc", "High Fidelity · SBC"),
        ("headset-head-unit-msbc", "Headset · mSBC"),
    ];
    Devices {
        outputs: vec![
            dev("speaker", "Speaker", "Built-in Audio", "audio-speakers", "alsa_card.0"),
            dev("hdmi", "PL3461WQ", "HDMI / DisplayPort 1", "video-display", "alsa_card.0"),
            dev("bluez_output.AA", "WF-C510", "", "audio-headphones", "bluez_card.AA"),
        ],
        inputs: vec![dev("mic", "Microphones", "Built-in Audio", "audio-input-microphone", "alsa_card.0")],
        default_output: "speaker".into(),
        default_input: "mic".into(),
        cards: vec![Card {
            name: "bluez_card.AA".into(),
            title: "WF-C510".into(),
            active: "a2dp-sink-aac".into(),
            profiles: profiles.iter().map(|(n, d)| (n.to_string(), d.to_string())).collect(),
        }],
    }
}

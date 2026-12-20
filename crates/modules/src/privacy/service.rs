//! Which apps use the microphone, a camera or a screen share, from the PipeWire
//! graph. `pw-dump --monitor` prints each change as a JSON array of objects.
//! Each link from a source node to an app tells who uses what.

use nirikara_core::{Observable, cmd};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The apps using each device, by name. Empty: not in use.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InUse {
    pub mic: Vec<String>,
    pub camera: Vec<String>,
    pub screen: Vec<String>,
}

/// The first app that uses the microphone: a call, for the call pill.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Call {
    pub app: String,
    /// The process that records, from PipeWire.
    pub pid: Option<i32>,
    /// Its program's name, such as `firefox`.
    pub binary: Option<String>,
    /// The same app also uses a camera.
    pub camera: bool,
}

const SOURCE: &str = "@DEFAULT_AUDIO_SOURCE@";

pub struct Privacy {
    pub state: Rc<Observable<InUse>>,
    pub call: Rc<Observable<Option<Call>>>,
    /// Whether the default microphone is muted. Read only while it is in use.
    pub muted: Rc<Observable<bool>>,
}

impl Privacy {
    pub fn new() -> Rc<Self> {
        let state = Observable::new(InUse::default());
        let call = Observable::new(None);
        let muted = Observable::new(false);
        let this = Rc::new(Self { state: state.clone(), call: call.clone(), muted: muted.clone() });
        if nirikara_core::is_fake() {
            return this;
        }
        let objects = RefCell::new(HashMap::<u64, Value>::new());
        let text = RefCell::new(String::new());
        let (st, call_st) = (state.clone(), call.clone());
        cmd::watch_lines(&["pw-dump", "--monitor", "--no-colors"], move |line| {
            let mut t = text.borrow_mut();
            t.push_str(line);
            // Each array ends with a "]" alone on its line.
            if line != "]" {
                return true;
            }
            let changes: Vec<Value> = serde_json::from_str(&t).unwrap_or_default();
            t.clear();
            let mut objects = objects.borrow_mut();
            for o in changes {
                let Some(id) = o["id"].as_u64() else { continue };
                match o["info"].is_null() {
                    true => objects.remove(&id),
                    false => objects.insert(id, o),
                };
            }
            let (used, call) = in_use(&objects);
            // A mute changes the source node, so this runs again then.
            if call.is_some() {
                let m = muted.clone();
                nirikara_core::spawn(async move {
                    if let Ok(out) = cmd::run(&["wpctl", "get-volume", SOURCE]).await {
                        m.update(out.contains("[MUTED]"));
                    }
                });
            }
            st.update(used);
            call_st.update(call);
            true
        });
        this
    }

    /// Mutes or unmutes the default microphone.
    pub fn toggle_mute(&self) {
        if nirikara_core::is_fake() {
            return self.muted.update(!self.muted.get());
        }
        cmd::spawn(&["wpctl", "set-mute", SOURCE, "toggle"]);
    }
}

/// The apps linked to a microphone, a camera or a screen cast node, and the
/// first app on the microphone.
fn in_use(objects: &HashMap<u64, Value>) -> (InUse, Option<Call>) {
    let mut used = InUse::default();
    let mut callers = Vec::<Call>::new();
    let props = |id: &Value| id.as_u64().and_then(|id| objects.get(&id)).map(|o| &o["info"]["props"]);
    for link in objects.values().filter(|o| o["type"] == "PipeWire:Interface:Link") {
        let (Some(from), Some(to)) = (props(&link["info"]["output-node-id"]), props(&link["info"]["input-node-id"])) else {
            continue;
        };
        let list = match from["media.class"].as_str() {
            Some("Audio/Source") => &mut used.mic,
            Some("Video/Source") if from.get("device.api").is_some() => &mut used.camera,
            // A stream that is not a device: a screen cast, from niri.
            Some("Video/Source" | "Stream/Output/Video") => &mut used.screen,
            _ => continue,
        };
        let Some(app) = to["application.name"].as_str().or(to["node.name"].as_str()) else { continue };
        if !list.iter().any(|a| a == app) {
            list.push(app.into());
        }
        if from["media.class"] == "Audio/Source" && !callers.iter().any(|c| c.app == app) {
            // A number from PipeWire's own clients, a string from others.
            let pid = &to["application.process.id"];
            let pid = pid.as_i64().or_else(|| pid.as_str()?.parse().ok()).and_then(|p| i32::try_from(p).ok());
            let binary = to["application.process.binary"].as_str().map(String::from);
            callers.push(Call { app: app.into(), pid, binary, camera: false });
        }
    }
    for list in [&mut used.mic, &mut used.camera, &mut used.screen] {
        list.sort();
    }
    let call = callers.into_iter().min_by(|a, b| a.app.cmp(&b.app)).map(|c| Call { camera: used.camera.contains(&c.app), ..c });
    (used, call)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_apps_from_links() {
        let node = |id: u64, props: Value| (id, json!({"id": id, "type": "PipeWire:Interface:Node", "info": {"props": props}}));
        let link = |id: u64, from: u64, to: u64| {
            (id, json!({"id": id, "type": "PipeWire:Interface:Link", "info": {"output-node-id": from, "input-node-id": to}}))
        };
        let objects: HashMap<u64, Value> = [
            node(1, json!({"media.class": "Audio/Source"})),
            node(2, json!({"media.class": "Video/Source", "device.api": "libcamera"})),
            node(3, json!({"media.class": "Video/Source", "node.name": "niri"})),
            node(4, json!({"media.class": "Audio/Sink"})),
            node(10, json!({"application.name": "Firefox"})),
            node(11, json!({"node.name": "zoom"})),
            node(12, json!({"application.name": "OBS Studio"})),
            node(13, json!({"application.name": "parec"})),
            link(20, 1, 10),
            link(21, 1, 10),
            link(22, 2, 11),
            link(23, 3, 12),
            link(24, 4, 13),
            link(25, 1, 11),
        ]
        .into();
        let (used, call) = in_use(&objects);
        assert_eq!(used.mic, ["Firefox", "zoom"]);
        assert_eq!(used.camera, ["zoom"]);
        assert_eq!(used.screen, ["OBS Studio"]);
        assert_eq!(call, Some(Call { app: "Firefox".into(), ..Default::default() }));
    }

    #[test]
    fn the_call_has_a_pid_and_the_camera() {
        let objects: HashMap<u64, Value> = [
            (1, json!({"id": 1, "type": "PipeWire:Interface:Node", "info": {"props": {"media.class": "Audio/Source"}}})),
            (2, json!({"id": 2, "type": "PipeWire:Interface:Node", "info": {"props": {"media.class": "Video/Source", "device.api": "v4l2"}}})),
            (10, json!({"id": 10, "type": "PipeWire:Interface:Node", "info": {"props": {
                "application.name": "Zoom", "application.process.id": "4242", "application.process.binary": "zoom"}}})),
            (20, json!({"id": 20, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 1, "input-node-id": 10}})),
            (21, json!({"id": 21, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 2, "input-node-id": 10}})),
        ]
        .into();
        let (_, call) = in_use(&objects);
        assert_eq!(call, Some(Call { app: "Zoom".into(), pid: Some(4242), binary: Some("zoom".into()), camera: true }));
    }
}

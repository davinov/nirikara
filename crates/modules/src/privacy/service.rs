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

pub struct Privacy {
    pub state: Rc<Observable<InUse>>,
}

impl Privacy {
    pub fn new() -> Rc<Self> {
        let state = Observable::new(InUse::default());
        let objects = RefCell::new(HashMap::<u64, Value>::new());
        let text = RefCell::new(String::new());
        let st = state.clone();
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
            st.update(in_use(&objects, ours));
            true
        });
        Rc::new(Self { state })
    }
}

/// The apps linked to a microphone, a camera or a screen cast node.
fn in_use(objects: &HashMap<u64, Value>, ours: impl Fn(u64) -> bool) -> InUse {
    let mut used = InUse::default();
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
        // The shell's own recorder: the capture module already shows it.
        if to["application.process.id"].as_u64().is_some_and(&ours) {
            continue;
        }
        let Some(app) = to["application.name"].as_str().or(to["node.name"].as_str()) else { continue };
        if !list.iter().any(|a| a == app) {
            list.push(app.into());
        }
    }
    for list in [&mut used.mic, &mut used.camera, &mut used.screen] {
        list.sort();
    }
    used
}

/// The process is a child of the shell.
fn ours(pid: u64) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { return false };
    // "pid (name) state ppid ...": the name can hold spaces.
    let ppid = stat.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().nth(1)?.parse::<u32>().ok());
    ppid == Some(std::process::id())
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
            node(12, json!({"application.name": "gst-launch-1.0", "application.process.id": 42})),
            node(13, json!({"application.name": "parec"})),
            link(20, 1, 10),
            link(21, 1, 10),
            link(22, 2, 11),
            link(23, 3, 12),
            link(24, 4, 13),
            link(25, 1, 11),
        ]
        .into();
        let used = in_use(&objects, |pid| pid == 42);
        assert_eq!(used.mic, ["Firefox", "zoom"]);
        assert_eq!(used.camera, ["zoom"]);
        assert!(used.screen.is_empty(), "the shell's own recording is skipped");
        assert!(!ours(u64::MAX));
    }
}

//! Which apps use the microphone, a camera or a screen share, from the PipeWire
//! graph. `pw-dump --monitor` prints each change as a JSON array of objects.
//! Each link from a source node to an app tells who uses what.
//! Location comes from geoclue's `InUse` property. It does not say which app:
//! only geoclue's agent (GNOME Shell) learns that.

use gtk::gio;
use nirikara_core::{Observable, cmd, dbus};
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
    /// An app uses the location, through geoclue.
    pub location: bool,
}

pub struct Privacy {
    pub state: Rc<Observable<InUse>>,
    /// Kept alive to get geoclue's changes.
    geoclue: RefCell<Option<gio::DBusProxy>>,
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
            let used = InUse { location: st.get().location, ..in_use(&objects) };
            st.update(used);
            true
        });
        let this = Rc::new(Self { state, geoclue: RefCell::new(None) });
        watch_geoclue(&this);
        this
    }
}

/// Follows geoclue's `InUse`. geoclue starts when an app asks for the location
/// and stops a while after, so do not start it, and follow its owner.
fn watch_geoclue(this: &Rc<Privacy>) {
    if nirikara_core::is_fake() {
        return;
    }
    let weak = Rc::downgrade(this);
    nirikara_core::spawn(async move {
        let proxy = match gio::DBusProxy::for_bus_future(
            gio::BusType::System,
            gio::DBusProxyFlags::DO_NOT_AUTO_START,
            None,
            "org.freedesktop.GeoClue2",
            "/org/freedesktop/GeoClue2/Manager",
            "org.freedesktop.GeoClue2.Manager",
        )
        .await
        {
            Ok(p) => p,
            Err(e) => return eprintln!("privacy: geoclue: {e}"),
        };
        let Some(this) = weak.upgrade() else { return };
        let st = this.state.clone();
        let read = move |p: &gio::DBusProxy| {
            let location = dbus::prop(p, "InUse").unwrap_or(false);
            st.update(InUse { location, ..st.get() });
        };
        read(&proxy);
        // Also called when geoclue stops: its properties are then gone.
        dbus::on_props_changed(&proxy, read);
        this.geoclue.replace(Some(proxy));
    });
}

/// The apps linked to a microphone, a camera or a screen cast node.
fn in_use(objects: &HashMap<u64, Value>) -> InUse {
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
        let used = in_use(&objects);
        assert_eq!(used.mic, ["Firefox", "zoom"]);
        assert_eq!(used.camera, ["zoom"]);
        assert_eq!(used.screen, ["OBS Studio"]);
    }
}

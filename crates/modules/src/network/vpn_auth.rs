//! VPN secrets, the way GNOME Shell gets them: each VPN plugin has an auth
//! dialog. With `--external-ui-mode`, it only prints the fields to ask, and the
//! shell asks them in its own prompt. A plugin without that mode (OpenConnect)
//! shows its own window and prints the secrets.

use super::agent::Field;
use gtk::{gio, glib};
use nmrs::agent::{SecretAgentFlags, SecretRequest};
use std::collections::HashMap;

pub struct Plugin {
    dialog: String,
    external: bool,
    hints: bool,
}

/// The plugin of a VPN service, from its `.name` file. `None` when it has no auth dialog.
pub fn find(service: &str) -> Option<Plugin> {
    std::fs::read_dir("/usr/lib/NetworkManager/VPN").ok()?.flatten().find_map(|e| {
        let file = glib::KeyFile::new();
        file.load_from_file(e.path(), glib::KeyFileFlags::NONE).ok()?;
        (file.string("VPN Connection", "service").ok()? == service).then_some(())?;
        let flag = |key| file.boolean("GNOME", key).unwrap_or(false);
        Some(Plugin {
            dialog: file.string("GNOME", "auth-dialog").ok()?.into(),
            external: flag("supports-external-ui-mode"),
            hints: flag("supports-hints"),
        })
    })
}

/// What the auth dialog gave.
#[derive(Debug, Default, PartialEq)]
pub struct Answer {
    pub title: String,
    pub message: String,
    /// The fields the user must fill. None: `known` is the whole answer.
    pub fields: Vec<Field>,
    pub known: HashMap<String, String>,
}

/// Runs the plugin's auth dialog. `None` when it failed or the user closed its window.
pub async fn run(plugin: &Plugin, req: &SecretRequest, running: impl FnOnce(gio::Subprocess)) -> Option<Answer> {
    let mut argv = vec![plugin.dialog.clone(), "-u".into(), req.connection_uuid.clone()];
    argv.extend(["-n".into(), req.connection_id.clone(), "-s".into(), service(req)]);
    if plugin.external {
        argv.push("--external-ui-mode".into());
    }
    if req.flags.contains(SecretAgentFlags::ALLOW_INTERACTION) {
        argv.push("-i".into());
    }
    if req.flags.contains(SecretAgentFlags::REQUEST_NEW) {
        argv.push("-r".into());
    }
    if plugin.hints {
        req.hints.iter().for_each(|h| argv.extend(["-t".into(), h.clone()]));
    }
    let argv: Vec<&std::ffi::OsStr> = argv.iter().map(|a| a.as_ref()).collect();
    let flags = gio::SubprocessFlags::STDIN_PIPE | gio::SubprocessFlags::STDOUT_PIPE;
    let child = gio::Subprocess::newv(&argv, flags).map_err(|e| eprintln!("network: VPN auth dialog: {e}")).ok()?;
    running(child.clone());

    let input = details(&data(req.connection_path.as_str()).await, &req.existing_secrets);
    let (out, _) = child.communicate_utf8_future(Some(input)).await.ok()?;
    child.wait_future().await.ok()?;
    if !child.is_successful() {
        return None;
    }
    let out = out.unwrap_or_default();
    if plugin.external { parse_ui(&out) } else { Some(Answer { known: parse_pairs(&out), ..Default::default() }) }
}

fn service(req: &SecretRequest) -> String {
    match &req.setting {
        nmrs::agent::SecretSetting::Vpn { service_type, .. } => service_type.clone(),
        _ => String::new(),
    }
}

/// The connection's `vpn.data`. NetworkManager sends it with the request, but
/// nmrs does not pass it on, so ask for the settings again.
async fn data(path: &str) -> HashMap<String, String> {
    let get = async {
        let bus = gio::bus_get_future(gio::BusType::System).await.ok()?;
        let reply = bus
            .call_future(
                Some("org.freedesktop.NetworkManager"),
                path,
                "org.freedesktop.NetworkManager.Settings.Connection",
                "GetSettings",
                None,
                Some(glib::VariantTy::new("(a{sa{sv}})").unwrap()),
                gio::DBusCallFlags::NONE,
                -1,
            )
            .await
            .ok()?;
        let settings: HashMap<String, HashMap<String, glib::Variant>> = reply.child_value(0).get()?;
        settings.get("vpn")?.get("data")?.get()
    };
    get.await.unwrap_or_default()
}

/// What the auth dialog reads on stdin. QUIT is for the old protocol: the
/// dialog waits for it after it prints the secrets. It reads one byte at a time,
/// so QUIT stays in the pipe until then. A line that starts with `=` goes on
/// the value above it: that is how a value keeps its newlines.
fn details(data: &HashMap<String, String>, secrets: &HashMap<String, String>) -> String {
    let mut s = String::new();
    let lines = |v: &str| v.replace('\n', "\n=");
    data.iter().for_each(|(k, v)| s += &format!("DATA_KEY={k}\nDATA_VAL={}\n\n", lines(v)));
    secrets.iter().for_each(|(k, v)| s += &format!("SECRET_KEY={k}\nSECRET_VAL={}\n\n", lines(v)));
    s + "DONE\n\nQUIT\n\n"
}

/// External UI mode: a key file. Each group but the first is a secret.
fn parse_ui(out: &str) -> Option<Answer> {
    const UI: &str = "VPN Plugin UI";
    let file = glib::KeyFile::new();
    file.load_from_data(out, glib::KeyFileFlags::NONE).ok()?;
    if file.integer(UI, "Version").ok()? != 2 {
        return None;
    }
    let mut answer = Answer {
        title: file.string(UI, "Title").map(String::from).unwrap_or_default(),
        message: file.string(UI, "Description").map(String::from).unwrap_or_default(),
        ..Default::default()
    };
    for group in file.groups().iter().filter(|g| *g != UI) {
        let get = |key| file.string(group, key).map(String::from).unwrap_or_default();
        let flag = |key| file.boolean(group, key).unwrap_or(false);
        let value = get("Value");
        if flag("ShouldAsk") {
            let secret = flag("IsSecret") && !flag("ForceEcho");
            answer.fields.push(Field { key: group.to_string(), label: get("Label"), secret, value });
        } else if !value.is_empty() {
            answer.known.insert(group.to_string(), value);
        }
    }
    Some(answer)
}

/// The old protocol: a key line, then a value line, until an empty line.
fn parse_pairs(out: &str) -> HashMap<String, String> {
    let mut lines = out.lines();
    let mut secrets = HashMap::new();
    while let (Some(k), Some(v)) = (lines.next(), lines.next()) {
        if k.is_empty() {
            break;
        }
        secrets.insert(k.to_string(), v.to_string());
    }
    secrets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_fields_to_ask() {
        let out = "[VPN Plugin UI]\nVersion=2\nDescription=Log in to “Work”.\nTitle=Authentication required\n\n\
            [password]\nValue=old\nLabel=Password\nIsSecret=true\nShouldAsk=true\nForceEcho=false\n\n\
            [cert-pass]\nValue=\nLabel=Certificate password\nIsSecret=true\nShouldAsk=false\n\n\
            [no-secret]\nValue=true\nLabel=\nIsSecret=true\nShouldAsk=false\n";
        let a = parse_ui(out).unwrap();
        assert_eq!(a.title, "Authentication required");
        assert_eq!(a.message, "Log in to “Work”.");
        let f = Field { key: "password".into(), label: "Password".into(), secret: true, value: "old".into() };
        assert_eq!(a.fields, vec![f]);
        assert_eq!(a.known, HashMap::from([("no-secret".into(), "true".into())]));
        assert_eq!(parse_ui("[VPN Plugin UI]\nVersion=1\n"), None);
    }

    #[test]
    fn reads_the_old_protocol() {
        let s = parse_pairs("cookie\nabc\ngateway\nvpn.example.com\n\n\n");
        assert_eq!(s.len(), 2);
        assert_eq!(s["gateway"], "vpn.example.com");
    }

    #[test]
    fn writes_the_details() {
        let d = details(&HashMap::from([("username".into(), "alice".into())]), &HashMap::new());
        assert_eq!(d, "DATA_KEY=username\nDATA_VAL=alice\n\nDONE\n\nQUIT\n\n");
    }

    #[test]
    fn keeps_newlines_in_values() {
        let d = details(&HashMap::new(), &HashMap::from([("cert-pass".into(), "a\nb".into())]));
        assert_eq!(d, "SECRET_KEY=cert-pass\nSECRET_VAL=a\n=b\n\nDONE\n\nQUIT\n\n");
    }
}

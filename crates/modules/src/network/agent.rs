//! NetworkManager secret agent: NetworkManager asks it for a Wi-Fi or VPN
//! password when a connection has none, or the saved one was refused. The agent
//! asks the user in the island, one request at a time.
//!
//! Only root may call an agent (NetworkManager's bus policy), so another app
//! cannot fake a prompt to phish a password.

use super::vpn_auth;
use gtk::gio;
use gtk::gio::prelude::*;
use gtk::glib::variant::{FromVariant, ObjectPath};
use gtk::glib::{self, Variant};
use nirikara_core::{Observable, Shell};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::{Rc, Weak};

pub const PAGE: &str = "network-secrets";

const NM: &str = "org.freedesktop.NetworkManager";
const IFACE: &str = "org.freedesktop.NetworkManager.SecretAgent";
/// NetworkManager calls agents at this path only.
const PATH: &str = "/org/freedesktop/NetworkManager/SecretAgent";
const XML: &str = r#"<node><interface name="org.freedesktop.NetworkManager.SecretAgent">
  <method name="GetSecrets">
    <arg type="a{sa{sv}}" direction="in"/><arg type="o" direction="in"/><arg type="s" direction="in"/>
    <arg type="as" direction="in"/><arg type="u" direction="in"/><arg type="a{sa{sv}}" direction="out"/>
  </method>
  <method name="CancelGetSecrets"><arg type="o" direction="in"/><arg type="s" direction="in"/></method>
  <method name="SaveSecrets"><arg type="a{sa{sv}}" direction="in"/><arg type="o" direction="in"/></method>
  <method name="DeleteSecrets"><arg type="a{sa{sv}}" direction="in"/><arg type="o" direction="in"/></method>
</interface></node>"#;

type Invocation = gio::DBusMethodInvocation;

/// One entry of the prompt.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// The secret's name for NetworkManager, or the VPN plugin.
    pub key: String,
    pub label: String,
    /// Hidden as you type.
    pub secret: bool,
    /// Filled in at first.
    pub value: String,
}

/// What the prompt shows.
#[derive(Clone, Default, PartialEq)]
pub struct View {
    pub icon: &'static str,
    pub title: String,
    pub message: String,
    pub fields: Vec<Field>,
    /// The shortest a secret field may be. WPA personal: 8 characters.
    pub min_len: usize,
}

impl View {
    fn wifi(name: &str, ask_identity: bool, min_len: usize) -> View {
        let field = |key: &str, label: &str, secret| Field {
            key: key.into(),
            label: label.into(),
            secret,
            value: String::new(),
        };
        let mut fields = vec![field("password", "Password", true)];
        if ask_identity {
            // 802.1X (enterprise) asks for a user name when the connection has none.
            fields.insert(0, field("identity", "User name", false));
        }
        let message = format!("Enter the password for “{name}”.");
        View { icon: "network-wireless-symbolic", title: "Wi-Fi Password".into(), message, fields, min_len }
    }

    fn vpn(name: &str, answer: &vpn_auth::Answer) -> View {
        let or = |s: &str, default: String| if s.is_empty() { default } else { s.to_string() };
        View {
            icon: "network-vpn-symbolic",
            title: or(&answer.title, "VPN Password".into()),
            message: or(&answer.message, format!("Enter the password for “{name}”.")),
            fields: answer.fields.clone(),
            min_len: 0,
        }
    }
}

enum Kind {
    Psk,
    Eap,
    /// The secrets the plugin already knows, sent with the user's answers.
    Vpn(HashMap<String, String>),
}

struct Request {
    path: String,
    view: View,
    kind: Kind,
    /// `None` in the gallery.
    call: Option<gio::DBusMethodInvocation>,
}

/// The connection's settings, by setting name, as NetworkManager sends them.
pub type Settings = HashMap<String, HashMap<String, Variant>>;

pub const ALLOW_INTERACTION: u32 = 0x1;
pub const REQUEST_NEW: u32 = 0x2;

/// A GetSecrets call from NetworkManager.
pub struct Ask {
    pub path: String,
    pub settings: Settings,
    pub hints: Vec<String>,
    pub flags: u32,
}

impl Ask {
    pub fn get<T: FromVariant>(&self, setting: &str, key: &str) -> Option<T> {
        self.settings.get(setting)?.get(key)?.get()
    }
}

pub struct Agent {
    shell: Weak<Shell>,
    pub view: Rc<Observable<Option<View>>>,
    queue: RefCell<VecDeque<Request>>,
    /// VPN requests whose auth dialog has not answered yet, by connection path.
    /// Withdrawing one cancels it, even before its dialog starts.
    vpn: RefCell<Vec<(String, gio::Cancellable)>>,
    /// NetworkManager's unique bus name: the only caller the agent answers.
    nm: RefCell<Option<String>>,
}

impl Agent {
    pub fn new(shell: &Rc<Shell>) -> Rc<Self> {
        let view = Observable::new(None);
        Rc::new(Agent {
            shell: Rc::downgrade(shell),
            view,
            queue: RefCell::default(),
            vpn: RefCell::default(),
            nm: RefCell::default(),
        })
    }

    /// Gallery: a sample request.
    pub fn fake_request(&self) {
        let view = View::wifi("Café Wi-Fi", false, 8);
        self.begin(Request { path: "gallery".into(), view, kind: Kind::Psk, call: None });
    }

    /// Gallery: a sample VPN request, as OpenVPN asks it.
    pub fn fake_vpn_request(&self) {
        let field =
            |key: &str, label: &str| Field { key: key.into(), label: label.into(), secret: true, value: String::new() };
        let answer = vpn_auth::Answer {
            title: "Authentication required".into(),
            message: "You need to authenticate to access the Virtual Private Network “Work”.".into(),
            fields: vec![
                field("password", "Password"),
                field("x-dynamic-challenge:challenge-response", "Challenge response"),
            ],
            known: HashMap::new(),
        };
        let view = View::vpn("Work", &answer);
        self.begin(Request { path: "gallery-vpn".into(), view, kind: Kind::Vpn(answer.known), call: None });
    }

    fn handle(self: &Rc<Self>, sender: Option<&str>, method: &str, args: &Variant, call: Invocation) {
        // NetworkManager's bus policy already lets only root call an agent. Check it anyway.
        if sender.is_none() || sender != self.nm.borrow().as_deref() {
            return call.return_dbus_error("org.freedesktop.DBus.Error.AccessDenied", "not NetworkManager");
        }
        match method {
            "GetSecrets" => {
                let Some((settings, path, setting, hints, flags)) =
                    args.get::<(Settings, ObjectPath, String, Vec<String>, u32)>()
                else {
                    return fail(Some(call), "NoSecrets");
                };
                self.ask(&setting, Ask { path: path.to_string(), settings, hints, flags }, call);
            }
            "CancelGetSecrets" => {
                self.withdraw(args.child_get::<ObjectPath>(0).as_str());
                call.return_value(None);
            }
            // SaveSecrets, DeleteSecrets: the shell keeps no secrets.
            _ => call.return_value(None),
        }
    }

    fn ask(self: &Rc<Self>, setting: &str, ask: Ask, call: Invocation) {
        let interactive = ask.flags & ALLOW_INTERACTION != 0;
        let (view, kind) = match setting {
            "802-11-wireless-security" if interactive => {
                let ssid = ask.get::<Vec<u8>>("802-11-wireless", "ssid").unwrap_or_default();
                (View::wifi(&String::from_utf8_lossy(&ssid), false, 8), Kind::Psk)
            }
            "802-1x" if interactive => {
                let id = ask.get::<String>("connection", "id").unwrap_or_default();
                (View::wifi(&id, ask.get::<String>("802-1x", "identity").is_none(), 1), Kind::Eap)
            }
            // Like GNOME Shell, run the plugin's dialog even without interaction: it may know the secrets.
            "vpn" if let Some(plugin) = ask.get::<String>("vpn", "service-type").and_then(|s| vpn_auth::find(&s)) => {
                // Track it now: NetworkManager may withdraw it before the task runs.
                let cancel = gio::Cancellable::new();
                self.vpn.borrow_mut().push((ask.path.clone(), cancel.clone()));
                let this = self.clone();
                nirikara_core::spawn(async move { this.ask_vpn(plugin, ask, call, cancel).await });
                return;
            }
            // NoSecrets (not UserCanceled) lets NetworkManager ask the next agent.
            _ => return fail(Some(call), "NoSecrets"),
        };
        self.begin(Request { path: ask.path, view, kind, call: Some(call) });
    }

    async fn ask_vpn(&self, plugin: vpn_auth::Plugin, ask: Ask, call: Invocation, cancel: gio::Cancellable) {
        let answer = if cancel.is_cancelled() {
            None
        } else {
            let stop = |child: gio::Subprocess| {
                cancel.connect_cancelled_local(move |_| child.force_exit());
            };
            // The task stops when the module stops: close the dialog with it.
            let mut guard = CancelOnDrop(Some(cancel.clone()));
            let answer = vpn_auth::run(&plugin, &ask, stop).await;
            guard.0 = None;
            answer
        };
        self.vpn.borrow_mut().retain(|(_, c)| *c != cancel);
        if cancel.is_cancelled() {
            return fail(Some(call), "AgentCanceled");
        }
        match answer {
            None => fail(Some(call), "UserCanceled"),
            Some(a) if a.fields.is_empty() => reply(Some(call), "vpn", [("secrets", a.known.to_variant())]),
            Some(a) => {
                let id = ask.get::<String>("connection", "id").unwrap_or_default();
                let view = View::vpn(&id, &a);
                self.begin(Request { path: ask.path, view, kind: Kind::Vpn(a.known), call: Some(call) });
            }
        }
    }

    fn begin(&self, req: Request) {
        let first = {
            let mut queue = self.queue.borrow_mut();
            queue.push_back(req);
            queue.len() == 1
        };
        if first {
            self.show_front();
        }
    }

    /// Shows the first request, or closes the prompt.
    fn show_front(&self) {
        let view = self.queue.borrow().front().map(|r| r.view.clone());
        let Some(shell) = self.shell.upgrade() else { return };
        let shown = view.is_some();
        self.view.set(view);
        if shown {
            shell.focused_island().into_iter().for_each(|i| i.show(PAGE));
        } else {
            shell.islands().iter().for_each(|i| i.close(PAGE));
        }
    }

    /// The user's answers, one per field of the view.
    pub fn answer(&self, values: Vec<String>) {
        let Some(req) = self.queue.borrow_mut().pop_front() else { return };
        let mut answers: HashMap<String, String> = req.view.fields.iter().map(|f| f.key.clone()).zip(values).collect();
        // VPN plugins may name a field "password" too: take it out only for Wi-Fi.
        let mut password = || answers.remove("password").unwrap_or_default().to_variant();
        match req.kind {
            Kind::Psk => reply(req.call, "802-11-wireless-security", [("psk", password())]),
            Kind::Eap => {
                let mut secrets = vec![("password", password())];
                secrets.extend(answers.remove("identity").map(|i| ("identity", i.to_variant())));
                reply(req.call, "802-1x", secrets);
            }
            Kind::Vpn(mut known) => {
                known.extend(answers);
                reply(req.call, "vpn", [("secrets", known.to_variant())]);
            }
        }
        self.show_front();
    }

    /// The user closed the prompt (Cancel, Escape).
    pub fn cancel(&self) {
        let Some(req) = self.queue.borrow_mut().pop_front() else { return };
        fail(req.call, "UserCanceled");
        self.show_front();
    }

    /// NetworkManager stopped: drops every request and closes the prompt.
    /// Their calls can no longer be answered.
    fn withdraw_all(&self) {
        let all: Vec<_> = self.vpn.borrow().iter().map(|(_, c)| c.clone()).collect();
        all.iter().for_each(|c| c.cancel());
        let had = !self.queue.borrow().is_empty();
        self.queue.borrow_mut().clear();
        if had {
            self.show_front();
        }
    }

    /// NetworkManager withdrew a request (CancelGetSecrets).
    fn withdraw(&self, path: &str) {
        let vpn: Vec<_> = self.vpn.borrow().iter().filter(|(p, _)| p == path).map(|(_, c)| c.clone()).collect();
        vpn.iter().for_each(|c| c.cancel());
        let front = self.queue.borrow().front().is_some_and(|r| r.path == path);
        let gone: VecDeque<_> = {
            let mut queue = self.queue.borrow_mut();
            let (gone, kept) = queue.drain(..).partition(|r| r.path == path);
            *queue = kept;
            gone
        };
        gone.into_iter().for_each(|r| fail(r.call, "AgentCanceled"));
        if front {
            self.show_front();
        }
    }
}

/// Cancels when dropped, unless it was cleared first.
struct CancelOnDrop(Option<gio::Cancellable>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(c) = self.0.take() {
            c.cancel();
        }
    }
}

/// Answers GetSecrets with the secrets of one setting.
fn reply<'a>(call: Option<Invocation>, setting: &str, secrets: impl IntoIterator<Item = (&'a str, Variant)>) {
    if let Some(call) = call {
        let secrets: HashMap<String, Variant> = secrets.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        call.return_value(Some(&(HashMap::from([(setting.to_string(), secrets)]),).to_variant()));
    }
}

/// Answers GetSecrets with an error: NoSecrets, UserCanceled or AgentCanceled.
fn fail(call: Option<Invocation>, error: &str) {
    if let Some(call) = call {
        call.return_dbus_error(&format!("{IFACE}.{error}"), error);
    }
}

/// Exports the agent on the system bus, and registers it each time
/// NetworkManager's bus name appears: at start, and again after it restarts,
/// since it then forgets every agent. When the module stops, NetworkManager
/// forgets the agent, and the object goes away.
pub fn register(agent: &Rc<Agent>) {
    let weak = Rc::downgrade(agent);
    nirikara_core::spawn(async move {
        let conn = match gio::bus_get_future(gio::BusType::System).await {
            Ok(c) => c,
            Err(e) => return eprintln!("network: no system bus: {e}"),
        };
        let info = gio::DBusNodeInfo::for_xml(XML).expect("valid XML").lookup_interface(IFACE).expect("in the XML");
        let w = weak.clone();
        // gio calls us outside the module's scope. Enter it again, so a VPN
        // dialog task stops when the module stops.
        let scope = nirikara_core::Scope::current().as_ref().map(Rc::downgrade);
        let object = conn
            .register_object(PATH, &info)
            .method_call(move |_, sender, _, _, method, args, call| {
                match (w.upgrade(), scope.as_ref().map(|s| s.upgrade())) {
                    (Some(a), None) => a.handle(sender, method, &args, call),
                    (Some(a), Some(Some(s))) => s.run(|| a.handle(sender, method, &args, call)),
                    _ => fail(Some(call), "NoSecrets"),
                }
            })
            .build();
        let id = match object {
            Ok(id) => id,
            Err(e) => return eprintln!("network: cannot export the secret agent: {e}"),
        };
        let w = weak.clone();
        let watch = gio::bus_watch_name_on_connection(
            &conn,
            NM,
            gio::BusNameWatcherFlags::NONE,
            move |conn, _, owner| {
                w.upgrade().into_iter().for_each(|a| *a.nm.borrow_mut() = Some(owner.to_string()));
                // VPN_HINTS: NetworkManager sends the hints that some VPN plugins ask for.
                let args = ("dev.nirikara.Shell", 0x1u32).to_variant();
                agent_manager(&conn, "RegisterWithCapabilities", Some(args), |r| {
                    if let Err(e) = r {
                        eprintln!("network: cannot register the secret agent: {e}");
                    }
                });
            },
            // Requests from the old NetworkManager can no longer be answered.
            move |_, _| {
                weak.upgrade().into_iter().for_each(|a| {
                    a.nm.take();
                    a.withdraw_all();
                })
            },
        );
        nirikara_core::on_drop(move || {
            gio::bus_unwatch_name(watch);
            agent_manager(&conn, "Unregister", None, |_| {});
            let _ = conn.unregister_object(id);
        });
    });
}

fn agent_manager(
    conn: &gio::DBusConnection,
    method: &str,
    args: Option<Variant>,
    done: impl FnOnce(Result<Variant, glib::Error>) + 'static,
) {
    let path = "/org/freedesktop/NetworkManager/AgentManager";
    let iface = "org.freedesktop.NetworkManager.AgentManager";
    conn.call(
        Some(NM),
        path,
        iface,
        method,
        args.as_ref(),
        None,
        gio::DBusCallFlags::NONE,
        -1,
        gio::Cancellable::NONE,
        done,
    );
}

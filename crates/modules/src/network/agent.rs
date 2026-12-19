//! NetworkManager secret agent: NetworkManager asks it for a Wi-Fi or VPN
//! password when a connection has none, or the saved one was refused. The agent
//! asks the user in the island, one request at a time. nmrs serves the D-Bus side.
//!
//! Only root may call an agent (NetworkManager's bus policy), so another app
//! cannot fake a prompt to phish a password.

use super::vpn_auth;
use futures_lite::StreamExt;
use futures_lite::stream::Boxed;
use gtk::gio;
use gtk::gio::prelude::*;
use nirikara_core::{Observable, Shell};
use nmrs::agent::{SecretAgent, SecretAgentFlags, SecretAgentHandle, SecretRequest, SecretResponder, SecretSetting};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::{Rc, Weak};

pub const PAGE: &str = "network-secrets";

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
    responder: Option<SecretResponder>,
}

enum Incoming {
    Ask(Box<SecretRequest>),
    Withdraw(String),
}

pub struct Agent {
    shell: Weak<Shell>,
    pub view: Rc<Observable<Option<View>>>,
    queue: RefCell<VecDeque<Request>>,
    /// VPN requests whose auth dialog has not answered yet, by connection path.
    /// Withdrawing one cancels it, even before its dialog starts.
    vpn: RefCell<Vec<(String, gio::Cancellable)>>,
}

impl Agent {
    pub fn new(shell: &Rc<Shell>) -> Rc<Self> {
        let view = Observable::new(None);
        Rc::new(Agent { shell: Rc::downgrade(shell), view, queue: RefCell::default(), vpn: RefCell::default() })
    }

    /// Gallery: a sample request.
    pub fn fake_request(&self) {
        let view = View::wifi("Café Wi-Fi", false, 8);
        self.begin(Request { path: "gallery".into(), view, kind: Kind::Psk, responder: None });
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
        self.begin(Request { path: "gallery-vpn".into(), view, kind: Kind::Vpn(answer.known), responder: None });
    }

    fn ask(self: &Rc<Self>, req: SecretRequest) {
        let interactive = req.flags.contains(SecretAgentFlags::ALLOW_INTERACTION);
        let (view, kind) = match &req.setting {
            SecretSetting::WifiPsk { ssid } if interactive => (View::wifi(ssid, false, 8), Kind::Psk),
            SecretSetting::WifiEap { identity, .. } if interactive => {
                (View::wifi(&req.connection_id, identity.is_none(), 1), Kind::Eap)
            }
            // Like GNOME Shell, run the plugin's dialog even without interaction: it may know the secrets.
            SecretSetting::Vpn { service_type, .. } if let Some(plugin) = vpn_auth::find(service_type) => {
                // Track it now: NetworkManager may withdraw it before the task runs.
                let cancel = gio::Cancellable::new();
                self.vpn.borrow_mut().push((req.connection_path.to_string(), cancel.clone()));
                let this = self.clone();
                nirikara_core::spawn(async move { this.ask_vpn(plugin, req, cancel).await });
                return;
            }
            // NoSecrets (not UserCanceled) lets NetworkManager ask the next agent.
            _ => return reply(Some(req.responder), |r| r.no_secrets()),
        };
        self.begin(Request { path: req.connection_path.to_string(), view, kind, responder: Some(req.responder) });
    }

    async fn ask_vpn(&self, plugin: vpn_auth::Plugin, req: SecretRequest, cancel: gio::Cancellable) {
        // Withdrawn: nmrs already answered NetworkManager, so stay quiet.
        let answer = if cancel.is_cancelled() {
            None
        } else {
            let stop = |child: gio::Subprocess| {
                cancel.connect_cancelled_local(move |_| child.force_exit());
            };
            // The task stops when the module stops: close the dialog with it.
            let mut guard = CancelOnDrop(Some(cancel.clone()));
            let answer = vpn_auth::run(&plugin, &req, stop).await;
            guard.0 = None;
            answer
        };
        self.vpn.borrow_mut().retain(|(_, c)| *c != cancel);
        if cancel.is_cancelled() {
            return;
        }
        let path = req.connection_path.to_string();
        match answer {
            None => reply(Some(req.responder), |r| r.cancel()),
            Some(a) if a.fields.is_empty() => reply(Some(req.responder), move |r| r.vpn_secrets(a.known)),
            Some(a) => {
                let view = View::vpn(&req.connection_id, &a);
                self.begin(Request { path, view, kind: Kind::Vpn(a.known), responder: Some(req.responder) });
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
        let mut password = || answers.remove("password").unwrap_or_default();
        match req.kind {
            Kind::Psk => reply(req.responder, move |r| r.wifi_psk(password())),
            Kind::Eap => {
                let password = password();
                reply(req.responder, move |r| r.wifi_eap(answers.remove("identity"), password))
            }
            Kind::Vpn(mut known) => {
                known.extend(answers);
                reply(req.responder, move |r| r.vpn_secrets(known));
            }
        }
        self.show_front();
    }

    /// The user closed the prompt (Cancel, Escape).
    pub fn cancel(&self) {
        let Some(req) = self.queue.borrow_mut().pop_front() else { return };
        reply(req.responder, |r| r.cancel());
        self.show_front();
    }

    /// NetworkManager stopped: drops every request and closes the prompt.
    fn withdraw_all(&self) {
        let all: Vec<_> = self.vpn.borrow().iter().map(|(_, c)| c.clone()).collect();
        all.iter().for_each(|c| c.cancel());
        let had = !self.queue.borrow().is_empty();
        self.queue.borrow_mut().clear();
        if had {
            self.show_front();
        }
    }

    /// NetworkManager withdrew a request. nmrs already answered it.
    fn withdraw(&self, path: &str) {
        let vpn: Vec<_> = self.vpn.borrow().iter().filter(|(p, _)| p == path).map(|(_, c)| c.clone()).collect();
        vpn.iter().for_each(|c| c.cancel());
        let front = self.queue.borrow().front().is_some_and(|r| r.path == path);
        self.queue.borrow_mut().retain(|r| r.path != path);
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

/// Sends the reply. nmrs only puts it on a channel, so it never waits.
fn reply<F: Future<Output = nmrs::Result<()>> + 'static>(
    responder: Option<SecretResponder>,
    send: impl FnOnce(SecretResponder) -> F,
) {
    if let Some(r) = responder {
        let f = send(r);
        nirikara_core::spawn(async move {
            // Fails only when NetworkManager already withdrew the request.
            let _ = f.await;
        });
    }
}

/// Registers the agent each time NetworkManager's bus name appears: at start,
/// and again after it restarts, since it then forgets every agent. nmrs needs
/// tokio, so the agent runs in its own thread with its own runtime, like the
/// tray. When the module stops, the thread ends and NetworkManager forgets the agent.
pub fn register(agent: &Rc<Agent>) {
    let (tx, rx) = async_channel::unbounded::<Incoming>();
    let (appeared_tx, appeared) = async_channel::unbounded::<()>();
    // With no system bus (a container), there is no NetworkManager to serve.
    // gio::bus_watch_name would panic there: GLib calls its "vanished" callback with no connection.
    let Ok(bus) = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE) else {
        return eprintln!("network: no system bus, no secret agent");
    };
    let weak = Rc::downgrade(agent);
    let watch = gio::bus_watch_name_on_connection(
        &bus,
        "org.freedesktop.NetworkManager",
        gio::BusNameWatcherFlags::NONE,
        move |_, _, _| {
            let _ = appeared_tx.try_send(());
        },
        // Requests from the old NetworkManager can no longer be answered.
        move |_, _| weak.upgrade().into_iter().for_each(|a| a.withdraw_all()),
    );
    nirikara_core::on_drop(move || gio::bus_unwatch_name(watch));
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
        rt.block_on(async move {
            let mut agent: Option<(SecretAgentHandle, Boxed<SecretRequest>)> = None;
            loop {
                let msg = match &mut agent {
                    None => match appeared.recv().await {
                        Ok(()) => None,
                        Err(_) => break,
                    },
                    Some((handle, requests)) => tokio::select! {
                        Some(r) = requests.next() => Some(Incoming::Ask(Box::new(r))),
                        Some(c) = handle.cancellations().next() => Some(Incoming::Withdraw(c.connection_path.to_string())),
                        r = appeared.recv() => match r {
                            Ok(()) => None,
                            Err(_) => break,
                        },
                    },
                };
                match msg {
                    Some(msg) => {
                        if tx.send(msg).await.is_err() {
                            break;
                        }
                    }
                    // NetworkManager appeared: register, or register the same agent again.
                    None => {
                        let res = match &agent {
                            Some((handle, _)) => handle.reregister().await,
                            None => SecretAgent::builder()
                                .with_identifier("dev.nirikara.Shell")
                                .register()
                                .await
                                .map(|(h, r)| agent = Some((h, r.boxed()))),
                        };
                        if let Err(e) = res {
                            eprintln!("network: cannot register the secret agent: {e}");
                        }
                    }
                }
            }
            if let Some((handle, _)) = agent {
                let _ = handle.unregister().await;
            }
        });
    });
    let weak = Rc::downgrade(agent);
    nirikara_core::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            let Some(agent) = weak.upgrade() else { break };
            match msg {
                Incoming::Ask(r) => agent.ask(*r),
                Incoming::Withdraw(path) => agent.withdraw(&path),
            }
        }
    });
}

//! NetworkManager secret agent: NetworkManager asks it for a Wi-Fi password when
//! a connection has none, or the saved one was refused. The agent asks the user
//! in the island, one request at a time. nmrs serves the D-Bus side.
//!
//! Only root may call an agent (NetworkManager's bus policy), so another app
//! cannot fake a prompt to phish a password.

use futures_lite::StreamExt;
use futures_lite::stream::Boxed;
use gtk::gio;
use nirikara_core::{Observable, Shell};
use nmrs::agent::{SecretAgent, SecretAgentFlags, SecretAgentHandle, SecretRequest, SecretResponder, SecretSetting};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::{Rc, Weak};

pub const PAGE: &str = "network-secrets";

/// What the prompt shows.
#[derive(Clone, Default, PartialEq)]
pub struct View {
    /// The network's name.
    pub name: String,
    /// 802.1X (enterprise) asks for a user name when the connection has none.
    pub ask_identity: bool,
    /// WPA personal: a passphrase is 8 to 63 characters.
    pub min_len: usize,
}

struct Request {
    path: String,
    view: View,
    eap: bool,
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
}

impl Agent {
    pub fn new(shell: &Rc<Shell>) -> Rc<Self> {
        Rc::new(Agent { shell: Rc::downgrade(shell), view: Observable::new(None), queue: RefCell::default() })
    }

    /// Gallery: a sample request.
    pub fn fake_request(&self) {
        let view = View { name: "Café Wi-Fi".into(), ask_identity: false, min_len: 8 };
        self.begin(Request { path: "gallery".into(), view, eap: false, responder: None });
    }

    fn ask(&self, req: SecretRequest) {
        let interactive = req.flags.contains(SecretAgentFlags::ALLOW_INTERACTION);
        let (view, eap) = match &req.setting {
            SecretSetting::WifiPsk { ssid } if interactive => {
                (View { name: ssid.clone(), ask_identity: false, min_len: 8 }, false)
            }
            SecretSetting::WifiEap { identity, .. } if interactive => {
                (View { name: req.connection_id.clone(), ask_identity: identity.is_none(), min_len: 1 }, true)
            }
            // shortcut: VPN secrets need each plugin's auth dialog; add them when a VPN needs it.
            // NoSecrets (not UserCanceled) lets NetworkManager ask the next agent.
            _ => return reply(Some(req.responder), |r| r.no_secrets()),
        };
        self.begin(Request { path: req.connection_path.to_string(), view, eap, responder: Some(req.responder) });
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

    /// The user's answer. `identity` is used only when the prompt asked for it.
    pub fn answer(&self, identity: &str, password: &str) {
        let Some(req) = self.queue.borrow_mut().pop_front() else { return };
        let (identity, password) = (identity.to_string(), password.to_string());
        if req.eap {
            let identity = req.view.ask_identity.then_some(identity);
            reply(req.responder, move |r| r.wifi_eap(identity, password));
        } else {
            reply(req.responder, move |r| r.wifi_psk(password));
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
        let had = !self.queue.borrow().is_empty();
        self.queue.borrow_mut().clear();
        if had {
            self.show_front();
        }
    }

    /// NetworkManager withdrew a request. nmrs already answered it.
    fn withdraw(&self, path: &str) {
        let front = self.queue.borrow().front().is_some_and(|r| r.path == path);
        self.queue.borrow_mut().retain(|r| r.path != path);
        if front {
            self.show_front();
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
    let weak = Rc::downgrade(agent);
    let watch = gio::bus_watch_name(
        gio::BusType::System,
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

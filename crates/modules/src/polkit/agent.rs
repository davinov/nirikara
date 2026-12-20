//! The session's polkit agent. polkitd calls BeginAuthentication when an app asks
//! for admin rights; the agent asks the user in the island, one request at a time.

use super::session::{Event, Session};
use gtk::gio;
use gtk::glib::{self, Variant, VariantDict};
use gtk::prelude::*;
use nirikara_core::auth::{self, Conversation};
use nirikara_core::{Observable, Shell};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::{Rc, Weak};

pub const PAGE: &str = "polkit";
const PATH: &str = "/dev/nirikara/Shell/PolkitAgent";
const POLKIT: &str = "org.freedesktop.PolicyKit1";
const CANCELLED: &str = "org.freedesktop.PolicyKit1.Error.Cancelled";
const FAILED: &str = "org.freedesktop.PolicyKit1.Error.Failed";

const XML: &str = r#"<node><interface name="org.freedesktop.PolicyKit1.AuthenticationAgent">
  <method name="BeginAuthentication">
    <arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/>
    <arg type="a{ss}" direction="in"/><arg type="s" direction="in"/><arg type="a(sa{sv})" direction="in"/>
  </method>
  <method name="CancelAuthentication"><arg type="s" direction="in"/></method>
</interface></node>"#;

/// What the prompt shows.
#[derive(Clone, Default, PartialEq)]
pub struct View {
    pub message: String,
    pub icon: String,
    /// Who authenticates, as shown ("David Nowinsky").
    pub user: String,
    pub conv: Conversation,
}

struct Request {
    cookie: String,
    message: String,
    icon: String,
    uid: u32,
    /// polkitd's call, answered when the request ends. `None` in the gallery.
    call: Option<gio::DBusMethodInvocation>,
}

struct Active {
    req: Request,
    session: Option<Session>,
    /// Gallery: the fake PAM run.
    fake: Option<auth::FakeTry>,
    /// Bumped on each try, so a late event from an old try does nothing.
    try_id: u64,
}

pub struct Agent {
    shell: Weak<Shell>,
    pub view: Rc<Observable<Option<View>>>,
    queue: RefCell<VecDeque<Request>>,
    active: RefCell<Option<Active>>,
    tries: Cell<u64>,
    me: Weak<Agent>,
}

impl Agent {
    pub fn new(shell: &Rc<Shell>) -> Rc<Self> {
        Rc::new_cyclic(|me| Agent {
            shell: Rc::downgrade(shell),
            view: Observable::new(None),
            queue: RefCell::default(),
            active: RefCell::default(),
            tries: Cell::new(0),
            me: me.clone(),
        })
    }

    /// Gallery: a sample request. "wrong" is a wrong password.
    pub fn fake_request(&self) {
        self.begin(Request {
            cookie: "gallery".into(),
            message: "Authentication is needed to run “GParted” as the super user.".into(),
            icon: "drive-harddisk".into(),
            uid: current_uid(),
            call: None,
        });
    }

    fn begin(&self, req: Request) {
        self.queue.borrow_mut().push_back(req);
        if self.active.borrow().is_none() {
            self.next();
        }
    }

    /// Starts the next request, or closes the prompt.
    fn next(&self) {
        let req = self.queue.borrow_mut().pop_front();
        let Some(req) = req else {
            self.view.set(None);
            if let Some(shell) = self.shell.upgrade() {
                shell.islands().iter().for_each(|i| i.close(PAGE));
            }
            return;
        };
        let view = View {
            message: req.message.clone(),
            icon: req.icon.clone(),
            user: display_name(req.uid),
            ..View::default()
        };
        self.active.replace(Some(Active { req, session: None, fake: None, try_id: 0 }));
        self.view.set(Some(view));
        self.start_try();
        if let Some(island) = self.shell.upgrade().and_then(|s| s.focused_island()) {
            island.show(PAGE);
        }
    }

    /// A new try on the active request: PAM asks from the start.
    fn start_try(&self) {
        let id = self.tries.get() + 1;
        self.tries.set(id);
        let (uid, cookie, fake) = {
            let mut active = self.active.borrow_mut();
            let Some(a) = active.as_mut() else { return };
            a.try_id = id;
            a.session = None;
            a.fake = None;
            (a.req.uid, a.req.cookie.clone(), a.req.call.is_none())
        };
        if fake {
            let me = self.me.clone();
            let t = auth::fake_try(auth::Part::All, move |e| {
                if let Some(me) = me.upgrade() {
                    me.on_event(id, e);
                }
            });
            if let Some(a) = self.active.borrow_mut().as_mut() {
                a.fake = Some(t);
            }
            return;
        }
        // Not borrowed here: the session may report an event at once.
        let me = self.me.clone();
        let session = Session::start(uid, &cookie, move |e| {
            if let Some(me) = me.upgrade() {
                me.on_event(id, e);
            }
        });
        match session {
            Some(s) => {
                if let Some(a) = self.active.borrow_mut().as_mut().filter(|a| a.try_id == id) {
                    a.session = Some(s);
                }
            }
            None => self.finish(Err("cannot start polkit's helper")),
        }
    }

    fn on_event(&self, id: u64, event: Event) {
        if self.active.borrow().as_ref().is_none_or(|a| a.try_id != id) {
            return;
        }
        let Some(mut v) = self.view.get() else { return };
        let done = v.conv.apply(event);
        if done == Some(true) {
            return self.finish(Ok(()));
        }
        let checked = v.conv.checked;
        self.view.set(Some(v));
        match done {
            // Wrong password: ask again.
            Some(false) if checked => self.start_try(),
            // PAM gave up before asking (no helper, account locked): asking again would loop.
            Some(false) => self.finish(Err("authentication failed")),
            _ => {}
        }
    }

    /// The user's answer to the prompt.
    pub fn answer(&self, text: &str) {
        let Some(mut v) = self.view.get().filter(|v| v.conv.prompt.is_some()) else { return };
        v.conv.answered();
        self.view.set(Some(v));
        let active = self.active.borrow();
        let Some(a) = active.as_ref() else { return };
        if let Some(s) = &a.session {
            s.respond(text);
        } else if let Some(f) = &a.fake {
            f.answer(text);
        }
    }

    /// The user closed the prompt (Cancel, Escape).
    pub fn cancel(&self) {
        if self.active.borrow().is_some() {
            self.finish(Err("cancelled"));
        }
    }

    /// polkitd stopped: drops every request and closes the prompt.
    fn withdraw_all(&self) {
        self.queue.borrow_mut().clear();
        self.cancel();
    }

    /// polkitd withdrew a request (the app quit, or it timed out).
    fn withdraw(&self, cookie: &str) {
        if self.active.borrow().as_ref().is_some_and(|a| a.req.cookie == cookie) {
            return self.finish(Err("cancelled"));
        }
        let mut queue = self.queue.borrow_mut();
        if let Some(i) = queue.iter().position(|r| r.cookie == cookie) {
            let req = queue.remove(i).expect("found");
            req.call.into_iter().for_each(|c| c.return_dbus_error(CANCELLED, "cancelled"));
        }
    }

    fn finish(&self, result: Result<(), &str>) {
        let Some(a) = self.active.take() else { return };
        if result.is_err() {
            a.session.iter().for_each(Session::cancel);
        }
        if let Some(call) = a.req.call {
            match result {
                Ok(()) => call.return_value(None),
                Err("cancelled") => call.return_dbus_error(CANCELLED, "cancelled by the user"),
                Err(e) => call.return_dbus_error(FAILED, e),
            }
        }
        self.next();
    }
}

/// Exports the agent on the system bus, and registers it each time polkitd's
/// name appears: at start (it is started on demand), and again after it
/// restarts, since it then forgets every agent.
pub async fn register(agent: Weak<Agent>) -> Result<(), glib::Error> {
    let conn = gio::bus_get_future(gio::BusType::System).await?;
    let subject = subject(&conn).await?;
    // Only polkitd may start a request: anyone else could fake a prompt to phish a password.
    let owner: Rc<RefCell<Option<String>>> = Rc::default();
    let info = gio::DBusNodeInfo::for_xml(XML)?
        .lookup_interface("org.freedesktop.PolicyKit1.AuthenticationAgent")
        .expect("in the XML");
    let (a, o) = (agent.clone(), owner.clone());
    let id = conn
        .register_object(PATH, &info)
        .method_call(move |_, sender, _, _, method, args, call| {
            let Some(agent) = a.upgrade().filter(|_| sender.is_some() && sender == o.borrow().as_deref()) else {
                return call.return_dbus_error(FAILED, "not allowed");
            };
            match method {
                "BeginAuthentication" => begin(&agent, &args, call),
                "CancelAuthentication" => {
                    agent.withdraw(&args.child_get::<String>(0));
                    call.return_value(None);
                }
                _ => call.return_dbus_error(FAILED, "unknown method"),
            }
        })
        .build()?;
    let locale = std::env::var("LANG").unwrap_or_else(|_| "C".into());
    let (o, s) = (owner.clone(), subject.clone());
    let watch = gio::bus_watch_name_on_connection(
        &conn,
        POLKIT,
        gio::BusNameWatcherFlags::AUTO_START,
        move |conn, _, name_owner| {
            *o.borrow_mut() = Some(name_owner.to_string());
            let args = Variant::tuple_from_iter([s.clone(), locale.to_variant(), PATH.to_variant()]);
            authority(&conn, "RegisterAuthenticationAgent", args, |r| {
                if let Err(e) = r {
                    // Most often another agent already runs in this session.
                    eprintln!("polkit: cannot register the agent: {e}");
                }
            });
        },
        // Requests from the old polkitd can no longer be answered.
        move |_, _| {
            owner.take();
            agent.upgrade().into_iter().for_each(|a| a.withdraw_all());
        },
    );
    // When the module stops: polkit forgets the agent, so another one can take over.
    nirikara_core::on_drop(move || {
        gio::bus_unwatch_name(watch);
        authority(&conn, "UnregisterAuthenticationAgent", Variant::tuple_from_iter([subject, PATH.to_variant()]), |_| {});
        let _ = conn.unregister_object(id);
    });
    Ok(())
}

fn authority(conn: &gio::DBusConnection, method: &str, args: Variant, done: impl FnOnce(Result<Variant, glib::Error>) + 'static) {
    conn.call(
        Some(POLKIT),
        "/org/freedesktop/PolicyKit1/Authority",
        "org.freedesktop.PolicyKit1.Authority",
        method,
        Some(&args),
        None,
        gio::DBusCallFlags::NONE,
        -1,
        gio::Cancellable::NONE,
        done,
    );
}

fn begin(agent: &Agent, args: &Variant, call: gio::DBusMethodInvocation) {
    let message: String = args.child_get(1);
    let icon: String = args.child_get(2);
    let cookie: String = args.child_get(4);
    let identities = args.child_value(5);
    match pick_uid(&identities) {
        Some(uid) => agent.begin(Request { cookie, message, icon, uid, call: Some(call) }),
        None => call.return_dbus_error(FAILED, "no user to authenticate as"),
    }
}

/// The user to authenticate as: this user if polkit accepts them (directly or
/// through a group, like wheel), else the first user it lists (often root).
fn pick_uid(identities: &Variant) -> Option<u32> {
    let me = current_uid();
    let groups = current_groups();
    let mut first = None;
    for id in identities.iter() {
        let kind: String = id.child_get(0);
        let details = VariantDict::new(Some(&id.child_value(1)));
        match kind.as_str() {
            "unix-user" => {
                let Some(uid) = details.lookup::<u32>("uid").ok().flatten() else { continue };
                if uid == me {
                    return Some(me);
                }
                first.get_or_insert(uid);
            }
            "unix-group" if details.lookup::<u32>("gid").ok().flatten().is_some_and(|g| groups.contains(&g)) => {
                return Some(me);
            }
            _ => {}
        }
    }
    first
}

/// polkit's subject for this login session.
async fn subject(conn: &gio::DBusConnection) -> Result<Variant, glib::Error> {
    let id = match std::env::var("XDG_SESSION_ID") {
        Ok(id) => id,
        // A systemd user service is outside the session: use the user's graphical session.
        Err(_) => conn
            .call_future(
                Some("org.freedesktop.login1"),
                "/org/freedesktop/login1/user/self",
                "org.freedesktop.DBus.Properties",
                "Get",
                Some(&("org.freedesktop.login1.User", "Display").to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                -1,
            )
            .await?
            .child_value(0)
            .as_variant()
            .map(|v| v.child_get::<String>(0))
            .unwrap_or_default(),
    };
    let details = HashMap::from([("session-id".to_string(), id.to_variant())]);
    Ok(("unix-session", details).to_variant())
}

fn current_uid() -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(u32::MAX)
}

fn current_groups() -> Vec<u32> {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status
        .lines()
        .find_map(|l| l.strip_prefix("Groups:"))
        .map(|g| g.split_whitespace().filter_map(|n| n.parse().ok()).collect())
        .unwrap_or_default()
}

/// "Real Name" for this user, else the login name from /etc/passwd.
fn display_name(uid: u32) -> String {
    if uid == current_uid() {
        let real = glib::real_name().to_string_lossy().into_owned();
        return if real.is_empty() || real == "Unknown" {
            glib::user_name().to_string_lossy().into_owned()
        } else {
            real
        };
    }
    // shortcut: users only in LDAP or other NSS sources show as their uid; use getpwuid if that matters.
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    passwd
        .lines()
        .map(|l| l.split(':').collect::<Vec<_>>())
        .find(|f| f.get(2).and_then(|u| u.parse().ok()) == Some(uid))
        .map(|f| f[0].to_string())
        .unwrap_or_else(|| format!("user {uid}"))
}

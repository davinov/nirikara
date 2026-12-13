//! One authentication try, through polkit's own agent library. It starts polkit's
//! helper (socket-activated, or setuid on older polkit), which runs PAM and tells
//! polkit the result. We only show PAM's messages and pass the answers along.

use gtk::glib::{self, prelude::*, translate::FromGlibPtrFull};
use std::ffi::{CString, c_char, c_int, c_void};
use std::rc::Rc;

#[link(name = "polkit-gobject-1")]
unsafe extern "C" {
    fn polkit_unix_user_new(uid: c_int) -> *mut c_void;
}

#[link(name = "polkit-agent-1")]
unsafe extern "C" {
    fn polkit_agent_session_new(identity: *mut c_void, cookie: *const c_char) -> *mut c_void;
    fn polkit_agent_session_initiate(session: *mut c_void);
    fn polkit_agent_session_response(session: *mut c_void, response: *const c_char);
    fn polkit_agent_session_cancel(session: *mut c_void);
}

/// What PAM says during a try.
pub enum Event {
    /// A question: its label, and whether the answer may show (a user name) or not (a password).
    Prompt(String, bool),
    /// "Place your finger on the reader", "Touch your security key"…
    Info(String),
    Error(String),
    /// The try ended: the user is authorized, or not.
    Done(bool),
}

pub struct Session {
    obj: glib::Object,
    _identity: glib::Object,
}

impl Session {
    /// Starts a try for `uid` on the request `cookie`.
    pub fn start(uid: u32, cookie: &str, on: impl Fn(Event) + 'static) -> Option<Self> {
        let cookie = CString::new(cookie).ok()?;
        let uid = c_int::try_from(uid).ok()?;
        // SAFETY: both functions return a new GObject reference (or NULL), which
        // from_glib_full takes over. The session keeps its own ref on the identity.
        let (identity, obj) = unsafe {
            let id = polkit_unix_user_new(uid);
            if id.is_null() {
                return None;
            }
            let identity = glib::Object::from_glib_full(id.cast::<glib::gobject_ffi::GObject>());
            let s = polkit_agent_session_new(identity.as_ptr().cast(), cookie.as_ptr());
            if s.is_null() {
                return None;
            }
            (identity, glib::Object::from_glib_full(s.cast::<glib::gobject_ffi::GObject>()))
        };
        let on = Rc::new(on);
        let text = |v: &glib::Value| v.get::<String>().unwrap_or_default();
        let o = on.clone();
        obj.connect_local("request", false, move |v| {
            o(Event::Prompt(text(&v[1]), v[2].get().unwrap_or(false)));
            None
        });
        let o = on.clone();
        obj.connect_local("show-info", false, move |v| {
            o(Event::Info(text(&v[1])));
            None
        });
        let o = on.clone();
        obj.connect_local("show-error", false, move |v| {
            o(Event::Error(text(&v[1])));
            None
        });
        obj.connect_local("completed", false, move |v| {
            on(Event::Done(v[1].get().unwrap_or(false)));
            None
        });
        // SAFETY: obj is a live PolkitAgentSession.
        unsafe { polkit_agent_session_initiate(obj.as_ptr().cast()) };
        Some(Self { obj, _identity: identity })
    }

    /// Answers the last prompt.
    pub fn respond(&self, answer: &str) {
        let Ok(answer) = CString::new(answer) else { return };
        // SAFETY: obj is a live PolkitAgentSession; the string outlives the call.
        unsafe { polkit_agent_session_response(self.obj.as_ptr().cast(), answer.as_ptr()) };
    }

    pub fn cancel(&self) {
        // SAFETY: obj is a live PolkitAgentSession.
        unsafe { polkit_agent_session_cancel(self.obj.as_ptr().cast()) };
    }
}

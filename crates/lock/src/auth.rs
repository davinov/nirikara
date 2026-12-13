//! The unlock check, through PAM. PAM runs in a thread: it blocks, and waits on
//! purpose after a failure. It talks to the screen through the shared
//! conversation events, so fingerprint or a security key work when PAM has them.

use gtk::glib;
use niri_shell_core::auth::Event;
use pam_client::{Context, ConversationHandler, ErrorCode, Flag};
use std::ffi::{CStr, CString};
use std::sync::mpsc;

/// Our PAM service for the password (see contrib/pam.d). Without it, the check
/// uses `login`, like swaylock's own file does.
pub const PASSWORD: &str = "niri-gtk-shell-lock";
/// An optional second service, run side by side with the password one, so a
/// finger works while the field is there. Used only when its file exists.
pub const FINGERPRINT: &str = "niri-gtk-shell-lock-fingerprint";

pub fn has_service(name: &str) -> bool {
    std::path::Path::new("/etc/pam.d").join(name).exists()
}

/// One try: PAM's events, and the user's answers.
pub struct Try {
    pub events: async_channel::Receiver<Event>,
    answers: mpsc::Sender<String>,
}

impl Try {
    pub fn answer(&self, text: String) {
        let _ = self.answers.send(text);
    }
}

/// Starts a try on `service`. In demo mode, PAM is skipped: the password is
/// "demo", and the fingerprint side only shows its message, then times out.
pub fn start(service: &'static str, demo: bool) -> Try {
    let (events, rx) = async_channel::unbounded();
    let (answers, answer_rx) = mpsc::channel();
    let handler = Handler { events: events.clone(), answers: answer_rx };
    std::thread::spawn(move || {
        let ok = match (demo, service) {
            (true, FINGERPRINT) => demo_finger(handler),
            (true, _) => demo_try(handler),
            (false, _) => pam(service, handler),
        };
        let _ = events.send_blocking(Event::Done(ok));
    });
    Try { events: rx, answers }
}

fn pam(service: &str, handler: Handler) -> bool {
    let Ok(user) = glib::user_name().into_string() else { return false };
    let service = if service == PASSWORD && !has_service(PASSWORD) { "login" } else { service };
    // Only authenticate, like swaylock: an account check could keep a valid user locked out.
    let result = Context::new(service, Some(&user), handler).and_then(|mut ctx| ctx.authenticate(Flag::NONE));
    if let Err(e) = &result {
        eprintln!("lock: {e}");
    }
    result.is_ok()
}

fn demo_finger(mut handler: Handler) -> bool {
    handler.text_info(c"Place your finger on the fingerprint reader");
    std::thread::sleep(std::time::Duration::from_secs(4));
    false
}

fn demo_try(mut handler: Handler) -> bool {
    handler.text_info(c"Demo mode: the password is \"demo\"");
    handler.prompt_echo_off(c"Password:").is_ok_and(|p| p.as_bytes() == b"demo")
}

struct Handler {
    events: async_channel::Sender<Event>,
    answers: mpsc::Receiver<String>,
}

impl Handler {
    fn ask(&mut self, prompt: &CStr, echo: bool) -> Result<CString, ErrorCode> {
        let label = prompt.to_string_lossy().into_owned();
        self.events.send_blocking(Event::Prompt(label, echo)).map_err(|_| ErrorCode::CONV_ERR)?;
        // Ends the conversation if the screen went away.
        let answer = self.answers.recv().map_err(|_| ErrorCode::CONV_ERR)?;
        CString::new(answer).map_err(|_| ErrorCode::CONV_ERR)
    }
}

impl ConversationHandler for Handler {
    fn prompt_echo_on(&mut self, prompt: &CStr) -> Result<CString, ErrorCode> {
        self.ask(prompt, true)
    }

    fn prompt_echo_off(&mut self, prompt: &CStr) -> Result<CString, ErrorCode> {
        self.ask(prompt, false)
    }

    fn text_info(&mut self, msg: &CStr) {
        let _ = self.events.send_blocking(Event::Info(msg.to_string_lossy().into_owned()));
    }

    fn error_msg(&mut self, msg: &CStr) {
        let _ = self.events.send_blocking(Event::Error(msg.to_string_lossy().into_owned()));
    }
}

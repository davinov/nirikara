//! The unlock check, through PAM. PAM runs in a thread: it blocks, and waits on
//! purpose after a failure. It talks to the screen through the shared
//! conversation events, so fingerprint or a security key work when PAM has them.

use gtk::glib;
use niri_shell_core::auth::Event;
use pam_client::{Context, ConversationHandler, ErrorCode, Flag};
use std::ffi::{CStr, CString};
use std::sync::mpsc;

/// Our PAM service (see contrib/pam.d). Without it, the check uses `login`,
/// like swaylock's own file does.
const SERVICE: &str = "niri-gtk-shell-lock";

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

/// Starts a try. In demo mode, PAM is skipped and the password is "demo".
pub fn start(demo: bool) -> Try {
    let (events, rx) = async_channel::unbounded();
    let (answers, answer_rx) = mpsc::channel();
    let handler = Handler { events: events.clone(), answers: answer_rx };
    std::thread::spawn(move || {
        let ok = if demo { demo_try(handler) } else { pam(handler) };
        let _ = events.send_blocking(Event::Done(ok));
    });
    Try { events: rx, answers }
}

fn pam(handler: Handler) -> bool {
    let Ok(user) = glib::user_name().into_string() else { return false };
    let service = if std::path::Path::new("/etc/pam.d").join(SERVICE).exists() { SERVICE } else { "login" };
    // Only authenticate, like swaylock: an account check could keep a valid user locked out.
    let result = Context::new(service, Some(&user), handler).and_then(|mut ctx| ctx.authenticate(Flag::NONE));
    if let Err(e) = &result {
        eprintln!("lock: {e}");
    }
    result.is_ok()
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

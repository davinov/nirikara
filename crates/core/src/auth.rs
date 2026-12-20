//! A PAM conversation, as the lock screen and the polkit agent show it. PAM asks
//! questions (a password, a PIN), and says things ("Place your finger on the
//! reader"); the user answers. Fingerprint or security keys need no extra code:
//! they are only messages and questions.

/// What PAM says during one try.
pub enum Event {
    /// A question: its label, and whether the answer may show (a user name) or not (a password).
    Prompt(String, bool),
    /// "Place your finger on the reader", "Touch your security key"…
    Info(String),
    Error(String),
    /// The try ended: authenticated, or not.
    Done(bool),
}

/// What a prompt shows of the conversation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conversation {
    /// PAM's question, and whether the answer may show.
    pub prompt: Option<(String, bool)>,
    pub info: String,
    pub error: String,
    /// An answer is being checked.
    pub busy: bool,
    /// The try that just ended checked an answer. False when PAM gave up
    /// before asking (no helper, account locked): trying again at once would loop.
    pub checked: bool,
}

impl Conversation {
    /// Applies PAM's message. Returns the result when the try ended.
    pub fn apply(&mut self, event: Event) -> Option<bool> {
        match event {
            Event::Prompt(label, echo) => {
                self.prompt = Some((label, echo));
                self.busy = false;
                // An earlier step's message ("Place your finger…") is over.
                self.info.clear();
            }
            Event::Info(text) => self.info = text,
            Event::Error(text) => self.error = text,
            Event::Done(ok) => {
                self.checked = self.busy;
                self.prompt = None;
                self.busy = false;
                self.info.clear();
                if !ok && self.error.is_empty() {
                    self.error = "Sorry, that did not work. Please try again.".into();
                }
                return Some(ok);
            }
        }
        None
    }

    /// The user answered the question: PAM checks it.
    pub fn answered(&mut self) {
        self.prompt = None;
        self.busy = true;
        self.error.clear();
    }

    /// The question, for a placeholder ("Password:" → "Password").
    pub fn label(&self) -> Option<&str> {
        self.prompt.as_ref().map(|(l, _)| l.trim().trim_end_matches(':').trim())
    }
}

/// Gallery: what the fake machine can log in with (the Hardware tab's Login section).
#[derive(Clone, Copy, Default)]
struct FakeLogin {
    fingerprint: bool,
    key: bool,
    card: bool,
}

thread_local! {
    static FAKE: std::cell::Cell<FakeLogin> = std::cell::Cell::default();
}

/// Gallery: the Login section, in the Hardware tab.
pub(crate) fn gallery(reg: &mut crate::Registry) {
    use crate::knobs::switch;
    use adw::prelude::*;
    let row = adw::ExpanderRow::builder().title("Login").subtitle("Steps PAM goes through").build();
    let set = |f: fn(&mut FakeLogin, bool)| {
        move |on| {
            let mut l = FAKE.get();
            f(&mut l, on);
            FAKE.set(l);
        }
    };
    row.add_row(&switch("Fingerprint Reader", false, set(|l, on| l.fingerprint = on)));
    row.add_row(&switch("Security Key", false, set(|l, on| l.key = on)));
    row.add_row(&switch("Smart Card (PIN)", false, set(|l, on| l.card = on)));
    reg.gallery_row("hardware", "", &row);
}

/// A fake try, as PAM would run it on the gallery's machine: the fingerprint and
/// key steps time out, then it asks a password (or a PIN). "wrong" fails.
pub struct FakeTry(async_channel::Sender<String>);

impl FakeTry {
    pub fn answer(&self, text: &str) {
        let _ = self.0.try_send(text.to_string());
    }
}

/// Which steps a fake try runs.
#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    /// The devices, then the question: one PAM service, like polkit's.
    All,
    /// Only the question: the lock's password side.
    Question,
    /// Only the devices, then a timeout: the lock's fingerprint side.
    /// Nothing at all when the fake machine has no device.
    Devices,
}

/// Starts a fake try. It stops once the [`FakeTry`] is dropped.
pub fn fake_try(part: Part, on: impl Fn(Event) + 'static) -> FakeTry {
    use gtk::glib;
    use std::time::Duration;
    let (tx, rx) = async_channel::bounded::<String>(1);
    let login = FAKE.get();
    glib::spawn_future_local(async move {
        let wait = |ms| glib::timeout_future(Duration::from_millis(ms));
        let steps = [
            (login.fingerprint, "Place your finger on the fingerprint reader"),
            (login.key, "Please touch the device."),
        ];
        let devices = steps.iter().filter(|(on, _)| *on && part != Part::Question);
        let mut any = false;
        for (_, text) in devices {
            any = true;
            on(Event::Info(text.to_string()));
            wait(4000).await;
            if rx.is_closed() {
                return;
            }
        }
        if part == Part::Devices {
            if any {
                on(Event::Done(false));
            }
            return;
        }
        on(Event::Prompt(if login.card { "PIN:" } else { "Password:" }.into(), false));
        let Ok(answer) = rx.recv().await else { return };
        let ok = answer != "wrong";
        // PAM waits on purpose after a failure.
        wait(if ok { 600 } else { 1500 }).await;
        if !rx.is_closed() {
            on(Event::Done(ok));
        }
    });
    FakeTry(tx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_try_keeps_pam_error_or_says_one() {
        let mut c = Conversation::default();
        c.apply(Event::Info("Place your finger on the reader".into()));
        c.apply(Event::Prompt("Password: ".into(), false));
        assert_eq!(c.label(), Some("Password"));
        assert!(c.info.is_empty(), "a question ends the earlier step's message");
        c.answered();
        assert!(c.busy && c.prompt.is_none());
        assert_eq!(c.apply(Event::Done(false)), Some(false));
        assert!(!c.error.is_empty() && c.info.is_empty() && !c.busy);
        assert!(c.checked, "the user's answer was wrong");
        c.apply(Event::Error("Account locked".into()));
        assert_eq!(c.apply(Event::Done(false)), Some(false));
        assert_eq!(c.error, "Account locked");
        assert!(!c.checked, "PAM gave up before asking");
    }
}

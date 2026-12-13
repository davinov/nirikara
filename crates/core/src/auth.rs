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
}

impl Conversation {
    /// Applies PAM's message. Returns the result when the try ended.
    pub fn apply(&mut self, event: Event) -> Option<bool> {
        match event {
            Event::Prompt(label, echo) => {
                self.prompt = Some((label, echo));
                self.busy = false;
            }
            Event::Info(text) => self.info = text,
            Event::Error(text) => self.error = text,
            Event::Done(ok) => {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_try_keeps_pam_error_or_says_one() {
        let mut c = Conversation::default();
        c.apply(Event::Info("Place your finger on the reader".into()));
        c.apply(Event::Prompt("Password: ".into(), false));
        assert_eq!(c.label(), Some("Password"));
        c.answered();
        assert!(c.busy && c.prompt.is_none());
        assert_eq!(c.apply(Event::Done(false)), Some(false));
        assert!(!c.error.is_empty() && c.info.is_empty() && !c.busy);
        c.apply(Event::Error("Account locked".into()));
        assert_eq!(c.apply(Event::Done(false)), Some(false));
        assert_eq!(c.error, "Account locked");
    }
}

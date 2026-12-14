//! The lock screen's view on the stage, with fake PAM runs that follow the
//! Hardware tab's Login section: the password side and the device side, at the
//! same time, like the real lock. "wrong" fails; anything else unlocks.

use crate::stage::Stage;
use gtk::prelude::*;
use nirikara_lock::View;
use nirikara_core::auth::{self, Conversation, Event, FakeTry, Part};
use nirikara_modules::background::Background;
use std::cell::{OnceCell, RefCell};
use std::rc::{Rc, Weak};

thread_local! {
    static BACKGROUND: OnceCell<Rc<Background>> = const { OnceCell::new() };
}

struct Story {
    view: Rc<View>,
    conv: RefCell<Conversation>,
    current: RefCell<Option<FakeTry>>,
    side: RefCell<String>,
    side_try: RefCell<Option<FakeTry>>,
}

pub fn open(stage: &Stage) {
    let background = BACKGROUND
        .with(|b| b.get_or_init(|| Background::new(&stage.shell.config, &stage.shell.appearance.dark)).clone());
    let view = View::new(&background, None);
    view.show();
    let story = Rc::new(Story {
        view: view.clone(),
        conv: RefCell::default(),
        current: RefCell::default(),
        side: RefCell::default(),
        side_try: RefCell::default(),
    });
    next_try(&story);
    next_side_try(&story);
    // The view's field owns the story: it ends with the view.
    let s = story.clone();
    view.connect_submit(move |answer| {
        if s.conv.borrow().prompt.is_none() {
            return;
        }
        s.conv.borrow_mut().answered();
        s.show();
        if let Some(t) = s.current.borrow().as_ref() {
            t.answer(&answer);
        }
    });
    stage.show_cover(&view.root);
    view.entry.grab_focus();
}

impl Story {
    fn show(&self) {
        self.view.set(&self.conv.borrow(), &self.side.borrow());
    }

    /// Unlocked: play the unlock, then lock again for the next look.
    fn unlocked(self: &Rc<Self>) {
        let s = self.clone();
        self.view.hide(move || {
            s.view.show();
            s.side.take();
            next_try(&s);
            next_side_try(&s);
        });
    }
}

fn next_try(story: &Rc<Story>) {
    let weak: Weak<Story> = Rc::downgrade(story);
    let t = auth::fake_try(Part::Question, move |e| {
        let Some(s) = weak.upgrade() else { return };
        let done = s.conv.borrow_mut().apply(e);
        s.show();
        match done {
            Some(true) => s.unlocked(),
            Some(false) => next_try(&s),
            None => {}
        }
    });
    story.current.replace(Some(t));
}

fn next_side_try(story: &Rc<Story>) {
    let weak: Weak<Story> = Rc::downgrade(story);
    let t = auth::fake_try(Part::Devices, move |e| {
        let Some(s) = weak.upgrade() else { return };
        match e {
            Event::Info(text) | Event::Error(text) => {
                s.side.replace(text);
                s.show();
            }
            // Timed out: ask the devices again, like the real lock.
            Event::Done(false) => next_side_try(&s),
            _ => {}
        }
    });
    story.side_try.replace(Some(t));
}

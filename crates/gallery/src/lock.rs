//! The lock screen's view on the stage. Nothing is checked: any password is wrong.

use crate::stage::Stage;
use gtk::prelude::*;
use niri_gtk_shell_lock::View;
use niri_shell_core::auth::{Conversation, Event};
use niri_shell_modules::background::Background;
use std::cell::OnceCell;
use std::rc::Rc;

thread_local! {
    static BACKGROUND: OnceCell<Rc<Background>> = const { OnceCell::new() };
}

pub fn open(stage: &Stage) {
    let background = BACKGROUND.with(|b| b.get_or_init(|| Background::new(&stage.shell.config)).clone());
    let view = View::new(&background, None);
    view.show();
    let mut conv = Conversation::default();
    conv.apply(Event::Info("Gallery: nothing is checked".into()));
    conv.apply(Event::Prompt("Password:".into(), false));
    view.set(&conv);
    let v = Rc::downgrade(&view);
    view.connect_submit(move |_| {
        if let Some(v) = v.upgrade() {
            let mut c = conv.clone();
            c.apply(Event::Done(false));
            c.apply(Event::Prompt("Password:".into(), false));
            v.set(&c);
        }
    });
    stage.show_cover(&view.root);
    view.entry.grab_focus();
}

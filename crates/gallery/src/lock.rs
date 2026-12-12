//! The lock screen's view on the stage. Nothing is checked: any password is wrong.

use crate::stage::Stage;
use gtk::prelude::*;
use niri_gtk_shell_lock::View;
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
    view.hint("Gallery: nothing is checked");
    let v = Rc::downgrade(&view);
    view.connect_submit(move |_| {
        if let Some(v) = v.upgrade() {
            v.done(Some("Wrong password"));
        }
    });
    stage.show_cover(&view.root);
    view.entry.grab_focus();
}

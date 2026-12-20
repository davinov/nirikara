//! Thunderbolt and USB4 (boltd): asks before a new device connects. The prompt
//! shows in the island, with the device name, to allow it once or always.

mod gallery;
mod page;
mod service;

pub use service::*;

use gtk::glib;
use gtk::prelude::*;
use nirikara_core::island::Island;
use nirikara_core::{Module, Observable, Registry, Shell, css};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

pub const PAGE: &str = "thunderbolt";

pub const MODULE: Module = Module {
    id: "thunderbolt",
    title: "Thunderbolt",
    icon: "thunderbolt-symbolic",
    description: "Asks before a new Thunderbolt or USB4 device, like a dock, connects.",
    start,
    prefs: |_| {},
};

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("thunderbolt/style.css"));
    let tb = Thunderbolt::new();
    if nirikara_core::is_fake() {
        gallery::add(&tb, reg);
    }

    // Opens the page for a new question, or for an error. Closes it when the question goes.
    let asker = Rc::new(Asker {
        shell: Rc::downgrade(shell),
        prompt: Rc::downgrade(&tb.prompt),
        shown: RefCell::default(),
        island: RefCell::default(),
        waiting: Cell::new(false),
    });
    // The screens changed: show the question if its screen is gone, or if no screen showed it yet.
    let weak = Rc::downgrade(&asker);
    gtk::gdk::Display::default().expect("a display").monitors().connect_items_changed(move |_, _, _, _| {
        // After the shell drops and builds its windows, in its own idle.
        let weak = weak.clone();
        glib::idle_add_local_once(move || {
            if let Some(this) = weak.upgrade() {
                Asker::retry_if_gone(&this);
            }
        });
    });
    tb.prompt.subscribe(move |p| {
        let Some(shell) = asker.shell.upgrade() else { return };
        match p {
            None => {
                asker.shown.replace(None);
                shell.islands().iter().for_each(|i| i.close(PAGE));
            }
            // A password prompt from polkit may hide it: show it again with the result.
            Some(p) if p.busy => {
                asker.shown.replace(None);
            }
            Some(_) => Asker::ask(&asker),
        }
    });
    reg.page(PAGE, true, move |_| page::build(&tb));
}

/// Shows the question in the island once per device and error.
struct Asker {
    shell: Weak<Shell>,
    prompt: Weak<Observable<Option<Prompt>>>,
    /// The device and error shown last.
    shown: RefCell<Option<(String, String)>>,
    /// The island that showed it.
    island: RefCell<Weak<Island>>,
    /// A timer tries again: a modal page (a password) blocked the question.
    waiting: Cell<bool>,
}

impl Asker {
    fn ask(this: &Rc<Self>) {
        if !this.try_show() || this.waiting.replace(true) {
            return;
        }
        let weak = Rc::downgrade(this);
        glib::timeout_add_seconds_local(1, move || {
            let Some(this) = weak.upgrade() else { return glib::ControlFlow::Break };
            match this.try_show() {
                true => glib::ControlFlow::Continue,
                false => {
                    this.waiting.set(false);
                    glib::ControlFlow::Break
                }
            }
        });
    }

    /// Shows the question if it is new. Returns true when a modal page blocks it.
    fn try_show(&self) -> bool {
        let (Some(shell), Some(p)) = (self.shell.upgrade(), self.prompt.upgrade().and_then(|p| p.get())) else {
            return false;
        };
        let key = Some((p.device.uid, p.error));
        if p.busy || *self.shown.borrow() == key {
            return false;
        }
        let Some(island) = shell.focused_island() else { return false };
        island.show(PAGE);
        if !island.is(PAGE) {
            return true;
        }
        self.shown.replace(key);
        self.island.replace(Rc::downgrade(&island));
        false
    }

    /// Asks again when the island that showed the question went with its screen,
    /// or when no screen could show it yet.
    fn retry_if_gone(this: &Rc<Self>) {
        let Some(shell) = this.shell.upgrade() else { return };
        // The weak keeps the address: no new island can take it.
        let island = this.island.borrow().as_ptr();
        if this.shown.borrow().is_some() && shell.islands().iter().any(|i| Rc::as_ptr(i) == island) {
            return;
        }
        this.shown.replace(None);
        Self::ask(this);
    }
}

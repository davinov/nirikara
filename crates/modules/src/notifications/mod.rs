//! Notifications: the freedesktop notification server, popups in the
//! island, a dot next to the clock, the calendar page with the list,
//! and Do Not Disturb.

mod calendar;
mod card;
mod gallery;
pub mod lock_screen;
mod service;

pub use calendar::{CALENDAR_ITEMS, CalendarItem, UNDER_CALENDAR, UnderCalendar};
pub use service::*;

use adw::prelude::*;
use nirikara_core::island::Island;
use nirikara_core::module::Page;
use nirikara_core::prefs::{spin_row, switch_row};
use nirikara_core::widgets::tile::Tile;
use nirikara_core::{Module, Registry, Shell, css};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

pub const MODULE: Module = Module { id: "notifications", title: "Notifications", icon: "preferences-system-notifications-symbolic", description: "Shows the apps' notifications in the island, and keeps them next to the calendar.", start, prefs };

thread_local! {
    static CURRENT: std::cell::RefCell<std::rc::Weak<Notifications>> = Default::default();
}

/// The running notification service, for the lock screen. `None` while the module is off.
pub fn current() -> Option<Rc<Notifications>> {
    CURRENT.with(|c| c.borrow().upgrade())
}

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    let svc = Notifications::new();
    CURRENT.with(|c| c.replace(Rc::downgrade(&svc)));
    reg.css(css!("notifications/style.css"));
    if nirikara_core::is_fake() {
        gallery::add(shell, &svc, reg);
    }
    route_popups(shell, &svc);

    let s = svc.clone();
    reg.clock_badge(move |_| {
        let dot = gtk::Box::builder().css_classes(["notif-dot"]).valign(gtk::Align::Center).build();
        let d = dot.clone();
        s.list.subscribe(move |list| d.set_visible(!list.is_empty()));
        dot.upcast()
    });

    // Shown while Do Not Disturb is on.
    let sh = shell.clone();
    reg.status_icon(move |_| {
        let img = gtk::Image::builder().icon_name("notifications-disabled-symbolic").tooltip_text("Do Not Disturb").build();
        nirikara_core::widgets::name(&img, "Do Not Disturb");
        let i = img.clone();
        sh.config.subscribe(move |c| i.set_visible(c.notifications.do_not_disturb));
        img.upcast()
    });

    let sh = shell.clone();
    reg.quick_tile(move |_| {
        let dnd = Tile::new("notifications-disabled-symbolic", "Do Not Disturb", false);
        let s = sh.clone();
        dnd.on_toggle(move |on| s.edit_config(|c| c.notifications.do_not_disturb = on));
        let d = dnd.clone();
        sh.config.subscribe(move |c| d.set(c.notifications.do_not_disturb, ""));
        dnd.root.upcast()
    });

    let sh = shell.clone();
    reg.page("calendar", true, move |_| Page { widget: calendar::build(&sh, &svc), on_show: None, on_hide: None });
}

/// A new notification shows on the focused island, unless Do Not Disturb is on.
fn route_popups(shell: &Rc<Shell>, svc: &Rc<Notifications>) {
    // The notification on screen. It may differ from `svc.popup`: a new one
    // does not cover a popup the user types a reply in. When its buttons
    // change, the island that shows it updates the card in place.
    let shown = Rc::new(Cell::new(None::<u32>));
    let shown_on = Rc::new(RefCell::new(Weak::<Island>::new()));
    let sh = shown.clone();
    let on = shown_on.clone();
    let s = svc.clone();
    svc.changed.subscribe(move |n| {
        if let Some(n) = n.as_ref().filter(|n| sh.get() == Some(n.id))
            && let Some(island) = on.borrow().upgrade()
        {
            island.update_popup(&card::card(n, &s));
        }
    });
    let weak = Rc::downgrade(shell);
    let sh = shown.clone();
    svc.closed.subscribe(move |id| {
        let Some(shell) = weak.upgrade() else { return };
        if sh.get() == Some(*id) {
            sh.set(None);
            shell.islands().iter().for_each(|i| i.hide_popup());
        }
    });
    let weak = Rc::downgrade(shell);
    let s = svc.clone();
    svc.popup.subscribe(move |n| {
        let Some(shell) = weak.upgrade() else { return };
        let cfg = shell.config.get().notifications;
        match n {
            Some(n) if n.critical || !cfg.do_not_disturb => {
                let timeout = match n.timeout {
                    _ if n.critical => 0,
                    Some(ms) => ms,
                    None => cfg.timeout_secs * 1000,
                };
                if let Some(i) = shell.focused_island()
                    && i.show_popup(&card::card(n, &s), timeout)
                {
                    shown.set(Some(n.id));
                    *shown_on.borrow_mut() = Rc::downgrade(&i);
                }
            }
            _ => {
                shown.set(None);
                shell.islands().iter().for_each(|i| i.hide_popup());
            }
        }
    });
}

fn prefs(p: &mut nirikara_core::prefs::Prefs) {
    let c = p.config.notifications.clone();
    let timeout = spin_row(
        "Popup Duration (seconds)",
        1.0,
        60.0,
        1.0,
        c.timeout_secs.into(),
        p.set(|c, v: f64| c.notifications.timeout_secs = v as u32),
    );
    let dnd = switch_row("Do Not Disturb", c.do_not_disturb, p.set(|c, on: bool| c.notifications.do_not_disturb = on));
    p.row("shell", "Popups", &timeout);
    p.row("shell", "Popups", &dnd);

    const LEVELS: [(&str, &str); 4] = [("off", "Hide"), ("count", "Count"), ("apps", "Apps Only"), ("full", "Full")];
    let lock = adw::ComboRow::builder()
        .title("On the Lock Screen")
        .subtitle("Count: how many. Apps Only: who sent them, without their text.")
        .model(&gtk::StringList::new(&LEVELS.map(|l| l.1)))
        .selected(LEVELS.iter().position(|l| l.0 == c.lock_screen).unwrap_or(1) as u32)
        .build();
    let set = p.set(|c, i: u32| c.notifications.lock_screen = LEVELS.get(i as usize).map_or("count", |l| l.0).into());
    lock.connect_selected_notify(move |r| set(r.selected()));
    p.row("shell", "Privacy", &lock);
}

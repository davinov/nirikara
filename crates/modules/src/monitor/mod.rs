//! System monitor: a Monitor page in the island, and alerts that speak only
//! when something matters (a runaway app, memory or disk almost full, a hot
//! CPU). Readings come from /proc and /sys, every 5 s, or every second while
//! the page shows.

mod alerts;
mod page;
mod sample;

use adw::prelude::*;
use alerts::{Alert, Watch};
use niri_shell_core::module::Page;
use niri_shell_core::prefs::{Prefs, spin_row};
use niri_shell_core::{Module, Observable, Registry, Shell, css};
use sample::{App, Reading, Sampler};
use std::cell::Cell;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

pub const MODULE: Module = Module { id: "monitor", title: "System Monitor", icon: "computer-symbolic", description: "A page with the system's load and busiest apps, and alerts when something goes wrong.", start, prefs };

const PAGE: &str = "monitor";

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("monitor/style.css"));
    let reading = Observable::new(Reading::default());
    let open = Rc::new(Cell::new(false));
    match niri_shell_core::is_fake() {
        true => reading.update(gallery_reading()),
        false => niri_shell_core::spawn(run(Rc::downgrade(shell), reading.clone(), open.clone())),
    }

    reg.quick_button(|ctx| {
        // GNOME System Monitor's icon when installed: Adwaita has no gauge icon.
        let theme = gtk::IconTheme::for_display(&gtk::gdk::Display::default().expect("a display"));
        let icon = ["org.gnome.SystemMonitor-symbolic", "computer-symbolic"].into_iter().find(|i| theme.has_icon(i)).unwrap_or("computer-symbolic");
        let ctx = ctx.clone();
        niri_shell_core::widgets::round_button(icon, "System Monitor", move || ctx.show(PAGE)).upcast()
    });
    let (r, sh) = (reading.clone(), Rc::downgrade(shell));
    reg.page(PAGE, true, move |ctx| {
        let root = page::build(&r, &sh, ctx);
        let (o1, o2) = (open.clone(), open.clone());
        Page { widget: root.upcast(), on_show: Some(Box::new(move || o1.set(true))), on_hide: Some(Box::new(move || o2.set(false))) }
    });
    reg.gallery_story("System monitor", |i| i.show(PAGE));
    let sh = Rc::downgrade(shell);
    reg.gallery_story("Monitor alert", move |i| {
        let app = gallery_reading().apps.remove(0);
        let a = Alert { key: "app:Firefox".into(), title: "Firefox is very busy".into(), body: "95% of a core for 2 minutes".into(), icon: app.icon, pids: app.pids };
        i.show_popup(&card(&a, &sh), 0);
    });
}

/// Reads, checks the alerts, and waits: 1 s while the page shows, else 5 s.
async fn run(shell: Weak<Shell>, reading: Rc<Observable<Reading>>, open: Rc<Cell<bool>>) {
    let mut sampler = Sampler::new();
    let mut watch = Watch::default();
    let mut last = Instant::now();
    loop {
        let wait = if open.get() { 1 } else { 5 };
        gtk::glib::timeout_future(Duration::from_secs(wait)).await;
        let Some(s) = shell.upgrade() else { return };
        let r = sampler.read();
        for a in watch.check(&r, &s.config.get().monitor, last.elapsed().as_secs_f64()) {
            if let Some(i) = s.focused_island() {
                i.show_popup(&card(&a, &shell), 0);
            }
        }
        last = Instant::now();
        reading.update(r);
    }
}

/// The alert in the island, laid out like a notification: who speaks, then
/// what happened, then Don't Warn Again and End App (or Show).
fn card(a: &Alert, shell: &Weak<Shell>) -> gtk::Box {
    let close = {
        let sh = shell.clone();
        move || {
            if let Some(s) = sh.upgrade() {
                s.islands().iter().for_each(|i| i.hide_popup());
            }
        }
    };

    let top = gtk::Box::builder().spacing(6).build();
    top.append(&gtk::Image::from_icon_name("computer-symbolic"));
    let time = gtk::glib::DateTime::now_local().and_then(|t| t.format("%H:%M")).map(|t| t.to_string()).unwrap_or_default();
    top.append(&gtk::Label::builder().label(format!("System Monitor · {time}")).xalign(0.0).hexpand(true).css_classes(["meta"]).build());
    let ignore = gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text("Ignore").css_classes(["flat", "circular"]).build();
    let c = close.clone();
    ignore.connect_clicked(move |_| c());
    top.append(&ignore);

    let middle = gtk::Box::builder().spacing(12).build();
    middle.append(&gtk::Image::builder().pixel_size(32).valign(gtk::Align::Start).icon_name(a.icon.as_deref().unwrap_or(if a.pids.is_empty() { "dialog-warning-symbolic" } else { "application-x-executable" })).build());
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).valign(gtk::Align::Center).hexpand(true).build();
    texts.append(&gtk::Label::builder().label(&a.title).xalign(0.0).wrap(true).css_classes(["summary"]).build());
    texts.append(&gtk::Label::builder().label(&a.body).xalign(0.0).wrap(true).build());
    middle.append(&texts);

    let never = gtk::Button::with_label("Don't Warn Again");
    let (key, sh, c) = (a.key.clone(), shell.clone(), close.clone());
    never.connect_clicked(move |_| {
        if let Some(s) = sh.upgrade() {
            s.edit_config(|c| match key.strip_prefix("app:") {
                Some(app) => c.monitor.ignored_apps.push(app.to_string()),
                None if key == "memory" => c.monitor.memory.on = false,
                None if key == "temperature" => c.monitor.temperature.on = false,
                None => c.monitor.disk.on = false,
            });
        }
        c();
    });
    let action = match a.pids.is_empty() {
        true => {
            let b = gtk::Button::with_label("Show");
            let sh = shell.clone();
            b.connect_clicked(move |_| {
                if let Some(i) = sh.upgrade().and_then(|s| s.focused_island()) {
                    i.show(PAGE);
                }
            });
            b
        }
        false => {
            let b = gtk::Button::builder().label("End App").css_classes(["destructive-action"]).build();
            let (pids, c) = (a.pids.clone(), close);
            b.connect_clicked(move |_| {
                page::end_app(&pids);
                c();
            });
            b
        }
    };
    let buttons = gtk::Box::builder().spacing(6).homogeneous(true).build();
    buttons.append(&never);
    buttons.append(&action);

    let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).css_classes(["monitor-alert"]).build();
    root.append(&top);
    root.append(&middle);
    root.append(&buttons);
    root
}

/// Settings > Modules > System Monitor: one row per alert, with its limit and time.
fn prefs(p: &mut Prefs) {
    let m = p.config.monitor.clone();
    type Field = fn(&mut niri_shell_config::Monitor) -> &mut niri_shell_config::Alert;
    let rules: [(&str, &str, f64, f64, Field); 4] = [
        ("An App Uses a Lot of CPU", "% of one core", 10.0, 1600.0, |m| &mut m.app_cpu),
        ("Memory Almost Full", "% used", 50.0, 100.0, |m| &mut m.memory),
        ("Hot Processor", "°C", 60.0, 110.0, |m| &mut m.temperature),
        ("Disk Almost Full", "GB free, or less", 1.0, 500.0, |m| &mut m.disk),
    ];
    for (title, unit, min, max, field) in rules {
        let rule = field(&mut m.clone()).clone();
        let row = adw::ExpanderRow::builder()
            .title(title)
            .subtitle(summary(&rule, unit))
            .show_enable_switch(true)
            .enable_expansion(rule.on)
            .build();
        let on = p.set(move |c, v: bool| field(&mut c.monitor).on = v);
        row.connect_enable_expansion_notify(move |r| on(r.enables_expansion()));
        let limit = spin_row("Limit", min, max, 1.0, rule.limit, p.set(move |c, v: f64| field(&mut c.monitor).limit = v));
        limit.set_subtitle(unit);
        let minutes = spin_row("Duration", 0.0, 60.0, 1.0, rule.minutes.into(), p.set(move |c, v: f64| field(&mut c.monitor).minutes = v as u32));
        minutes.set_subtitle("Minutes before the alert. 0 warns at once");
        let (r, l, mi) = (row.clone(), limit.clone(), minutes.clone());
        let update = move || {
            let rule = niri_shell_config::Alert { on: true, limit: l.value(), minutes: mi.value() as u32 };
            r.set_subtitle(&summary(&rule, unit));
        };
        let u = Rc::new(update);
        let u2 = u.clone();
        limit.connect_value_notify(move |_| u());
        minutes.connect_value_notify(move |_| u2());
        row.add_row(&limit);
        row.add_row(&minutes);
        p.row("shell", "Alerts", &row);
    }
    for app in m.ignored_apps {
        let row = adw::ActionRow::builder().title(&app).subtitle("Never warned about").build();
        let forget = gtk::Button::builder().icon_name("edit-undo-symbolic").tooltip_text("Warn again").valign(gtk::Align::Center).css_classes(["flat"]).build();
        let (name, r) = (app.clone(), row.clone());
        let remove = p.set(move |c, _: ()| c.monitor.ignored_apps.retain(|a| *a != name));
        forget.connect_clicked(move |_| {
            remove(());
            r.set_visible(false);
        });
        row.add_suffix(&forget);
        p.row("shell", "Ignored Apps", &row);
    }
}

fn summary(rule: &niri_shell_config::Alert, unit: &str) -> String {
    let after = match rule.minutes {
        0 => String::new(),
        1 => ", for 1 minute".into(),
        m => format!(", for {m} minutes"),
    };
    let gap = if unit.starts_with(['%', '°']) { "" } else { " " };
    format!("{:.0}{gap}{unit}{after}", rule.limit)
}

/// A busy afternoon, for the gallery.
fn gallery_reading() -> Reading {
    let app = |name: &str, icon: &str, cpu: f64| App { name: name.into(), icon: Some(icon.into()), cpu, pids: vec![1] };
    Reading {
        cpu: 41.0,
        cores: 16,
        mem_used: 6_100_000_000,
        mem_total: 16_000_000_000,
        temp: Some(52.0),
        net_down: 2_400_000.0,
        net_up: 120_000.0,
        disk_free: 142_000_000_000,
        disk_total: 512_000_000_000,
        battery_watts: Some(9.8),
        battery_hours: Some(4.33),
        apps: vec![app("Firefox", "firefox", 18.0), app("Text Editor", "org.gnome.TextEditor", 9.0), app("Music", "audio-x-generic", 4.0)],
    }
}

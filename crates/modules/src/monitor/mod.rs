//! System monitor: a Monitor page in the island, and alerts that speak only
//! when something matters (a runaway app, memory or disk almost full, a CPU
//! that slows down because of heat). Readings come from /proc and /sys, every
//! 5 s, or every second while the page shows.

mod alerts;
mod gallery;
mod page;
mod sample;

use adw::prelude::*;
use alerts::{Alert, Watch};
use nirikara_core::module::Page;
use nirikara_core::prefs::{Prefs, spin_row};
use nirikara_core::{Module, Observable, Registry, Shell, css};
use sample::{Reading, Sampler};
use std::cell::Cell;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

pub const MODULE: Module = Module { id: "monitor", title: "System Monitor", icon: "computer-symbolic", description: "A page with the system's load and busiest apps, and alerts when something goes wrong.", start, prefs };

const PAGE: &str = "monitor";

/// Each kind of alert (the start of its key) and its status icon. Adwaita has
/// no memory, heat or busy icon: install.sh installs ours from contrib/icons.
const KINDS: [(&str, &str); 4] = [("memory", "nirikara-memory-symbolic"), ("temperature", "nirikara-hot-symbolic"), ("disk", "drive-harddisk-symbolic"), ("app", "nirikara-busy-symbolic")];

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("monitor/style.css"));
    let reading = Observable::new(Reading::default());
    let held = Observable::new(Vec::<Alert>::new());
    let open = Rc::new(Cell::new(false));
    match nirikara_core::is_fake() {
        true => {
            reading.update(gallery::reading());
            gallery::add(&reading, &held, reg);
        }
        false => nirikara_core::spawn(run(Rc::downgrade(shell), reading.clone(), held.clone(), open.clone())),
    }

    // A debug build finds our icons in the repo.
    #[cfg(debug_assertions)]
    if let Some(display) = gtk::gdk::Display::default() {
        let theme = gtk::IconTheme::for_display(&display);
        if !theme.has_icon(KINDS[0].1) {
            theme.add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/../../contrib/icons"));
        }
    }
    // One icon per kind of alert that holds. A click opens the page.
    reg.status_zone(Some(PAGE), move |_| {
        let row = gtk::Box::builder().spacing(8).build();
        let icons = KINDS.map(|(_, name)| {
            let i = gtk::Image::builder().icon_name(name).css_classes(["warning"]).build();
            row.append(&i);
            i
        });
        let r = row.clone();
        held.subscribe(move |held| {
            for ((kind, _), icon) in KINDS.iter().zip(&icons) {
                let mine: Vec<_> = held.iter().filter(|a| a.key.split(':').next() == Some(kind)).collect();
                icon.set_visible(!mine.is_empty());
                let tip: Vec<_> = mine.iter().map(|a| format!("{}\n{}", a.title, a.body)).collect();
                icon.set_tooltip_text(Some(&tip.join("\n\n")));
            }
            r.set_visible(!held.is_empty());
        });
        nirikara_core::widgets::name(&row, "System Monitor Alerts");
        row.upcast()
    });

    reg.quick_button(|ctx| {
        // GNOME System Monitor's icon when installed: Adwaita has no gauge icon.
        let theme = gtk::IconTheme::for_display(&gtk::gdk::Display::default().expect("a display"));
        let icon = ["org.gnome.SystemMonitor-symbolic", "computer-symbolic"].into_iter().find(|i| theme.has_icon(i)).unwrap_or("computer-symbolic");
        let ctx = ctx.clone();
        nirikara_core::widgets::round_button(icon, "System Monitor", move || ctx.show(PAGE)).upcast()
    });
    let (r, sh) = (reading.clone(), Rc::downgrade(shell));
    reg.page(PAGE, true, move |ctx| {
        let root = page::build(&r, &sh, ctx);
        let (o1, o2) = (open.clone(), open.clone());
        Page { widget: root.upcast(), on_show: Some(Box::new(move || o1.set(true))), on_hide: Some(Box::new(move || o2.set(false))) }
    });
    reg.find_page("System Monitor", "cpu memory ram load processes tasks", "computer-symbolic", PAGE);
    reg.gallery_story("System monitor", |i| i.show(PAGE));
    let sh = Rc::downgrade(shell);
    reg.gallery_story("Monitor alert", move |i| {
        let app = gallery::reading().apps.remove(0);
        let a = Alert { key: "app:Firefox".into(), title: "Firefox is very busy".into(), body: "95% of a core for 2 minutes".into(), icon: app.icon, pids: app.pids };
        i.show_popup(&card(&a, &sh), 0);
    });
    let sh = Rc::downgrade(shell);
    reg.gallery_story("Monitor heat alert", move |i| {
        let a = Alert { key: "temperature".into(), title: "The processor is too hot".into(), body: "88 °C: it slows down to cool off".into(), icon: None, pids: Vec::new() };
        i.show_popup(&card(&a, &sh), 0);
    });
    let sh = Rc::downgrade(shell);
    reg.gallery_story("Monitor disk alert", move |i| {
        let a = Alert { key: "disk:/".into(), title: "Disk almost full".into(), body: "1.3 GB left on /".into(), icon: None, pids: Vec::new() };
        i.show_popup(&card(&a, &sh), 0);
    });
}

/// Reads, checks the alerts, and waits: 1 s while the page shows, else 5 s.
async fn run(shell: Weak<Shell>, reading: Rc<Observable<Reading>>, held: Rc<Observable<Vec<Alert>>>, open: Rc<Cell<bool>>) {
    let mut sampler = Sampler::new();
    let mut watch = Watch::default();
    let mut last = Instant::now();
    loop {
        let wait = if open.get() { 1 } else { 5 };
        gtk::glib::timeout_future(Duration::from_secs(wait)).await;
        let Some(s) = shell.upgrade() else { return };
        let r = sampler.read();
        let (new, now) = watch.check(&r, &s.config.get().monitor, last.elapsed().as_secs_f64());
        for a in new {
            if let Some(i) = s.focused_island() {
                i.show_popup(&card(&a, &shell), 0);
            }
        }
        held.update(now);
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
    top.append(&gtk::Label::builder().label(format!("System Monitor · {time}")).xalign(0.0).hexpand(true).css_classes(["caption", "dim-label"]).build());
    let ignore = gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text("Ignore").css_classes(["flat", "circular"]).build();
    nirikara_core::widgets::name(&ignore, "Ignore");
    let c = close.clone();
    ignore.connect_clicked(move |_| c());
    top.append(&ignore);

    let middle = gtk::Box::builder().spacing(12).build();
    middle.append(&gtk::Image::builder().pixel_size(32).valign(gtk::Align::Start).icon_name(a.icon.as_deref().unwrap_or(if a.pids.is_empty() { "dialog-warning-symbolic" } else { "application-x-executable" })).build());
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).valign(gtk::Align::Center).hexpand(true).build();
    texts.append(&gtk::Label::builder().label(&a.title).xalign(0.0).wrap(true).css_classes(["heading"]).build());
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
    // The installed monitor apps, after "Automatic" (the empty id).
    let all = gtk::gio::AppInfo::all();
    let apps: Vec<(String, String)> = std::iter::once((String::new(), "Automatic".to_string()))
        .chain(page::APPS.iter().filter_map(|id| all.iter().find(|a| a.id().as_deref() == Some(*id)).map(|a| (id.to_string(), a.name().to_string()))))
        .collect();
    let names: Vec<&str> = apps.iter().map(|a| a.1.as_str()).collect();
    let row = adw::ComboRow::builder()
        .title("App")
        .subtitle("Opened by the page's link. Automatic: Resources, or another one installed")
        .model(&gtk::StringList::new(&names))
        .selected(apps.iter().position(|a| a.0 == m.app).unwrap_or(0) as u32)
        .build();
    let set = p.set(|c, id: String| c.monitor.app = id);
    row.connect_selected_notify(move |r| {
        if let Some(a) = apps.get(r.selected() as usize) {
            set(a.0.clone());
        }
    });
    p.row("shell", "Page", &row);
    type Field = fn(&mut nirikara_config::Monitor) -> &mut nirikara_config::Alert;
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
        limit.set_subtitle(match unit {
            // Intel and ARM CPUs say when they slow down: the limit is for the others.
            "°C" => "°C. Only for processors that do not say when they slow down",
            _ => unit,
        });
        let minutes = spin_row("Duration", 0.0, 60.0, 1.0, rule.minutes.into(), p.set(move |c, v: f64| field(&mut c.monitor).minutes = v as u32));
        minutes.set_subtitle("Minutes before the alert. 0 warns at once");
        let (r, l, mi) = (row.clone(), limit.clone(), minutes.clone());
        let update = move || {
            let rule = nirikara_config::Alert { on: true, limit: l.value(), minutes: mi.value() as u32 };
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
        nirikara_core::widgets::name(&forget, "Warn Again");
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

fn summary(rule: &nirikara_config::Alert, unit: &str) -> String {
    let after = match rule.minutes {
        0 => String::new(),
        1 => ", for 1 minute".into(),
        m => format!(", for {m} minutes"),
    };
    let gap = if unit.starts_with(['%', '°']) { "" } else { " " };
    let first = if unit == "°C" { "Slows down, or " } else { "" };
    format!("{first}{:.0}{gap}{unit}{after}", rule.limit)
}

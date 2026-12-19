//! The Monitor page: four rings (CPU, memory, temperature, disk), a card with
//! network and battery, and a card with the busiest apps. The header links to
//! the alert settings and to a full monitor app.

use super::sample::{App, Reading};
use adw::prelude::*;
use gtk::gio;
use nirikara_core::{Ctx, Observable, Shell, widgets};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// Full monitor apps, first found wins.
pub(super) const APPS: &[&str] = &["org.gnome.Resources.desktop", "net.nokyan.Resources.desktop", "io.missioncenter.MissionCenter.desktop", "org.gnome.SystemMonitor.desktop"];
/// Rows in the apps card.
const TOP: usize = 3;

pub fn build(reading: &Rc<Observable<Reading>>, shell: &Weak<Shell>, ctx: &Ctx) -> gtk::Box {
    let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).css_classes(["island-page", "panel", "monitor"]).build();

    let head = gtk::Box::builder().spacing(6).build();
    head.append(&gtk::Label::builder().label("System").css_classes(["title-4"]).hexpand(true).xalign(0.0).build());
    let (sh, c) = (shell.clone(), ctx.clone());
    head.append(&widgets::round_button("preferences-system-symbolic", "Alert Settings", move || {
        c.collapse();
        if let Some(s) = sh.upgrade() {
            s.open_settings_at(Some("monitor"));
        }
    }));
    let chosen = {
        let sh = shell.clone();
        move || app(&sh.upgrade().map(|s| s.config.get().monitor.app).unwrap_or_default())
    };
    if let Some(first) = chosen() {
        let c = ctx.clone();
        let choose = chosen.clone();
        let open = widgets::round_button("adw-external-link-symbolic", &format!("Open {}", first.name()), move || {
            c.collapse();
            let Some(app) = choose() else { return };
            if nirikara_core::is_fake() {
                return eprintln!("monitor: open {} (gallery: not opened)", app.name());
            }
            nirikara_plugin::launch::app(&app);
        });
        // The app can change in the settings: name it when the tooltip shows.
        open.connect_query_tooltip(move |_, _, _, _, tip| {
            tip.set_text(chosen().map(|a| format!("Open {}", a.name())).as_deref());
            true
        });
        head.append(&open);
    }
    root.append(&head);

    let rings = gtk::Box::builder().homogeneous(true).css_classes(["rings"]).build();
    let [cpu, mem, temp, disk] = ["CPU", "Memory", "Heat", "Disk"].map(Ring::new);
    for r in [&cpu, &mem, &temp, &disk] {
        rings.append(&r.root);
    }
    root.append(&rings);

    let system = card();
    let net = Line::new(&system, "network-transmit-receive-symbolic", "Network");
    // Two fixed columns, so the line does not move as the numbers change.
    let [down, up] = ["↓", "↑"].map(|_| gtk::Label::builder().width_chars(10).xalign(1.0).css_classes(["numeric", "dim-label"]).build());
    net.value.set_visible(false);
    net.row.append(&down);
    net.row.append(&up);
    let battery = Line::new(&system, "battery-symbolic", "Battery");
    root.append(&system);

    let apps_title = gtk::Label::builder().label("Most Active").css_classes(["caption-heading", "dim-label"]).xalign(0.0).margin_start(4).margin_top(2).build();
    root.append(&apps_title);
    let apps_card = card();
    let rows: Vec<AppRow> = (0..TOP).map(|_| AppRow::new(&apps_card, ctx)).collect();
    root.append(&apps_card);

    reading.subscribe(move |r: &Reading| {
        let frac = |a: u64, b: u64| if b > 0 { a as f64 / b as f64 } else { 0.0 };
        let size = |b: u64| gtk::glib::format_size(b).to_string();
        cpu.set(r.cpu / 100.0, &format!("{:.0}%", r.cpu), r.cpu > 90.0, &format!("{} cores", r.cores));
        let m = frac(r.mem_used, r.mem_total);
        mem.set(m, &format!("{:.0}%", m * 100.0), m > 0.9, &format!("{} of {} used", size(r.mem_used), size(r.mem_total)));
        match r.temp {
            Some(t) => temp.set(t / 100.0, &format!("{t:.0}°"), t > 85.0, "Processor temperature"),
            None => temp.set(0.0, "–", false, "No temperature sensor"),
        }
        let d = 1.0 - frac(r.disk_free, r.disk_total);
        disk.set(d, &format!("{:.0}%", d * 100.0), d > 0.95, &format!("{} free of {}", size(r.disk_free), size(r.disk_total)));
        down.set_label(&format!("↓ {}", rate(r.net_down)));
        up.set_label(&format!("↑ {}", rate(r.net_up)));
        battery.row.set_visible(r.battery_watts.is_some());
        if let Some(w) = r.battery_watts {
            let left = r.battery_hours.map(|h| format!(" · {}:{:02} left", h as u32, (h.fract() * 60.0) as u32)).unwrap_or_default();
            battery.value.set_label(&format!("{w:.1} W{left}"));
        }
        // Rows are kept and refilled, so a hovered button stays under the pointer.
        for (i, row) in rows.iter().enumerate() {
            row.set(r.apps.get(i));
        }
        apps_title.set_visible(!r.apps.is_empty());
        apps_card.set_visible(!r.apps.is_empty());
    });
    root
}

/// A rounded card, like a notification.
fn card() -> gtk::Box {
    gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["monitor-card"]).build()
}

/// An icon, a title, and a value on the right.
struct Line {
    row: gtk::Box,
    value: gtk::Label,
}

impl Line {
    fn new(card: &gtk::Box, icon: &str, title: &str) -> Self {
        let row = gtk::Box::builder().spacing(10).css_classes(["monitor-row"]).build();
        row.append(&gtk::Image::builder().icon_name(icon).css_classes(["dim-label"]).build());
        row.append(&gtk::Label::builder().label(title).hexpand(true).xalign(0.0).build());
        let value = gtk::Label::builder().css_classes(["numeric", "dim-label"]).build();
        row.append(&value);
        card.append(&row);
        Self { row, value }
    }
}

/// An app with its share of the whole CPU, and a button that ends it.
struct AppRow {
    row: gtk::Box,
    icon: gtk::Image,
    name: gtk::Label,
    cpu: gtk::Label,
    end: gtk::Button,
    pids: Rc<RefCell<Vec<i32>>>,
}

impl AppRow {
    fn new(card: &gtk::Box, ctx: &Ctx) -> Self {
        let row = gtk::Box::builder().spacing(10).css_classes(["monitor-row", "app"]).build();
        let icon = gtk::Image::builder().pixel_size(24).build();
        let name = gtk::Label::builder().hexpand(true).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let cpu = gtk::Label::builder().width_chars(4).xalign(1.0).css_classes(["numeric", "dim-label"]).build();
        let end = gtk::Button::builder().icon_name("window-close-symbolic").valign(gtk::Align::Center).css_classes(["flat", "circular", "end"]).build();
        nirikara_core::widgets::name(&end, "End Process");
        let pids = Rc::new(RefCell::new(Vec::new()));
        let (p, c) = (pids.clone(), ctx.clone());
        end.connect_clicked(move |_| {
            c.collapse();
            end_app(&p.borrow());
        });
        for w in [icon.upcast_ref::<gtk::Widget>(), name.upcast_ref(), cpu.upcast_ref(), end.upcast_ref()] {
            row.append(w);
        }
        card.append(&row);
        Self { row, icon, name, cpu, end, pids }
    }

    fn set(&self, app: Option<&App>) {
        self.row.set_visible(app.is_some());
        let Some(app) = app else { return };
        self.icon.set_icon_name(Some(app.icon.as_deref().unwrap_or("application-x-executable")));
        self.name.set_label(&app.name);
        self.cpu.set_label(&format!("{:.0}%", app.cpu));
        self.end.set_tooltip_text(Some(&format!("End {}", app.name)));
        *self.pids.borrow_mut() = app.pids.clone();
    }
}

/// Asks the app's processes to quit (SIGTERM), like closing its windows.
pub fn end_app(pids: &[i32]) {
    if nirikara_core::is_fake() {
        return eprintln!("monitor: end {pids:?} (gallery: nothing sent)");
    }
    let pids: Vec<String> = pids.iter().map(|p| p.to_string()).collect();
    let mut args = vec!["kill", "-TERM", "--"];
    args.extend(pids.iter().map(|p| p.as_str()));
    nirikara_core::cmd::spawn(&args);
}

/// "2.4 MB/s", or "880 B/s" (GLib would say "880 bytes").
fn rate(bytes: f64) -> String {
    match bytes < 1000.0 {
        true => format!("{bytes:.0} B/s"),
        false => format!("{}/s", gtk::glib::format_size(bytes as u64)),
    }
}

/// A round gauge with its value inside and a caption below. The arc eases to
/// each new value.
struct Ring {
    root: gtk::Box,
    area: gtk::DrawingArea,
    value: gtk::Label,
    target: Cell<f64>,
    shown: Rc<Cell<f64>>,
    warn: Rc<Cell<bool>>,
    anim: RefCell<Option<adw::TimedAnimation>>,
}

impl Ring {
    fn new(caption: &str) -> Self {
        let area = gtk::DrawingArea::builder().content_width(60).content_height(60).halign(gtk::Align::Center).build();
        let (shown, warn) = (Rc::new(Cell::new(0.0_f64)), Rc::new(Cell::new(false)));
        let (f, w) = (shown.clone(), warn.clone());
        area.set_draw_func(move |a, cr, width, height| {
            let (x, y) = (f64::from(width) / 2.0, f64::from(height) / 2.0);
            let r = x.min(y) - 3.5;
            let fg = a.color();
            cr.set_line_width(5.0);
            cr.set_source_rgba(fg.red().into(), fg.green().into(), fg.blue().into(), 0.12);
            cr.arc(x, y, r, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();
            let frac = f.get().clamp(0.0, 1.0);
            if frac <= 0.0 {
                return;
            }
            // Adwaita's yellow 4, like the warning color.
            let c = match w.get() {
                true => gtk::gdk::RGBA::new(0.898, 0.647, 0.039, 1.0),
                false => adw::StyleManager::default().accent_color_rgba(),
            };
            cr.set_source_rgba(c.red().into(), c.green().into(), c.blue().into(), 1.0);
            cr.set_line_cap(gtk::cairo::LineCap::Round);
            let start = -std::f64::consts::FRAC_PI_2;
            cr.arc(x, y, r, start, start + std::f64::consts::TAU * frac);
            let _ = cr.stroke();
        });
        let value = gtk::Label::builder().css_classes(["ring-value", "numeric"]).build();
        let overlay = gtk::Overlay::builder().child(&area).halign(gtk::Align::Center).build();
        overlay.add_overlay(&value);
        let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).css_classes(["ring"]).build();
        root.append(&overlay);
        root.append(&gtk::Label::builder().label(caption).css_classes(["caption", "dim-label"]).build());
        Self { root, area, value, target: Cell::new(0.0), shown, warn, anim: RefCell::new(None) }
    }

    fn set(&self, frac: f64, text: &str, warn: bool, tooltip: &str) {
        self.value.set_label(text);
        self.root.set_tooltip_text(Some(tooltip));
        if self.warn.replace(warn) != warn {
            self.area.queue_draw();
        }
        if (self.target.replace(frac) - frac).abs() < 0.001 {
            return;
        }
        let (shown, area) = (self.shown.clone(), self.area.clone());
        let target = adw::CallbackAnimationTarget::new(move |v| {
            shown.set(v);
            area.queue_draw();
        });
        let anim = adw::TimedAnimation::builder().widget(&self.area).value_from(self.shown.get()).value_to(frac).duration(400).easing(adw::Easing::EaseOutCubic).target(&target).build();
        anim.play();
        if let Some(old) = self.anim.replace(Some(anim)) {
            old.pause();
        }
    }
}

/// The app the page opens: `choice` (a .desktop id) when it is installed, else
/// the first installed of [`APPS`].
pub(super) fn app(choice: &str) -> Option<gio::AppInfo> {
    let all = gio::AppInfo::all();
    let find = |id: &str| all.iter().find(|a| a.id().as_deref() == Some(id)).cloned();
    find(choice).or_else(|| APPS.iter().find_map(|id| find(id)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn rate_text() {
        // GLib puts a no-break space between number and unit.
        assert_eq!(super::rate(880.4), "880 B/s");
        assert_eq!(super::rate(2_400_000.0), "2.4\u{a0}MB/s");
    }
}

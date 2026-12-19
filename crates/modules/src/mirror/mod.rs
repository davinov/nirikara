//! Mirror an output on another one, for presentations. It runs `wl-mirror`,
//! full screen on the target output. A button in quick settings (with two
//! outputs or more) and the `mirror` action open the page. Windows are not
//! supported yet: niri only gives outputs to `wl-mirror`.

use adw::prelude::*;
use gtk::{gio, glib};
use nirikara_core::module::Page;
use nirikara_core::niri::NiriState;
use nirikara_core::{Ctx, Module, Observable, Registry, Shell, cmd, widgets};
use std::cell::RefCell;
use std::rc::Rc;

pub const MODULE: Module = Module { id: "mirror", title: "Mirror", icon: "video-joined-displays-symbolic", description: "Shows one output on another, full screen, for presentations. Needs wl-mirror.", start, prefs: |_| {} };

const PAGE: &str = "mirror";
const ICON: &str = "video-joined-displays-symbolic";

/// A running mirror: the output it shows, and the output it fills.
#[derive(Clone, Debug, PartialEq)]
struct Active {
    source: String,
    target: String,
}

struct Mirror {
    active: Rc<Observable<Option<Active>>>,
    proc: RefCell<Option<gio::Subprocess>>,
}

impl Mirror {
    fn start(self: &Rc<Self>, source: &str, target: &str) {
        if self.active.get().is_some() || source == target {
            return;
        }
        let active = Active { source: source.into(), target: target.into() };
        if nirikara_core::is_fake() {
            return self.active.set(Some(active));
        }
        // -F alone would pick the output of the window: name the target.
        let proc = match cmd::subprocess(&["wl-mirror", "-F", "--fullscreen-output", target, source]) {
            Ok(p) => p,
            Err(e) => return eprintln!("mirror: wl-mirror: {e}"),
        };
        *self.proc.borrow_mut() = Some(proc.clone());
        self.active.set(Some(active));
        let this = self.clone();
        glib::spawn_future_local(async move {
            let _ = proc.wait_future().await;
            // Only reset if no newer mirror took its place.
            if this.proc.borrow().as_ref() == Some(&proc) {
                this.proc.take();
                this.active.set(None);
            }
        });
    }

    fn stop(&self) {
        if let Some(p) = self.proc.take() {
            // SIGTERM.
            p.send_signal(15);
        }
        self.active.set(None);
    }
}

/// The outputs, by name. Each output has at least one workspace.
fn outputs(state: &NiriState) -> Vec<String> {
    let mut all: Vec<String> = state.workspaces.iter().filter_map(|w| w.output.clone()).collect();
    all.sort();
    all.dedup();
    // The gallery has no outputs of its own.
    if nirikara_core::is_fake() && all.len() < 2 {
        return vec!["eDP-1".into(), "HDMI-A-1".into()];
    }
    all
}

fn available() -> bool {
    nirikara_core::is_fake() || glib::find_program_in_path("wl-mirror").is_some()
}

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    let mirror = Rc::new(Mirror { active: Observable::new(None), proc: RefCell::new(None) });
    let m = mirror.clone();
    nirikara_core::on_drop(move || m.stop());

    // The button: only with a second output to show on, or while a mirror runs.
    let (m, niri) = (mirror.clone(), shell.niri.clone());
    reg.quick_button(move |ctx| {
        let ctx = ctx.clone();
        let button = widgets::round_button(ICON, "Mirror", move || ctx.show(PAGE));
        let (b, m) = (button.clone(), m.clone());
        niri.state.subscribe(move |s| b.set_visible(available() && (outputs(s).len() > 1 || m.active.get().is_some())));
        button.upcast()
    });
    // While it mirrors, an icon in the island. A click opens quick settings.
    let m = mirror.clone();
    reg.status_icon(move |_| {
        let icon = gtk::Image::builder().icon_name(ICON).build();
        let i = icon.clone();
        m.active.subscribe(move |a| {
            i.set_visible(a.is_some());
            if let Some(a) = a {
                let text = format!("Mirroring {} on {}", title(&a.source), title(&a.target));
                i.set_tooltip_text(Some(&text));
                nirikara_core::widgets::name(&i, &text);
            }
        });
        icon.upcast()
    });
    let m = mirror.clone();
    reg.gallery_story("Mirror: running", move |i| {
        m.stop();
        m.start("eDP-1", "HDMI-A-1");
        i.show(PAGE)
    });
    let (m, sh) = (mirror, Rc::downgrade(shell));
    reg.page(PAGE, true, move |ctx| {
        let Some(shell) = sh.upgrade() else { return Page { widget: gtk::Box::new(gtk::Orientation::Vertical, 0).upcast(), on_show: None, on_hide: None } };
        Page { widget: page(&shell, &m, ctx).upcast(), on_show: None, on_hide: None }
    });
    reg.gallery_story("Mirror", |i| i.show(PAGE));
}

/// What a user knows an output by: the model of the screen. A laptop panel
/// has no useful model, so it is "Built-in display". The connector (`eDP-1`)
/// stays as the subtitle.
fn title(connector: &str) -> String {
    let internal = ["eDP", "LVDS", "DSI"].iter().any(|p| connector.starts_with(p));
    if internal {
        return "Built-in display".into();
    }
    let model = gtk::gdk::Display::default().and_then(|d| {
        let monitors = d.monitors();
        (0..monitors.n_items()).filter_map(|i| monitors.item(i).and_downcast::<gtk::gdk::Monitor>()).find(|m| m.connector().as_deref() == Some(connector)).and_then(|m| m.model())
    });
    // Some screens report a raw id like "0x1234".
    match model {
        Some(m) if !m.is_empty() && !m.starts_with("0x") => m.to_string(),
        _ => "External display".into(),
    }
}

/// What the page shows: while a mirror runs, what it shows and a Stop button.
/// Otherwise two lists of outputs (what to show, where) and a Start button.
fn page(shell: &Rc<Shell>, mirror: &Rc<Mirror>, ctx: &Ctx) -> gtk::Box {
    let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).css_classes(["island-page", "panel", "mirror-page"]).build();
    // The picks live as long as the page. The target is cleared when it equals the source.
    let source: Rc<RefCell<Option<String>>> = Rc::default();
    let target: Rc<RefCell<Option<String>>> = Rc::default();
    let redraw: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::default();

    let draw = {
        let (root, mirror, ctx, shell) = (root.clone(), mirror.clone(), ctx.clone(), shell.clone());
        let (source, target, redraw) = (source.clone(), target.clone(), redraw.clone());
        move || {
            widgets::clear(&root);
            root.append(&gtk::Label::builder().label("Mirror").xalign(0.0).css_classes(["title-4"]).margin_bottom(4).build());
            if let Some(a) = mirror.active.get() {
                let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
                let row = adw::ActionRow::builder().title(glib::markup_escape_text(&title(&a.source))).subtitle(format!("Shown full screen on {}", glib::markup_escape_text(&title(&a.target)))).build();
                row.add_prefix(&gtk::Image::from_icon_name(ICON));
                list.append(&row);
                root.append(&list);
                let stop = gtk::Button::builder().label("Stop").css_classes(["pill", "destructive-action"]).halign(gtk::Align::Center).margin_top(6).build();
                let (m, ctx) = (mirror.clone(), ctx.clone());
                stop.connect_clicked(move |_| {
                    m.stop();
                    ctx.collapse();
                });
                return root.append(&stop);
            }
            let all = outputs(&shell.niri.state.get());
            // Defaults: the focused output, then the first other one.
            let mut src = source.borrow().clone().filter(|s| all.contains(s));
            if src.is_none() {
                src = shell.niri.state.get().focused_output.filter(|s| all.contains(s)).or(all.first().cloned());
            }
            let others: Vec<&String> = all.iter().filter(|o| Some(*o) != src.as_ref()).collect();
            let mut dst = target.borrow().clone().filter(|t| others.contains(&t));
            if dst.is_none() {
                dst = others.first().map(|s| (*s).clone());
            }
            *source.borrow_mut() = src.clone();
            *target.borrow_mut() = dst.clone();

            let choice = |caption: &str, options: Vec<&String>, picked: &Option<String>, slot: Rc<RefCell<Option<String>>>| {
                root.append(&gtk::Label::builder().label(caption).xalign(0.0).css_classes(["heading"]).margin_top(4).build());
                let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
                for name in options {
                    let row = adw::ActionRow::builder().title(glib::markup_escape_text(&title(name))).subtitle(glib::markup_escape_text(name)).activatable(true).build();
                    row.add_prefix(&gtk::Image::from_icon_name("video-display-symbolic"));
                    let check = gtk::Image::from_icon_name("object-select-symbolic");
                    check.set_visible(picked.as_ref() == Some(name));
                    row.add_suffix(&check);
                    let (slot, name, redraw) = (slot.clone(), name.clone(), redraw.clone());
                    row.connect_activated(move |_| {
                        if slot.borrow().as_ref() != Some(&name) {
                            *slot.borrow_mut() = Some(name.clone());
                            // The target list depends on the source.
                            let f = redraw.borrow().clone();
                            if let Some(f) = f {
                                glib::idle_add_local_once(move || f());
                            }
                        }
                    });
                    list.append(&row);
                }
                root.append(&list);
            };
            choice("Show", all.iter().collect(), &src, source.clone());
            choice("On", others, &dst, target.clone());

            let go = gtk::Button::builder().label("Start").css_classes(["pill", "suggested-action"]).halign(gtk::Align::Center).margin_top(6).sensitive(src.is_some() && dst.is_some()).build();
            let (m, ctx, source, target) = (mirror.clone(), ctx.clone(), source.clone(), target.clone());
            go.connect_clicked(move |_| {
                if let (Some(s), Some(t)) = (source.borrow().clone(), target.borrow().clone()) {
                    m.start(&s, &t);
                    ctx.collapse();
                }
            });
            root.append(&go);
        }
    };
    let draw: Rc<dyn Fn()> = Rc::new(draw);
    *redraw.borrow_mut() = Some(draw.clone());
    // Redraw when outputs come and go, or the mirror starts or stops.
    let d = draw.clone();
    shell.niri.state.subscribe(move |_| d());
    mirror.active.subscribe(move |_| draw());
    root
}

//! The dock: pinned and running apps in a glass pane at the bottom edge. Dots
//! under an icon count its windows. It can hide while a window has the focus.
//! Apps can show a count badge and a progress bar on their icon.

mod apps;
mod gallery;
mod launcher;

use adw::prelude::*;
pub use apps::Finder;
use apps::Item;
use launcher::Badges;
use gtk::{gdk, gio, glib};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use nirikara_core::autohide::{self, EdgeStrip, Parker};
use niri_ipc::Action;
use nirikara_core::layer::{self, Side};
use nirikara_core::niri::{NiriState, Win};
use nirikara_core::prefs::{Prefs, spin_row};
use nirikara_core::{Module, Observable, Registry, Shell, css, on_drop, widgets, wings};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

pub const MODULE: Module = Module {
    id: "dock",
    title: "Dock",
    icon: "focus-windows-symbolic",
    description: "Pinned and running apps at the bottom of the screen. Right-click an app to pin it.",
    start,
    prefs,
};

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("dock/style.css"));
    let pins = Pins::new(shell);
    let finder = Finder::new();
    // Gallery: there are no real windows, a knob says if one has the focus.
    let fake_cover = Observable::new(false);
    let badges = Observable::new(Badges::new());
    launcher::listen(&badges);
    if nirikara_core::is_fake() {
        gallery::add(shell, reg, &fake_cover, &finder, &badges);
    }
    // Each screen's bottom-edge strip, made before its dock.
    let edges: Rc<RefCell<HashMap<String, EdgeStrip>>> = Rc::default();
    let (e, app) = (edges.clone(), shell.app.clone());
    reg.screen_windows(move |monitor| {
        let Some(connector) = monitor.connector() else { return vec![] };
        let strip = EdgeStrip::new(&app, monitor, &[Edge::Bottom], autohide::EDGE);
        let window = strip.window.clone();
        e.borrow_mut().insert(connector.to_string(), strip);
        vec![window]
    });
    reg.wing(Side::Bottom, move |ctx| {
        let edge = ctx.connector.as_ref().and_then(|c| edges.borrow().get(c).cloned());
        Dock::new(&ctx.shell, &pins, &finder, ctx.connector.clone(), edge, &fake_cover, &badges).glass.clone().upcast()
    });
}

/// Pinned apps: GNOME Shell's favorites when it is installed, so both share
/// them; the config otherwise, and in the gallery.
struct Pins {
    gnome: Option<gio::Settings>,
    shell: Rc<Shell>,
    list: Rc<Observable<Vec<String>>>,
}

impl Pins {
    fn new(shell: &Rc<Shell>) -> Rc<Self> {
        let gnome = (!nirikara_core::is_fake())
            .then(|| gio::SettingsSchemaSource::default()?.lookup("org.gnome.shell", true))
            .flatten()
            .map(|_| gio::Settings::new("org.gnome.shell"));
        let list = Observable::new(vec![]);
        match &gnome {
            Some(gs) => {
                let read = |gs: &gio::Settings| gs.strv("favorite-apps").iter().map(|s| s.to_string()).collect::<Vec<_>>();
                list.set(read(gs));
                let l = list.clone();
                let id = gs.connect_changed(Some("favorite-apps"), move |gs, _| l.update(read(gs)));
                let gs = gs.clone();
                on_drop(move || gs.disconnect(id));
            }
            None => {
                let l = list.clone();
                shell.config.subscribe(move |c| l.update(c.dock.pinned.clone()));
            }
        }
        Rc::new(Pins { gnome, shell: shell.clone(), list })
    }

    fn toggle(&self, id: &str) {
        let mut pins = self.list.get();
        match pins.iter().position(|p| p == id) {
            Some(i) => drop(pins.remove(i)),
            None => pins.push(id.to_string()),
        }
        self.set(pins);
    }

    fn set(&self, pins: Vec<String>) {
        match &self.gnome {
            Some(gs) => {
                let refs: Vec<&str> = pins.iter().map(String::as_str).collect();
                if let Err(e) = gs.set_strv("favorite-apps", refs.as_slice()) {
                    eprintln!("dock: cannot save the pins: {e}");
                }
            }
            None => self.shell.edit_config(|c| c.dock.pinned = pins),
        }
    }
}

/// One screen's dock.
struct Dock {
    shell: Rc<Shell>,
    pins: Rc<Pins>,
    finder: Rc<Finder>,
    /// `None` in the gallery.
    connector: Option<String>,
    edge: Option<EdgeStrip>,
    fake_cover: Rc<Observable<bool>>,
    badges: Rc<Observable<Badges>>,
    glass: gtk::Box,
    items: RefCell<Vec<Item>>,
    /// Each icon's count badge and progress bar, by item key. They change in place:
    /// a download's progress must not redraw the dock.
    marks: RefCell<HashMap<String, (gtk::Label, gtk::ProgressBar)>>,
    /// What the icons show now (icon size, then each item's look).
    look: RefCell<(u32, Vec<apps::Look>)>,
    /// The pointer is over the dock, or one of its menus is open, or an icon is dragged.
    inside: Cell<bool>,
    busy: Cell<bool>,
    /// Shown by the bottom edge, until the pointer leaves both the edge and the dock.
    revealed: Cell<bool>,
    parker: Parker,
    attached: Cell<Option<bool>>,
    /// The app name shown above the icon under the pointer.
    label: RefCell<Option<gtk::Popover>>,
}

impl Dock {
    fn new(
        shell: &Rc<Shell>,
        pins: &Rc<Pins>,
        finder: &Rc<Finder>,
        connector: Option<String>,
        edge: Option<EdgeStrip>,
        fake_cover: &Rc<Observable<bool>>,
        badges: &Rc<Observable<Badges>>,
    ) -> Rc<Self> {
        let glass = wings::glass();
        glass.add_css_class("dock");
        glass.set_spacing(0);
        let dock = Rc::new(Dock {
            shell: shell.clone(),
            pins: pins.clone(),
            finder: finder.clone(),
            connector,
            edge,
            fake_cover: fake_cover.clone(),
            badges: badges.clone(),
            glass,
            items: RefCell::default(),
            marks: RefCell::default(),
            look: RefCell::default(),
            inside: Cell::new(false),
            busy: Cell::new(false),
            revealed: Cell::new(false),
            parker: Parker::new(Edge::Bottom),
            attached: Cell::new(None),
            label: RefCell::default(),
        });
        let motion = gtk::EventControllerMotion::new();
        let d = Rc::downgrade(&dock);
        motion.connect_enter(move |_, _, _| {
            if let Some(d) = d.upgrade() {
                d.inside.set(true);
            }
        });
        // GTK sends no enter when it wrongly believes the pointer never left (see `draw`).
        let d = Rc::downgrade(&dock);
        motion.connect_motion(move |_, _, _| {
            if let Some(d) = d.upgrade() {
                d.inside.set(true);
            }
        });
        let d = Rc::downgrade(&dock);
        motion.connect_leave(move |_| {
            if let Some(d) = d.upgrade() {
                d.inside.set(false);
                d.hide_later(400);
            }
        });
        dock.glass.add_controller(motion);
        // The window exists once the wing holds the glass pane: then it can move.
        let d = Rc::downgrade(&dock);
        dock.glass.connect_realize(move |_| {
            let Some(d) = d.upgrade() else { return };
            // With the keyboard (Ctrl+Alt+Tab), the dock shows.
            if let Some(w) = d.window() {
                let d = Rc::downgrade(&d);
                w.connect_is_active_notify(move |_| {
                    if let Some(d) = d.upgrade() {
                        d.refresh();
                    }
                });
            }
            d.refresh();
        });
        let d = dock.clone();
        shell.niri.state.subscribe(move |_| d.refresh());
        let d = dock.clone();
        pins.list.subscribe(move |_| d.refresh());
        let d = dock.clone();
        shell.config.subscribe(move |_| d.refresh());
        let d = dock.clone();
        fake_cover.subscribe(move |_| d.refresh());
        let d = dock.clone();
        finder.changed.subscribe(move |_| d.refresh());
        let d = dock.clone();
        badges.subscribe(move |b| d.paint_marks(b));
        if let Some(edge) = &dock.edge {
            let d = dock.clone();
            edge.hover.subscribe(move |&on| match on {
                true => {
                    d.revealed.set(true);
                    d.refresh();
                }
                false => d.hide_later(400),
            });
        }
        dock
    }

    /// After `ms`, forgets the edge's reveal unless the pointer is on the dock or the edge.
    fn hide_later(self: &Rc<Self>, ms: u64) {
        let d = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(ms), move || {
            let Some(d) = d.upgrade() else { return };
            if d.inside.get() || d.busy.get() || d.edge.as_ref().is_some_and(|e| e.hover.get()) {
                return;
            }
            d.revealed.set(false);
            d.refresh();
        });
    }

    /// The menu or the drag is over: draws what changed meanwhile, then may hide.
    fn free(self: &Rc<Self>) {
        self.busy.set(false);
        self.refresh();
        self.hide_later(400);
    }

    fn refresh(self: &Rc<Self>) {
        let state = self.shell.niri.state.get();
        let config = self.shell.config.get();
        let cfg = config.dock;
        let items = apps::items(&self.pins.list.get(), &state.windows, &self.finder);
        let look = (cfg.icon_size, items.iter().map(Item::look).collect::<Vec<_>>());
        // Not under an open menu or a drag: without its icon, it would never tell its end,
        // and the dock would stay shown.
        if !self.busy.get() && *self.look.borrow() != look {
            self.draw(&items, cfg.icon_size);
            self.look.replace(look);
        }
        let any = !items.is_empty();
        if !any {
            // Empty, the wing slides it away itself, and back in when it fills again.
            self.parker.forget();
        }
        // Over a fullscreen window, the dock hides and shows at the edge, above it.
        let full = self.connector.as_ref().is_some_and(|c| self.shell.hides_for_fullscreen(c));
        let layer = if full { Layer::Overlay } else { Layer::Top };
        for w in self.window().into_iter().chain(self.edge.as_ref().map(|e| e.window.clone())) {
            if w.layer() != layer {
                w.set_layer(layer);
            }
        }
        let hides = full
            || match cfg.hide.as_str() {
                "never" => false,
                "autohide" => true,
                _ => self.covered(&state, &items, cfg.icon_size),
            };
        self.items.replace(items);
        // Not is_active: GTK keeps it on after the right-click menu closes.
        let focused = self.window().is_some_and(|w| w.keyboard_mode() == KeyboardMode::Exclusive);
        let shown = !hides || state.overview || self.revealed.get() || self.inside.get() || self.busy.get() || focused;
        self.glass.set_visible(any && (shown || self.connector.is_some()));
        // While the dock would hide, the strip stays: the pointer resting on the edge keeps it shown.
        if let Some(e) = &self.edge {
            e.show(any && hides, dock_size(&self.items.borrow(), cfg.icon_size).0 as i32);
        }
        // The attached switch moves the margins: park again once it is done (150 ms).
        let attached = config.appearance.attached;
        if self.attached.replace(Some(attached)).is_some_and(|a| a != attached) && self.parker.parked() {
            self.parker.forget();
            let d = Rc::downgrade(self);
            glib::timeout_add_local_once(Duration::from_millis(200), move || {
                if let Some(d) = d.upgrade() {
                    d.refresh();
                }
            });
            return;
        }
        if let Some(w) = self.window() {
            self.parker.park(&w, !shown, attached, |_| {});
            self.parker.reserve(&w, cfg.hide == "never");
        }
    }

    /// The dock's layer window. None in the gallery, or before the wing holds it.
    fn window(&self) -> Option<gtk::Window> {
        self.connector.as_ref()?;
        self.glass.root().and_downcast::<gtk::Window>()
    }

    /// Whether the focused window is on this screen's active workspace and under the
    /// dock. Without its place (niri 26.04 gives none for tiled windows), the focus alone counts.
    fn covered(&self, state: &NiriState, items: &[Item], icon_size: u32) -> bool {
        let Some(connector) = &self.connector else { return self.fake_cover.get() };
        let Some(ws) = state.workspaces.iter().find(|w| w.is_active && w.output.as_ref() == Some(connector)) else { return false };
        let Some(window) = state.windows.iter().find(|w| w.is_focused && w.workspace_id == Some(ws.id)) else { return false };
        let Some((x, y)) = window.pos else { return true };
        let Some((w, h)) = layer::screen_size(connector) else { return true };
        let (sw, sh) = (f64::from(w), f64::from(h));
        let (dw, dh) = dock_size(items, icon_size);
        let (x0, top) = ((sw - dw) / 2.0, sh - dh - f64::from(layer::MARGIN));
        // shortcut: places are in the workspace's view, which starts below the island's
        // reserved band; that band is guessed. Exact if niri ever gives the view's place.
        let band = f64::from(layer::GLASS_HEIGHT + layer::MARGIN);
        x < x0 + dw && x + window.size.0 > x0 && y + window.size.1 + band > top
    }

    fn draw(self: &Rc<Self>, items: &[Item], size: u32) {
        self.hide_label();
        // New icons make GTK guess where the pointer is, from its last place on the dock.
        let inside = self.inside.get();
        widgets::clear(&self.glass);
        self.marks.borrow_mut().clear();
        for item in items {
            self.glass.append(&self.icon(item, size));
        }
        self.paint_marks(&self.badges.get());
        self.inside.set(inside);
    }

    /// Shows each app's count and progress, or hides them.
    fn paint_marks(&self, badges: &Badges) {
        for (key, (count, progress)) in self.marks.borrow().iter() {
            let n = badges.get(key).and_then(launcher::Badge::count);
            count.set_label(&n.map(launcher::count_text).unwrap_or_default());
            count.set_visible(n.is_some());
            let f = badges.get(key).and_then(launcher::Badge::progress);
            progress.set_fraction(f.unwrap_or(0.0));
            progress.set_visible(f.is_some());
        }
    }

    fn icon(self: &Rc<Self>, item: &Item, size: u32) -> gtk::Button {
        let image = match item.app.as_ref().and_then(|a| a.icon()) {
            Some(icon) => gtk::Image::from_gicon(&icon),
            None => gtk::Image::from_icon_name(&item.key.trim_start_matches("window:").to_lowercase()),
        };
        image.set_pixel_size(size as i32);
        let dots = gtk::Box::builder().spacing(3).halign(gtk::Align::Center).css_classes(["dots"]).build();
        for _ in 0..item.windows.len().min(4) {
            dots.append(&gtk::Box::builder().css_classes(["dot"]).build());
        }
        // The badge sits in the icon's top-right corner, the progress bar over its bottom.
        let count = gtk::Label::builder()
            .halign(gtk::Align::End)
            .valign(gtk::Align::Start)
            .visible(false)
            .can_target(false)
            .css_classes(["badge", "numeric"])
            .build();
        let progress = gtk::ProgressBar::builder()
            .valign(gtk::Align::End)
            .visible(false)
            .can_target(false)
            .css_classes(["progress"])
            .build();
        self.marks.borrow_mut().insert(item.key.clone(), (count.clone(), progress.clone()));
        let overlay = gtk::Overlay::builder().child(&image).build();
        overlay.add_overlay(&progress);
        overlay.add_overlay(&count);
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(3).build();
        content.append(&overlay);
        content.append(&dots);
        let button = gtk::Button::builder().child(&content).css_classes(["dock-item", "flat"]).build();
        nirikara_core::widgets::name(&button, &item.name());
        if item.focused() {
            button.add_css_class("focused");
        }
        let (d, key) = (Rc::downgrade(self), item.key.clone());
        button.connect_clicked(move |_| {
            if let Some(d) = d.upgrade() {
                d.hide_label();
                d.activate(&key);
            }
        });
        for which in [2, 3] {
            let click = gtk::GestureClick::builder().button(which).build();
            let (d, key) = (Rc::downgrade(self), item.key.clone());
            click.connect_pressed(move |g, _, _, _| {
                let (Some(d), Some(b)) = (d.upgrade(), g.widget().and_downcast::<gtk::Button>()) else { return };
                let Some(item) = d.item(&key) else { return };
                d.hide_label();
                match which {
                    2 => launch(&item),
                    _ => d.menu(&b, &item),
                }
            });
            button.add_controller(click);
        }
        // The app's name above its icon, like GNOME's dash (a tooltip would cover the icon).
        let hover = gtk::EventControllerMotion::new();
        let (d, name) = (Rc::downgrade(self), item.name());
        hover.connect_enter(move |m, _, _| {
            let (Some(d), Some(b)) = (d.upgrade(), m.widget()) else { return };
            d.show_label(&b, &name);
        });
        let d = Rc::downgrade(self);
        hover.connect_leave(move |_| {
            if let Some(d) = d.upgrade() {
                d.hide_label();
            }
        });
        button.add_controller(hover);
        if item.app.is_some() {
            self.drag(&button, &image, &item.key);
        }
        button
    }

    /// Drag an icon onto another one: pins move, and a running app dropped among them is pinned.
    fn drag(self: &Rc<Self>, button: &gtk::Button, image: &gtk::Image, key: &str) {
        let source = gtk::DragSource::builder().actions(gdk::DragAction::MOVE).build();
        let k = key.to_string();
        source.connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&k.to_value())));
        let (d, image) = (Rc::downgrade(self), image.clone());
        source.connect_drag_begin(move |s, _| {
            let half = image.pixel_size() / 2;
            s.set_icon(Some(&gtk::WidgetPaintable::new(Some(&image))), half, half);
            if let Some(d) = d.upgrade() {
                d.hide_label();
                d.busy.set(true);
            }
        });
        let d = Rc::downgrade(self);
        source.connect_drag_end(move |_, _, _| {
            // Once the drag is over: the redraw removes its icon.
            let d = d.clone();
            glib::idle_add_local_once(move || d.upgrade().iter().for_each(Dock::free));
        });
        button.add_controller(source);
        let target = gtk::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
        let (d, key) = (Rc::downgrade(self), key.to_string());
        target.connect_drop(move |t, value, x, _| {
            let (Some(d), Ok(dragged)) = (d.upgrade(), value.get::<String>()) else { return false };
            if dragged == key {
                return false;
            }
            let after = t.widget().is_some_and(|w| x > f64::from(w.width()) / 2.0);
            d.pins.set(apps::move_pin(&d.pins.list.get(), &dragged, &key, after));
            true
        });
        button.add_controller(target);
    }

    fn show_label(&self, button: &gtk::Widget, name: &str) {
        self.hide_label();
        let label = gtk::Label::new(Some(name));
        let popover = gtk::Popover::builder()
            .child(&label)
            .position(gtk::PositionType::Top)
            .has_arrow(false)
            .autohide(false)
            .can_target(false)
            .css_classes(["dock-label"])
            .build();
        popover.set_offset(0, -6);
        popover.set_parent(button);
        popover.popup();
        self.label.replace(Some(popover));
    }

    fn hide_label(&self) {
        if let Some(p) = self.label.take() {
            p.popdown();
            p.unparent();
        }
    }

    fn item(&self, key: &str) -> Option<Item> {
        self.items.borrow().iter().find(|i| i.key == key).cloned()
    }

    /// A click: the app's next window, or the app when it has none.
    fn activate(&self, key: &str) {
        let Some(item) = self.item(key) else { return };
        match apps::next_window(&item.windows) {
            Some(w) => self.shell.niri.action(Action::FocusWindow { id: w.id }),
            None => launch(&item),
        }
    }

    /// The right-click menu, like GNOME's: the app's windows, New Window and the
    /// app's own actions, pin or unpin, then Quit.
    fn menu(self: &Rc<Self>, button: &gtk::Button, item: &Item) {
        let group = gio::SimpleActionGroup::new();
        let add = |name: &str, run: MenuAction, param: Option<&glib::VariantTy>| {
            let action = gio::SimpleAction::new(name, param);
            action.connect_activate(move |_, v| run(v));
            group.add_action(&action);
        };
        let model = gio::Menu::new();
        let section = |items: &[(String, String)]| {
            let s = gio::Menu::new();
            for (label, action) in items {
                s.append(Some(label), Some(action));
            }
            model.append_section(None, &s);
        };
        let windows: Vec<(String, String)> = item
            .windows
            .iter()
            .map(|w| {
                let title = w.title.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| item.name());
                (title, format!("dock.focus(uint64 {})", w.id))
            })
            .collect();
        let shell = self.shell.clone();
        add("focus", Box::new(move |v| {
            if let Some(id) = v.and_then(|v| v.get::<u64>()) {
                shell.niri.action(Action::FocusWindow { id });
            }
        }), Some(glib::VariantTy::UINT64));
        section(&windows);
        if let Some(app) = &item.app {
            let id = app.id().map(|s| s.to_string()).unwrap_or_default();
            let mut entries = vec![("New Window".to_string(), "dock.new".to_string())];
            let it = item.clone();
            add("new", Box::new(move |_| launch(&it)), None);
            // Many apps have their own "New Window" action: one is enough.
            let own = apps::actions(&id).into_iter().filter(|(name, _)| !name.eq_ignore_ascii_case("New Window"));
            for (i, (name, action)) in own.enumerate() {
                entries.push((name, format!("dock.action{i}")));
                add(&format!("action{i}"), Box::new(move |_| run(&action)), None);
            }
            section(&entries);
            let label = if item.pinned { "Unpin" } else { "Pin to Dock" };
            section(&[(label.to_string(), "dock.pin".to_string())]);
            let pins = self.pins.clone();
            add("pin", Box::new(move |_| pins.toggle(&id)), None);
        }
        if !item.windows.is_empty() {
            section(&[("Quit".to_string(), "dock.quit".to_string())]);
            let (shell, ids): (_, Vec<u64>) = (self.shell.clone(), item.windows.iter().map(|w: &Win| w.id).collect());
            add("quit", Box::new(move |_| ids.iter().for_each(|&id| shell.niri.action(Action::CloseWindow { id: Some(id) }))), None);
        }
        button.insert_action_group("dock", Some(&group));
        let popover = gtk::PopoverMenu::builder().menu_model(&model).position(gtk::PositionType::Top).has_arrow(false).build();
        // A small gap above the dock, like the name label's.
        popover.set_offset(0, -8);
        popover.set_parent(button);
        self.busy.set(true);
        let d = Rc::downgrade(self);
        popover.connect_closed(move |p| {
            // Unparent after the click that closed it is handled.
            let (p, d) = (p.clone(), d.clone());
            glib::idle_add_local_once(move || {
                p.unparent();
                d.upgrade().iter().for_each(Dock::free);
            });
        });
        popover.popup();
    }
}

/// What a menu entry does, with the entry's value (a window id).
type MenuAction = Box<dyn Fn(Option<&glib::Variant>)>;

fn run(app: &gio::AppInfo) {
    if nirikara_core::is_fake() {
        return eprintln!("fake mode: {} not launched", app.name());
    }
    nirikara_plugin::launch::app(app);
}

fn launch(item: &Item) {
    if nirikara_core::is_fake() {
        return eprintln!("fake mode: {} not launched", item.name());
    }
    if let Some(app) = &item.app {
        run(app);
    }
}

/// The dock's size while shown (it may be hidden now): icons plus their paddings (style.css).
fn dock_size(items: &[Item], icon_size: u32) -> (f64, f64) {
    (items.len() as f64 * (f64::from(icon_size) + 20.0), f64::from(icon_size) + 16.0)
}

fn prefs(p: &mut Prefs) {
    let d = p.config.dock.clone();
    autohide::rows(p, &d.hide, "the bottom edge", |c, mode| c.dock.hide = mode);
    let size = spin_row("Icon Size", 24.0, 64.0, 4.0, d.icon_size.into(), p.set(|c, v: f64| c.dock.icon_size = v as u32));
    size.set_subtitle("Pixels");
    p.row("shell", "Appearance", &size);
}

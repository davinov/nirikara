//! The dynamic island: one glass pane per monitor at the top center.
//! It is a `gtk::Stack` whose size animates between pages, so the glass pane
//! seems to grow from the clock into a popup or a panel. Volume, brightness and
//! short notices show in a small pane under it (the OSD).
//! The core pages are below; modules add the others (launcher, calendar…).

mod collapsed;
mod osd;
mod quick_settings;

use crate::widgets::fit::Fit;
use crate::layer;
use crate::module::Ctx;
use crate::shell::Shell;
use crate::{Observable, Scope, widgets};
use gtk::prelude::*;
use gtk::{gdk, glib};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::Duration;

pub const IDLE: &str = "idle";
pub const POPUP: &str = "popup";
pub const QUICK_SETTINGS: &str = "quick-settings";

/// Wraps `content` in a click zone of the collapsed island: a flat button, so a
/// click, Enter or Space toggles `page`, Tab reaches it (a plain box never takes
/// the focus), and it highlights on hover and while pressed. It hides with `content`.
pub fn zone(content: &impl IsA<gtk::Widget>, island: Weak<Island>, page: &'static str) -> gtk::Button {
    let button = gtk::Button::builder().child(content).focus_on_click(false).css_classes(["flat", "island-zone"]).build();
    content.bind_property("visible", &button, "visible").sync_create().build();
    // A screen reader reads the content's tooltip: an icon and a number alone say little.
    let b = button.downgrade();
    let tip = move |c: &gtk::Widget| {
        if let (Some(b), Some(t)) = (b.upgrade(), c.tooltip_text()) {
            crate::widgets::name(&b, &t);
        }
    };
    tip(content.upcast_ref());
    content.upcast_ref::<gtk::Widget>().connect_tooltip_text_notify(tip);
    button.connect_clicked(move |_| {
        if let Some(island) = island.upgrade() {
            island.toggle(page);
        }
    });
    button
}

/// The layer windows of an island on a real output.
pub struct Surface {
    pub window: gtk::Window,
    /// Invisible full-screen surface under an open panel: a click on it closes the panel.
    pub(crate) catcher: gtk::Window,
    /// The shade under a modal page: it dims the screen, and a click on it does nothing.
    pub(crate) shade: gtk::Window,
}

struct ModulePage {
    interactive: bool,
    modal: bool,
    on_show: Option<Box<dyn Fn()>>,
    on_hide: Option<Box<dyn Fn()>>,
}

pub struct Island {
    /// The island's glass pane, with the OSD pane under it. A layer window holds
    /// it, or the gallery.
    pub root: gtk::Widget,
    /// The glass pane in its ears (see `layer::with_ears`).
    ears: gtk::Widget,
    /// Shows the OSD pane under the island.
    osd_reveal: gtk::Revealer,
    /// The OSD pane in its ears: attached, it hangs from the island.
    osd_ears: gtk::Widget,
    /// `None` when the island is embedded (gallery).
    pub surface: Option<Surface>,
    me: Weak<Island>,
    shell: Weak<Shell>,
    /// Another screen shows a modal page: this screen is dimmed too.
    dimmed: Cell<bool>,
    /// The keyboard came with Ctrl+Alt+Tab: it stays when a page closes.
    keyboard: Cell<bool>,
    /// It shows something (a page, a popup, the OSD): it goes above fullscreen windows.
    pub busy: Rc<Observable<bool>>,
    /// Shown over a fullscreen window: on the overlay layer.
    raised: Cell<bool>,
    stack: gtk::Stack,
    page: RefCell<String>,
    /// Bumped on every page change, so an old auto-collapse timer does nothing.
    generation: Cell<u64>,
    /// Bumped on every `show_popup`, so a caller only changes the popup it showed.
    popup_id: Cell<u64>,
    osd: Rc<osd::Osd>,
    popup: gtk::Box,
    connector: Option<String>,
    /// The parts the modules fill: rebuilt in place when a module starts or stops.
    quick: RefCell<gtk::Stack>,
    pages: RefCell<HashMap<&'static str, ModulePage>>,
    /// The filled parts' subscriptions end with it.
    content: RefCell<Rc<Scope>>,
}

impl Island {
    /// An island on `monitor`, in its own layer window.
    pub fn new(shell: &Rc<Shell>, monitor: &gdk::Monitor) -> Rc<Self> {
        let attached = shell.config.get().appearance.attached;
        let window = layer::window(&shell.app, monitor, &[Edge::Top], attached);
        window.set_exclusive_zone(layer::GLASS_HEIGHT);

        let catcher = catcher_window(shell, monitor, layer::CATCHER_NAMESPACE);
        let shade = catcher_window(shell, monitor, layer::MODAL_NAMESPACE);
        shade.add_css_class("modal");

        let connector = monitor.connector().map(|c| c.to_string());
        let surface = Surface { window: window.clone(), catcher: catcher.clone(), shade: shade.clone() };
        let this = Self::build(shell, Some(surface), connector);
        // Like `frame` in `build`: the surface grows one frame after the OSD pane.
        let fit = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::External)
            .vscrollbar_policy(gtk::PolicyType::External)
            .propagate_natural_width(true)
            .propagate_natural_height(true)
            // Only a wrapper: Ctrl+Alt+Tab focuses the island's first item, not it.
            .focusable(false)
            .child(&this.root)
            .build();
        window.set_child(Some(&fit));
        // Attached or floating: the margins move, and CSS animates the corners.
        let mover = layer::margin_mover(&window, &[Edge::Top]);
        let weak = this.me.clone();
        shell.config.subscribe(move |c| {
            mover(c.appearance.attached);
            if let Some(this) = weak.upgrade() {
                this.set_attached(c.appearance.attached);
            }
        });

        // Capture phase: the launcher's search entry would eat Escape otherwise.
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        let weak = this.me.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape
                && let Some(this) = weak.upgrade()
            {
                // Escape closes the page, then gives the keyboard back to the windows.
                match (this.is(IDLE), this.shell.upgrade()) {
                    (true, Some(shell)) => shell.release_focus(),
                    _ => this.collapse(),
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        window.add_controller(keys);

        let click = gtk::GestureClick::new();
        let weak = this.me.clone();
        click.connect_pressed(move |_, _, _, _| {
            if let Some(this) = weak.upgrade() {
                this.collapse();
            }
        });
        catcher.child().expect("catcher area").add_controller(click);
        this
    }

    /// Squares the top corners, for an island that touches the top edge.
    pub fn set_attached(&self, attached: bool) {
        layer::set_attached(&self.ears, layer::Side::Top, attached);
        layer::set_attached(&self.osd_ears, layer::Side::Top, attached);
    }

    /// An island with no window: put [`Island::root`] in any container.
    pub fn embedded(shell: &Rc<Shell>) -> Rc<Self> {
        Self::build(shell, None, None)
    }

    fn build(shell: &Rc<Shell>, surface: Option<Surface>, connector: Option<String>) -> Rc<Self> {
        let stack = gtk::Stack::builder()
            .css_classes(["glass", "island"])
            .hhomogeneous(false)
            .vhomogeneous(false)
            .interpolate_size(true)
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(150)
            .build();
        // The surface takes its new size one frame after the content asks
        // for it. Wrapping in a scrolled window (no scrollbars) lets GTK
        // allocate less than the minimum for that frame without warnings.
        let frame = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::External)
            .vscrollbar_policy(gtk::PolicyType::External)
            .propagate_natural_width(true)
            .propagate_natural_height(true)
            .focusable(false)
            .child(&stack)
            .build();

        let popup = gtk::Box::builder().width_request(380).css_classes(["island-page", "panel"]).build();
        stack.add_named(&Fit::new(&popup), Some(POPUP));
        // Volume, brightness and notices show in their own glass pane under the island,
        // so the island keeps its content (and the pointer its target).
        let osd = osd::Osd::new();
        let osd_ears = layer::with_ears(&osd.root, layer::Side::Top);
        osd_ears.add_css_class("osd-ears");
        let osd_reveal = gtk::Revealer::builder()
            .child(&osd_ears)
            .transition_type(gtk::RevealerTransitionType::SlideDown)
            .transition_duration(150)
            .halign(gtk::Align::Center)
            .build();
        let ears = layer::with_ears(&frame, layer::Side::Top);
        let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        root.append(&ears);
        root.append(&osd_reveal);
        let this = Rc::new_cyclic(|me: &Weak<Island>| Island {
            root: root.upcast(),
            ears,
            osd_reveal,
            osd_ears,
            surface,
            me: me.clone(),
            shell: Rc::downgrade(shell),
            dimmed: Cell::new(false),
            keyboard: Cell::new(false),
            busy: Observable::new(false),
            raised: Cell::new(false),
            stack: stack.clone(),
            page: RefCell::new(IDLE.into()),
            generation: Cell::new(0),
            popup_id: Cell::new(0),
            osd: osd.clone(),
            popup,
            connector,
            quick: RefCell::new(gtk::Stack::new()),
            pages: RefCell::default(),
            content: RefCell::new(Scope::new()),
        });
        let weak = this.me.clone();
        osd.connect_shown(move |shown| {
            let Some(this) = weak.upgrade() else { return };
            this.osd_reveal.set_reveal_child(shown);
            match shown {
                true => this.ears.add_css_class("osd-shown"),
                false => this.ears.remove_css_class("osd-shown"),
            }
            this.sync_busy();
        });
        this.fill(shell);
        this
    }

    /// Builds the parts the modules fill (the collapsed island, quick settings,
    /// the module pages) from the running modules. Called again when a module
    /// starts or stops: the island stays, only its content changes.
    pub(crate) fn fill(&self, shell: &Rc<Shell>) {
        self.collapse();
        let old: Vec<&'static str> = self.pages.borrow().keys().copied().collect();
        for name in old.into_iter().chain([IDLE, QUICK_SETTINGS]) {
            if let Some(child) = self.stack.child_by_name(name) {
                self.stack.remove(&child);
            }
        }
        // Ends the old content's subscriptions.
        let scope = Scope::new();
        self.content.replace(scope.clone());
        scope.run(|| {
            let ctx = Ctx { shell: shell.clone(), island: self.me.clone(), connector: self.connector.clone() };
            let quick = quick_settings::build(&ctx);
            self.stack.add_named(&Fit::new(&collapsed::build(&ctx)), Some(IDLE));
            self.stack.add_named(&Fit::new(&quick), Some(QUICK_SETTINGS));
            self.quick.replace(quick);
            let mut pages = HashMap::new();
            for def in &shell.registry().pages {
                let page = (def.make)(&ctx);
                self.stack.add_named(&Fit::new(&page.widget), Some(def.name));
                let p = ModulePage {
                    interactive: def.interactive,
                    modal: def.modal,
                    on_show: page.on_show,
                    on_hide: page.on_hide,
                };
                pages.insert(def.name, p);
            }
            self.pages.replace(pages);
        });
        self.stack.set_visible_child_name(IDLE);
    }

    /// Pages the user works in: they take the keyboard and stay open.
    fn interactive(&self, page: &str) -> bool {
        page == QUICK_SETTINGS || self.pages.borrow().get(page).is_some_and(|p| p.interactive)
    }

    /// A modal page shows, here or on another screen.
    fn modal(&self) -> bool {
        self.dimmed.get() || self.pages.borrow().get(self.page.borrow().as_str()).is_some_and(|p| p.modal)
    }

    /// Dims this screen while another screen shows a modal page.
    fn set_dimmed(&self, on: bool) {
        self.dimmed.set(on);
        self.sync_surface();
    }

    /// Whether the island shows `page` now.
    pub fn is(&self, page: &str) -> bool {
        *self.page.borrow() == page
    }

    /// Shows a page by name. A page from a disabled module does nothing.
    pub fn show(&self, page: &str) {
        if self.stack.child_by_name(page).is_none() {
            return;
        }
        let old = self.page.borrow().clone();
        // A modal page stays until it closes: nothing else replaces it.
        let modal_shown = self.pages.borrow().get(old.as_str()).is_some_and(|p| p.modal);
        if modal_shown && page != old && page != IDLE {
            return;
        }
        self.generation.set(self.generation.get() + 1);
        self.page.replace(page.into());
        if page == QUICK_SETTINGS {
            self.quick.borrow().set_visible_child_name("main");
        }
        self.stack.set_visible_child_name(page);
        // A second, higher opacity while it shows something: easier to read.
        // The OSD pane takes the island's opacity.
        for w in [&self.ears, &self.osd_ears] {
            match page == IDLE {
                true => w.remove_css_class("island-open"),
                false => w.add_css_class("island-open"),
            }
        }
        self.sync_busy();
        if self.interactive(page) {
            focus_first(&self.stack);
        }
        let modal = self.pages.borrow().get(page).is_some_and(|p| p.modal);
        if modal != modal_shown
            && let Some(shell) = self.shell.upgrade()
        {
            for other in shell.islands().iter().filter(|i| !std::ptr::eq(i.as_ref(), self)) {
                other.set_dimmed(modal);
            }
        }
        if old != page
            && let Some(f) = self.pages.borrow().get(old.as_str()).and_then(|p| p.on_hide.as_ref())
        {
            f();
        }
        if let Some(f) = self.pages.borrow().get(page).and_then(|p| p.on_show.as_ref()) {
            f();
        }
    }

    /// The layer, keyboard and catcher for the page shown.
    fn sync_surface(&self) {
        let Some(s) = &self.surface else { return };
        let page = self.page.borrow().clone();
        if self.interactive(&page) {
            // Above fullscreen windows and the catchers, and owner of the keyboard.
            s.window.set_layer(Layer::Overlay);
            s.window.set_keyboard_mode(KeyboardMode::Exclusive);
        } else {
            // A popup takes the keyboard only on a click: for its reply field.
            let mode = match self.keyboard.get() {
                true => KeyboardMode::Exclusive,
                false if page == POPUP => KeyboardMode::OnDemand,
                false => KeyboardMode::None,
            };
            s.window.set_keyboard_mode(mode);
            // A fullscreen window covers the top layer: the OSD and popups go above it.
            let over = self.raised.get() || self.busy.get();
            s.window.set_layer(if over { Layer::Overlay } else { Layer::Top });
        }
        let modal = self.modal();
        set_catcher(&s.shade, modal);
        set_catcher(&s.catcher, !modal && self.interactive(&page));
    }

    fn sync_busy(&self) {
        self.busy.update(!self.is(IDLE) || self.osd.shown());
        self.sync_surface();
    }

    /// Puts the island above fullscreen windows, or back.
    pub fn set_raised(&self, on: bool) {
        if self.raised.replace(on) != on {
            self.sync_surface();
        }
    }

    /// Takes or gives back the keyboard while the island is collapsed.
    pub fn set_keyboard(&self, on: bool) {
        self.keyboard.set(on);
        self.sync_surface();
    }

    /// Opens a quick settings sub-page (`"main"` goes back).
    pub fn open_quick(&self, name: &str) {
        if !self.is(QUICK_SETTINGS) {
            self.show(QUICK_SETTINGS);
        }
        self.quick.borrow().set_visible_child_name(name);
        focus_first(&self.quick.borrow());
    }

    pub fn collapse(&self) {
        self.show(IDLE);
    }

    pub fn toggle(&self, page: &str) {
        if self.is(page) {
            self.collapse();
        } else {
            self.show(page);
        }
    }

    /// Collapses after `ms`, unless the page changed in the meantime.
    fn collapse_later(&self, ms: u32) {
        let generation = self.generation.get();
        let weak = self.me.clone();
        glib::timeout_add_local_once(Duration::from_millis(ms.into()), move || {
            let Some(this) = weak.upgrade().filter(|t| t.generation.get() == generation) else { return };
            // The user types a reply: wait.
            match this.replying() {
                true => this.collapse_later(ms),
                false => this.collapse(),
            }
        });
    }

    /// The user types in the popup's reply field.
    fn replying(&self) -> bool {
        self.is(POPUP)
            && self.surface.as_ref().is_some_and(|s| s.window.is_active())
            && self.popup.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN)
    }

    /// Volume or brightness feedback, in the pane under the island, for 1.5 s.
    /// Not while a panel is open: its own slider shows the change.
    pub fn flash_osd(&self, icon: &str, level: f64) {
        if self.interactive(&self.page.borrow()) {
            return;
        }
        self.osd.flash(osd::LEVEL, icon, osd::Content::Level(level), 1500);
    }

    /// A short notice, in the pane under the island, for 3 s. `key` names it:
    /// a notice with the same key replaces it, others show in a row below.
    pub fn flash_notice(&self, key: &str, icon: &str, text: &str) {
        self.osd.flash(key, icon, osd::Content::Text(text), 3000);
    }

    /// Shows `content` (a notification) for a while.
    /// `timeout_ms` 0 keeps it until the user acts on it. Never covers a panel,
    /// nor a popup the user types a reply in: the new one stays in the list.
    /// Returns the popup's id, or `None` when it does not show.
    pub fn show_popup(&self, content: &impl IsA<gtk::Widget>, timeout_ms: u32) -> Option<u64> {
        let page = self.page.borrow().clone();
        if self.interactive(&page) || self.replying() {
            return None;
        }
        widgets::clear(&self.popup);
        self.popup.append(content);
        self.show(POPUP);
        if timeout_ms > 0 {
            self.collapse_later(timeout_ms);
        }
        self.popup_id.set(self.popup_id.get() + 1);
        Some(self.popup_id.get())
    }

    /// The popup `id` (from `show_popup`) is still on screen.
    pub fn shows_popup(&self, id: u64) -> bool {
        self.is(POPUP) && self.popup_id.get() == id
    }

    /// Puts `content` in place of the popup `id`, and keeps its timeout.
    /// Does nothing when another popup, or none, shows.
    pub fn update_popup(&self, id: u64, content: &impl IsA<gtk::Widget>) {
        if self.shows_popup(id) && !self.replying() {
            widgets::clear(&self.popup);
            self.popup.append(content);
        }
    }

    /// Collapses the island if it shows `page`.
    pub fn close(&self, page: &str) {
        if self.is(page) {
            self.collapse();
        }
    }

    pub fn hide_popup(&self) {
        if self.is(POPUP) {
            self.collapse();
        }
    }
}

/// Moves the keyboard focus to the first item of the stack's shown page. The
/// old page may still show during the transition, so this starts from the new one.
fn focus_first(stack: &gtk::Stack) {
    let (Some(page), Some(root)) = (stack.visible_child(), stack.root()) else { return };
    root.set_focus(None::<&gtk::Widget>);
    page.child_focus(gtk::DirectionType::TabForward);
}

/// A catcher: always mapped, and mapped before the island (see `Shell`), so it
/// stays under the island on the overlay layer. Idle, it is 1x1 and invisible on
/// the background layer: no cost over a fullscreen window.
fn catcher_window(shell: &Shell, monitor: &gdk::Monitor, namespace: &str) -> gtk::Window {
    let w = layer::window(&shell.app, monitor, &[], false);
    w.set_namespace(Some(namespace));
    // Resizable, so it takes the full output size niri gives it.
    w.set_resizable(true);
    w.set_default_size(1, 1);
    w.set_layer(Layer::Background);
    w.set_css_classes(&["shell", "catcher", "leaving"]);
    for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        w.set_margin(edge, 0);
    }
    // An empty window takes no clicks; a box that fills it does.
    w.set_child(Some(&gtk::Box::builder().hexpand(true).vexpand(true).build()));
    // Idle: the 1x1 dot in the middle of the screen takes no clicks.
    w.connect_realize(|w| {
        if let Some(surface) = w.surface() {
            surface.set_input_region(Some(&gtk::cairo::Region::create()));
        }
    });
    w
}

/// Shows or hides a catcher with a fade (style.css), so its shade does not change
/// the screen's light at once. While it fades out, clicks go through it to the windows.
fn set_catcher(catcher: &gtk::Window, show: bool) {
    let edges = [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right];
    if show {
        catcher.remove_css_class("leaving");
        // A new layer or size keeps the map order: still under the island.
        for edge in edges {
            catcher.set_anchor(edge, true);
        }
        catcher.set_layer(Layer::Overlay);
        if let Some(surface) = catcher.surface() {
            surface.set_input_region(None); // the whole window
        }
        return;
    }
    if catcher.has_css_class("leaving") {
        return;
    }
    catcher.add_css_class("leaving");
    if let Some(surface) = catcher.surface() {
        surface.set_input_region(Some(&gtk::cairo::Region::create()));
    }
    let c = catcher.downgrade();
    glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || {
        // Shown again meanwhile: "leaving" is gone, keep it.
        if let Some(c) = c.upgrade().filter(|c| c.has_css_class("leaving")) {
            for edge in edges {
                c.set_anchor(edge, false);
            }
            c.set_default_size(1, 1);
            c.set_layer(Layer::Background);
        }
    });
}

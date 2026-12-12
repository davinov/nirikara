//! The dynamic island: one pill per monitor at the top center.
//! It is a `gtk::Stack` whose size animates between pages, so the pill
//! seems to grow from the clock into an OSD, a popup or a panel.

mod idle;
mod osd;
mod popup;
mod status;

use crate::layer;
use crate::panels::{calendar, launcher::Launcher, power::Power, quick_settings::QuickSettings};
use crate::shell::Shell;
use gtk::prelude::*;
use gtk::{gdk, glib};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use niri_shell_services::notifications::Notification;
use std::cell::Cell;
use std::rc::{Rc, Weak};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Idle,
    Osd,
    Popup,
    QuickSettings,
    Calendar,
    Launcher,
    Power,
}

impl Page {
    fn name(self) -> &'static str {
        match self {
            Page::Idle => "idle",
            Page::Osd => "osd",
            Page::Popup => "popup",
            Page::QuickSettings => "quick-settings",
            Page::Calendar => "calendar",
            Page::Launcher => "launcher",
            Page::Power => "power",
        }
    }

    /// Pages the user works in: they take the keyboard and stay open.
    fn interactive(self) -> bool {
        !matches!(self, Page::Idle | Page::Osd | Page::Popup)
    }
}

/// The layer windows of an island on a real output.
pub struct Surface {
    pub window: gtk::Window,
    /// Invisible full-screen surface under an open panel: a click on it closes the panel.
    pub(crate) catcher: gtk::Window,
}

pub struct Island {
    /// The pill content. A layer window holds it, or the gallery.
    pub root: gtk::Widget,
    /// `None` when the island is embedded (gallery).
    pub surface: Option<Surface>,
    me: Weak<Island>,
    stack: gtk::Stack,
    page: Cell<Page>,
    /// Bumped on every page change, so an old auto-collapse timer does nothing.
    generation: Cell<u64>,
    osd: osd::Osd,
    popup: popup::Popup,
    quick_settings: Rc<QuickSettings>,
    launcher: Rc<Launcher>,
    power: Rc<Power>,
}

impl Island {
    /// An island on `monitor`, in its own layer window.
    pub fn new(shell: &Rc<Shell>, monitor: &gdk::Monitor) -> Rc<Self> {
        let attached = shell.config.get().appearance.attached;
        let window = layer::window(&shell.app, monitor, &[Edge::Top], attached);
        window.set_exclusive_zone(layer::PILL_HEIGHT);

        let catcher = layer::window(&shell.app, monitor, &[Edge::Top, Edge::Bottom, Edge::Left, Edge::Right], false);
        catcher.set_namespace(Some(layer::CATCHER_NAMESPACE));
        // Resizable, so it takes the full output size niri gives it.
        catcher.set_resizable(true);
        catcher.add_css_class("catcher");
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            catcher.set_margin(edge, 0);
        }

        let this = Self::build(shell, Some(Surface { window: window.clone(), catcher: catcher.clone() }));
        window.set_child(Some(&this.root));
        this.set_attached(attached);

        // Capture phase: the launcher's search entry would eat Escape otherwise.
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        let weak = this.me.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape
                && let Some(this) = weak.upgrade()
            {
                this.collapse();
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
        // An empty window takes no clicks; a box that fills it does.
        let area = gtk::Box::builder().hexpand(true).vexpand(true).build();
        area.add_controller(click);
        catcher.set_child(Some(&area));
        this
    }

    /// Squares the top corners, for an island that touches the top edge.
    pub fn set_attached(&self, attached: bool) {
        layer::set_attached(&self.root, layer::Side::Top, attached);
    }

    /// An island with no window: put [`Island::root`] in any container.
    pub fn embedded(shell: &Rc<Shell>) -> Rc<Self> {
        Self::build(shell, None)
    }

    fn build(shell: &Rc<Shell>, surface: Option<Surface>) -> Rc<Self> {
        let stack = gtk::Stack::builder()
            .css_classes(["pill", "island"])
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
            .child(&stack)
            .build();

        let this = Rc::new_cyclic(|me: &Weak<Island>| {
            let osd = osd::Osd::new();
            let popup = popup::Popup::new(shell.services.notifications.clone());
            let quick_settings = QuickSettings::new(shell, me.clone());
            let launcher = Launcher::new(me.clone());
            let power = Power::new(shell, me.clone());
            stack.add_named(&idle::build(shell, me.clone()), Some(Page::Idle.name()));
            stack.add_named(&osd.root, Some(Page::Osd.name()));
            stack.add_named(&popup.root, Some(Page::Popup.name()));
            stack.add_named(&quick_settings.root, Some(Page::QuickSettings.name()));
            stack.add_named(&calendar::build(shell), Some(Page::Calendar.name()));
            stack.add_named(&launcher.root, Some(Page::Launcher.name()));
            stack.add_named(&power.root, Some(Page::Power.name()));
            Island {
                root: layer::with_ears(&frame, layer::Side::Top),
                surface,
                me: me.clone(),
                stack: stack.clone(),
                page: Cell::new(Page::Idle),
                generation: Cell::new(0),
                osd,
                popup,
                quick_settings,
                launcher,
                power,
            }
        });
        stack.set_visible_child_name(Page::Idle.name());
        this
    }

    pub fn show(&self, page: Page) {
        self.generation.set(self.generation.get() + 1);
        self.page.set(page);
        match page {
            Page::QuickSettings => self.quick_settings.reset(),
            Page::Launcher => self.launcher.reset(),
            Page::Power => self.power.reset(),
            _ => {}
        }
        self.stack.set_visible_child_name(page.name());
        if let Some(s) = &self.surface {
            if page.interactive() {
                // Above the catcher (top layer), and owner of the keyboard.
                s.window.set_layer(Layer::Overlay);
                s.window.set_keyboard_mode(KeyboardMode::Exclusive);
                s.catcher.set_visible(true);
            } else {
                s.catcher.set_visible(false);
                s.window.set_keyboard_mode(KeyboardMode::None);
                s.window.set_layer(Layer::Top);
            }
        }
        if page == Page::Launcher {
            self.launcher.focus();
        }
    }

    pub fn collapse(&self) {
        self.show(Page::Idle);
    }

    pub fn toggle(&self, page: Page) {
        if self.page.get() == page {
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
            if let Some(this) = weak.upgrade().filter(|t| t.generation.get() == generation) {
                this.collapse();
            }
        });
    }

    /// Volume or brightness feedback. Never covers a popup or a panel.
    pub fn flash_osd(&self, icon: &str, level: f64) {
        if !matches!(self.page.get(), Page::Idle | Page::Osd) {
            return;
        }
        self.osd.set(icon, level);
        self.show(Page::Osd);
        self.collapse_later(1500);
    }

    /// `timeout_ms` 0 keeps the popup until the user acts on it.
    pub fn show_popup(&self, n: &Notification, timeout_ms: u32) {
        if self.page.get().interactive() {
            return;
        }
        self.popup.set(n);
        self.show(Page::Popup);
        if timeout_ms > 0 {
            self.collapse_later(timeout_ms);
        }
    }

    pub fn hide_popup(&self) {
        if self.page.get() == Page::Popup {
            self.collapse();
        }
    }
}

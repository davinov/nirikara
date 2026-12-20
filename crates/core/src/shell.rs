//! The shell: one island per monitor, plus the modules' wings and windows.
//! It starts the modules and keeps the pieces they register.

use crate::appearance::Appearance;
use crate::fullscreen::Hider;
use crate::island::{self, Island};
use crate::module::{Ctx, Module, Registry};
use crate::niri::Niri;
use crate::style::Style;
use crate::{Observable, Scope, layer, widgets, wings};
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use nirikara_config::Config;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

struct Output {
    connector: Option<String>,
    /// `None` for the gallery's island.
    monitor: Option<gdk::Monitor>,
    island: Rc<Island>,
    /// Slides the panes away for fullscreen windows. `None` for the gallery's island.
    hider: Option<Rc<Hider>>,
    /// Each module's windows on this screen (wings, the background…).
    modules: Vec<ModuleWindows>,
    /// The shared wings of the top corners.
    corners: Vec<Corner>,
    /// The island's own subscriptions end with it.
    _scope: Rc<Scope>,
}

struct ModuleWindows {
    id: &'static str,
    windows: Vec<gtk::Window>,
    wings: Vec<(gtk::Window, layer::Edge)>,
    /// Their widgets' subscriptions end with it.
    _scope: Rc<Scope>,
}

/// A shared corner wing on one screen: its window, and the modules' items in it.
struct Corner {
    side: layer::Side,
    glass: gtk::Box,
    window: gtk::Window,
    /// The items' subscriptions end with it.
    content: Rc<Scope>,
}

impl Output {
    /// The wings on this screen, with the edge each slides out to.
    fn wings(&self) -> impl Iterator<Item = (&gtk::Window, layer::Edge)> {
        let modules = self.modules.iter().flat_map(|m| &m.wings).map(|(w, e)| (w, *e));
        modules.chain(self.corners.iter().map(|c| (&c.window, c.side.slide_edge())))
    }

    /// Tells the hider which wings this screen has now. The dock and the workspaces hide on their own.
    fn sync_hider(&self) {
        let Some(h) = &self.hider else { return };
        let modules = self.modules.iter().flat_map(|m| &m.wings).filter(|(_, e)| matches!(e, layer::Edge::Top | layer::Edge::Right));
        let corners = self.corners.iter().map(|c| (c.window.clone(), c.side.slide_edge()));
        h.set_panes(modules.cloned().chain(corners).collect());
    }

    fn destroy(self) {
        if let Some(h) = &self.hider {
            h.destroy();
        }
        if let Some(s) = &self.island.surface {
            s.window.destroy();
            s.catcher.destroy();
            s.shade.destroy();
        }
        for m in &self.modules {
            m.windows.iter().for_each(|w| w.destroy());
        }
        self.wings().for_each(|(w, _)| w.destroy());
    }
}

/// What [`Shell::apply_modules`] changed.
#[derive(Default)]
struct Change {
    stopped: Vec<&'static str>,
    started: Vec<&'static str>,
    /// A changed module has pieces inside the island.
    island: bool,
    /// A changed module has items in the corner wings.
    corners: bool,
}

/// A started module: what it registered, and the scope its service runs in.
/// Dropping it stops the module.
struct Running {
    id: &'static str,
    _scope: Rc<Scope>,
    reg: Registry,
}

/// The pieces that belong to no module, as a module that never stops.
const CORE: &str = "core";

pub struct Shell {
    pub app: adw::Application,
    pub config: Rc<Observable<Config>>,
    pub niri: Rc<Niri>,
    pub appearance: Rc<Appearance>,
    style: Style,
    modules: Vec<Module>,
    running: RefCell<Vec<Running>>,
    /// All running modules' pieces, in module order.
    registry: RefCell<Rc<Registry>>,
    /// The app actions made for island pages.
    actions: RefCell<Vec<&'static str>>,
    outputs: RefCell<Vec<Output>>,
    /// Which bar has the keyboard (Ctrl+Alt+Tab).
    focus: crate::focus::Focus,
    /// Until then, new windows play the login intro. A module turned on later does not.
    intro_until: Instant,
    /// The screens last announced, by connector, with their names. `None` before
    /// the first check, at start: the screens there at login get no notice.
    screens: RefCell<Option<BTreeMap<String, String>>>,
    /// Bumped on each monitor change, so only the last check runs.
    screens_check: Cell<u64>,
}

impl Shell {
    pub fn new(app: &adw::Application, modules: &[Module]) -> Rc<Self> {
        std::mem::forget(app.hold()); // keep running even with no monitor
        let this = Self::create(app, Config::load(), modules);
        this.watch_config_file();
        this.sync_actions();
        let disabled = RefCell::new(this.config.get().modules.disabled);
        let weak = Rc::downgrade(&this);
        this.config.subscribe(move |c| {
            if *disabled.borrow() != c.modules.disabled {
                disabled.replace(c.modules.disabled.clone());
                // Later: not in the middle of the config change that asked for it.
                let weak = weak.clone();
                glib::idle_add_local_once(move || {
                    if let Some(this) = weak.upgrade() {
                        let change = this.apply_modules();
                        this.sync_actions();
                        this.update_outputs(&change);
                    }
                });
            }
        });

        let monitors = gdk::Display::default().expect("a display").monitors();
        let weak = Rc::downgrade(&this);
        monitors.connect_items_changed(move |_, _, removed, _| {
            // Now, not later: gtk4-layer-shell unrealizes and maps again every layer
            // window that lost its screen, at each monitor change. After a suspend, a
            // burst of changes does that to half-torn windows, and GTK crashes.
            if removed > 0
                && let Some(this) = weak.upgrade()
            {
                this.drop_gone_outputs();
            }
            // Monitor details (connector) arrive a moment after the add.
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(this) = weak.upgrade() {
                    this.rebuild_outputs();
                }
            });
        });
        this.rebuild_outputs();
        // An activated item moved niri's focus (a dock app, a workspace dot): the
        // keyboard goes back to the windows.
        let weak = Rc::downgrade(&this);
        this.niri.state.subscribe(move |_| {
            if let Some(this) = weak.upgrade()
                && this.focus.moved(this.niri_focus())
            {
                this.release_focus();
            }
        });
        this
    }

    /// niri's focused window and workspace.
    fn niri_focus(&self) -> (Option<u64>, Option<u64>) {
        let s = self.niri.state.get();
        (s.windows.iter().find(|w| w.is_focused).map(|w| w.id), s.workspaces.iter().find(|w| w.is_focused).map(|w| w.id))
    }

    /// The bars of the focused screen, in keyboard order: the island, then the
    /// shown wings (left, top, right, bottom).
    fn focus_stops(&self) -> Vec<gtk::Window> {
        let focused = self.niri.state.get().focused_output;
        let outputs = self.outputs.borrow();
        let real = || outputs.iter().filter(|o| o.connector.is_some());
        let Some(o) = real().find(|o| o.connector == focused).or_else(|| real().next()) else { return Vec::new() };
        let order = [layer::Edge::Left, layer::Edge::Top, layer::Edge::Right, layer::Edge::Bottom];
        let mut wings: Vec<_> = o.wings().filter(|(w, _)| w.is_visible()).collect();
        wings.sort_by_key(|(_, e)| order.iter().position(|x| x == e));
        o.island.surface.iter().map(|s| s.window.clone()).chain(wings.into_iter().map(|(w, _)| w.clone())).collect()
    }

    /// When `w` is an island's window, the island sets its own keyboard mode.
    fn island_keyboard(&self, w: &gtk::Window, on: bool) -> bool {
        let island = self.islands().into_iter().find(|i| i.surface.as_ref().is_some_and(|s| &s.window == w));
        island.inspect(|i| i.set_keyboard(on)).is_some()
    }

    /// Gives the keyboard to the next bar of the focused screen (Ctrl+Alt+Tab).
    pub fn focus_next(&self) {
        self.focus.next(&self.focus_stops(), &|w, on| self.island_keyboard(w, on), self.niri_focus());
    }

    /// Gives the keyboard back to the windows.
    pub fn release_focus(&self) {
        self.focus.release(&|w, on| self.island_keyboard(w, on));
    }

    /// A shell with no windows and an in-memory config, for the gallery.
    /// Call [`crate::enable_fake`] first.
    pub fn headless(app: &adw::Application, modules: &[Module]) -> Rc<Self> {
        Self::create(app, Config::default(), modules)
    }

    fn create(app: &adw::Application, config: Config, modules: &[Module]) -> Rc<Self> {
        let config = Observable::new(config);
        let this = Rc::new(Self {
            app: app.clone(),
            niri: Niri::new(),
            appearance: Appearance::new(),
            config,
            style: Style::load(),
            modules: modules.to_vec(),
            running: RefCell::new(Vec::new()),
            registry: RefCell::default(),
            actions: RefCell::new(Vec::new()),
            outputs: RefCell::new(Vec::new()),
            focus: Default::default(),
            // Monitor details can arrive just after start and rebuild the windows:
            // they still play the intro.
            intro_until: Instant::now() + Duration::from_secs(2),
            screens: RefCell::new(None),
            screens_check: Cell::new(0),
        });
        let weak = Rc::downgrade(&this);
        this.config.subscribe(move |c| {
            if let Some(this) = weak.upgrade() {
                let a = &c.appearance;
                this.style.set_appearance(a.opacity, a.opacity_open, a.always_dark, a.glass_light, a.ears);
            }
        });
        let (scope, mut reg) = (Scope::new(), Registry::default());
        scope.run(|| this.register_core(&mut reg));
        this.running.borrow_mut().push(Running { id: CORE, _scope: scope, reg });
        this.apply_modules();
        this
    }

    /// Stops the modules the config turns off, and starts those it turns on.
    fn apply_modules(self: &Rc<Self>) -> Change {
        let disabled = self.config.get().modules.disabled;
        let on = |id: &str| id == CORE || !disabled.iter().any(|d| d == id);
        // Stop first: a module may own a D-Bus name that its next start needs.
        let stopped: Vec<Running> = {
            let mut running = self.running.borrow_mut();
            let (keep, stop) = running.drain(..).partition(|r| on(r.id));
            *running = keep;
            stop
        };
        let mut change = Change {
            stopped: stopped.iter().map(|r| r.id).collect(),
            island: stopped.iter().any(|r| r.reg.in_island()),
            corners: stopped.iter().any(|r| r.reg.in_corners()),
            ..Change::default()
        };
        // Dropping a scope stops what the module started; the rest frees itself.
        drop(stopped);
        for m in &self.modules {
            if !on(m.id) || self.running.borrow().iter().any(|r| r.id == m.id) {
                continue;
            }
            let (scope, mut reg) = (Scope::new(), Registry { module: m.id, ..Registry::default() });
            scope.run(|| {
                (m.start)(self, &mut reg);
                reg.css.iter().for_each(|css| self.style.add(css));
            });
            change.started.push(m.id);
            change.island |= reg.in_island();
            change.corners |= reg.in_corners();
            self.running.borrow_mut().push(Running { id: m.id, _scope: scope, reg });
        }
        let order = |id: &str| (id != CORE, self.modules.iter().position(|m| m.id == id));
        let mut running = self.running.borrow_mut();
        running.sort_by_key(|r| order(r.id));
        self.registry.replace(Rc::new(Registry::merge(running.iter().map(|r| &r.reg))));
        change
    }

    /// After a module change: only the changed modules' windows come and go, and
    /// the islands refill in place when needed. Nothing else is rebuilt.
    fn update_outputs(self: &Rc<Self>, change: &Change) {
        for o in self.outputs.borrow_mut().iter_mut() {
            let Some(monitor) = o.monitor.clone() else { continue };
            o.modules.retain(|m| {
                let stop = change.stopped.contains(&m.id);
                if stop {
                    // Leave with a short animation, then go.
                    m.windows.iter().for_each(|w| layer::fade(w, false, |w| w.destroy()));
                    for (w, edge) in &m.wings {
                        layer::slide_out(w, *edge, |w| w.destroy());
                    }
                }
                !stop
            });
            if change.island {
                o.island.fill(self);
            }
            let ctx = Ctx { shell: self.clone(), island: Rc::downgrade(&o.island), connector: o.connector.clone() };
            if change.corners {
                for c in &mut o.corners {
                    c.content = wings::fill(&ctx, c.side, &c.glass);
                }
            }
            for r in self.running.borrow().iter().filter(|r| change.started.contains(&r.id)) {
                let windows = self.module_windows(r, &ctx, &monitor, Some(&mut 0));
                // A window still clear fades itself in (the wallpaper waits for its image).
                windows.windows.iter().filter(|w| w.opacity() > 0.0).for_each(|w| layer::fade(w, true, |_| ()));
                o.modules.push(windows);
            }
            let order = |id: &str| self.modules.iter().position(|m| m.id == id);
            o.modules.sort_by_key(|m| order(m.id));
            o.sync_hider();
        }
    }

    /// One module's windows on one screen. `slide`: the wings slide in, after
    /// this delay in ms; it grows for each wing, to stagger them.
    fn module_windows(
        self: &Rc<Self>,
        r: &Running,
        ctx: &Ctx,
        monitor: &gdk::Monitor,
        mut slide: Option<&mut u32>,
    ) -> ModuleWindows {
        let scope = Scope::new();
        let (windows, wings) = scope.run(|| {
            let mut windows = Vec::new();
            for make in &r.reg.screen_windows {
                for w in make(monitor) {
                    w.present();
                    windows.push(w);
                }
            }
            let mut wings = Vec::new();
            for (side, make) in &r.reg.wings {
                let delay = slide.as_deref_mut().map(|d| std::mem::replace(d, *d + 100));
                wings.push((wings::window(ctx, monitor, *side, &make(ctx), delay), side.slide_edge()));
            }
            (windows, wings)
        });
        ModuleWindows { id: r.id, windows, wings, _scope: scope }
    }

    /// One app action per interactive page and per module action, for
    /// keybinds. Stopped modules lose theirs.
    fn sync_actions(self: &Rc<Self>) {
        let wanted = self.actions();
        for old in self.actions.borrow().iter().filter(|a| !wanted.contains(a)) {
            self.app.remove_action(old);
        }
        for &name in wanted.iter().filter(|n| !self.app.has_action(n)) {
            let action = gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                let Some(this) = weak.upgrade() else { return };
                let reg = this.registry();
                match reg.actions.iter().find(|a| a.0 == name) {
                    Some((_, run)) => run(),
                    None => this.toggle(name),
                }
            });
            self.app.add_action(&action);
        }
        self.actions.replace(wanted);
    }

    /// The pieces that belong to no module.
    fn register_core(self: &Rc<Self>, reg: &mut Registry) {
        let weak = Rc::downgrade(self);
        reg.action("focus-shell", move || {
            if let Some(this) = weak.upgrade() {
                this.focus_next();
            }
        });
        if crate::is_fake() {
            crate::auth::gallery(reg);
            let notice = |i: &Island, c: &str, text: &str| i.flash_notice(&format!("screen:{c}"), "video-display-symbolic", text);
            reg.gallery_story("Island: screen connected", move |i| notice(i, "DP-2", "DELL U2723QE connected"));
            // Two at once: each message gets its own row.
            reg.gallery_story("Island: screen notice and volume", move |i| {
                notice(i, "HDMI-A-1", "External display disconnected");
                i.flash_osd("audio-volume-medium-symbolic", 0.6);
            });
        }
        reg.quick_button(|ctx| {
            let ctx = ctx.clone();
            widgets::round_button("emblem-system-symbolic", "Settings", move || {
                ctx.shell.open_settings();
                ctx.collapse();
            })
            .upcast()
        });
    }

    /// New windows play the login intro: just after start, not when a module turns on later.
    pub fn intro(&self) -> bool {
        Instant::now() < self.intro_until
    }

    /// The pieces the running modules registered.
    pub fn registry(&self) -> Rc<Registry> {
        self.registry.borrow().clone()
    }

    /// Island pages that keybinds can open, and module actions.
    pub fn actions(&self) -> Vec<&'static str> {
        let reg = self.registry();
        // Modal pages open when their module asks, never from a keybind.
        let pages = reg.pages.iter().filter(|p| p.interactive && !p.modal).map(|p| p.name);
        std::iter::once(island::QUICK_SETTINGS).chain(pages).chain(reg.actions.iter().map(|a| a.0)).collect()
    }

    /// An island with no window. It gets OSDs and popups like a real one.
    pub fn embed_island(self: &Rc<Self>) -> Rc<Island> {
        let island = Island::embedded(self);
        let output = Output {
            connector: None,
            monitor: None,
            island: island.clone(),
            hider: None,
            modules: Vec::new(),
            corners: Vec::new(),
            _scope: Scope::new(),
        };
        self.outputs.borrow_mut().push(output);
        island
    }

    /// Builds the windows of new screens and drops those of gone ones. A screen
    /// that stays keeps its windows, so it does not blink.
    /// Destroys the windows of the screens that are gone.
    fn drop_gone_outputs(&self) {
        let monitors: Vec<gdk::Monitor> = gdk::Display::default().expect("a display").monitors().iter().flatten().collect();
        let gone: Vec<Output> = {
            let mut outputs = self.outputs.borrow_mut();
            let (kept, gone) = outputs.drain(..).partition(|o| o.monitor.as_ref().is_none_or(|m| monitors.contains(m)));
            *outputs = kept;
            gone
        };
        gone.into_iter().for_each(Output::destroy);
    }

    fn rebuild_outputs(self: &Rc<Self>) {
        let intro = self.intro();
        let attached = self.config.get().appearance.attached;
        let monitors: Vec<gdk::Monitor> = gdk::Display::default().expect("a display").monitors().iter().flatten().collect();
        let (mut kept, gone): (Vec<Output>, Vec<Output>) =
            self.outputs.take().into_iter().partition(|o| {
                // Built before its connector was known: build it again.
                o.monitor.as_ref().is_none_or(|m| monitors.contains(m) && m.connector().map(|c| c.to_string()) == o.connector)
            });
        gone.into_iter().for_each(Output::destroy);
        for monitor in monitors {
            // shortcut: a new screen's windows go at the end. Fine while no code depends on their order.
            if kept.iter().any(|o| o.monitor.as_ref() == Some(&monitor)) {
                continue;
            }
            let scope = Scope::new();
            let island = scope.run(|| Island::new(self, &monitor));
            kept.push(self.build_output(island, &monitor, intro, attached, scope));
        }
        self.outputs.replace(kept);
        self.check_screens_later();
    }

    /// Announces the screens that came or went, once the monitor list is calm for
    /// a second. After a suspend, screens go and come back in a burst: no notice then.
    fn check_screens_later(self: &Rc<Self>) {
        let check = self.screens_check.get() + 1;
        self.screens_check.set(check);
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_secs(1), move || {
            if let Some(this) = weak.upgrade().filter(|t| t.screens_check.get() == check) {
                this.check_screens();
            }
        });
    }

    fn check_screens(&self) {
        let monitors = gdk::Display::default().expect("a display").monitors();
        let now: BTreeMap<String, String> = monitors
            .iter::<gdk::Monitor>()
            .flatten()
            .filter_map(|m| {
                let c = m.connector()?.to_string();
                let name = crate::display::name(&c, m.model().as_deref());
                Some((c, name))
            })
            .collect();
        let Some(old) = self.screens.replace(Some(now.clone())) else { return };
        let came = now.iter().filter(|(c, _)| !old.contains_key(*c)).map(|(c, n)| (c, format!("{n} connected")));
        let went = old.iter().filter(|(c, _)| !now.contains_key(*c)).map(|(c, n)| (c, format!("{n} disconnected")));
        let notices: Vec<_> = came.chain(went).collect();
        // On every screen: the user may look at any of them, and the new one shows it is on.
        for o in self.outputs.borrow().iter().filter(|o| o.monitor.is_some()) {
            for (connector, text) in &notices {
                o.island.flash_notice(&format!("screen:{connector}"), "video-display-symbolic", text);
            }
        }
    }

    /// The module windows of one screen around its `island`, which `scope` holds.
    fn build_output(
        self: &Rc<Self>,
        island: Rc<Island>,
        monitor: &gdk::Monitor,
        intro: bool,
        attached: bool,
        scope: Rc<Scope>,
    ) -> Output {
        let connector = monitor.connector().map(|c| c.to_string());
        let hider = connector.clone().map(|c| scope.run(|| Hider::new(self, monitor, c, &island)));
        let ctx = Ctx { shell: self.clone(), island: Rc::downgrade(&island), connector: connector.clone() };
        // Login intro: the wings slide in after the wallpaper's fade.
        let mut delay = 700;
        let modules = self
            .running
            .borrow()
            .iter()
            .map(|r| self.module_windows(r, &ctx, monitor, intro.then_some(&mut delay)))
            .collect();
        let corners = wings::CORNERS
            .into_iter()
            .map(|side| {
                let glass = wings::glass();
                let content = wings::fill(&ctx, side, &glass);
                let slide = intro.then(|| {
                    delay += 100;
                    delay - 100
                });
                let window = scope.run(|| wings::window(&ctx, monitor, side, glass.upcast_ref(), slide));
                Corner { side, glass, window, content }
            })
            .collect();
        if let Some(s) = &island.surface {
            if intro {
                // After the wallpaper's fade, and once the start-up work is done.
                layer::slide_in(&s.window, layer::Edge::Top, attached, 600);
            }
            // Before the island: the catchers must stay under it.
            s.catcher.present();
            s.shade.present();
            s.window.present();
        }
        let output = Output { connector, monitor: Some(monitor.clone()), island, hider, modules, corners, _scope: scope };
        output.sync_hider();
        output
    }

    /// The island on the output niri has focused.
    pub fn focused_island(&self) -> Option<Rc<Island>> {
        let focused = self.niri.state.get().focused_output;
        let outputs = self.outputs.borrow();
        outputs
            .iter()
            .find(|o| o.connector.is_some() && o.connector == focused)
            .or(outputs.first())
            .map(|o| o.island.clone())
    }

    pub fn toggle(&self, page: &str) {
        if let Some(island) = self.focused_island() {
            island.toggle(page);
        }
    }

    pub fn islands(&self) -> Vec<Rc<Island>> {
        self.outputs.borrow().iter().map(|o| o.island.clone()).collect()
    }

    /// Whether the panes on `connector` hide for a fullscreen window there: the
    /// Appearance option is on and one is in view.
    pub fn hides_for_fullscreen(&self, connector: &str) -> bool {
        self.config.get().appearance.fullscreen_reveal
            && layer::screen_size(connector).is_some_and(|size| self.niri.state.get().fullscreen(connector, size))
    }

    /// Volume or brightness feedback on the focused island.
    pub fn flash_osd(&self, icon: &str, level: f64) {
        if let Some(i) = self.focused_island() {
            i.flash_osd(icon, level);
        }
    }

    /// A short notice on the focused island. See `Island::flash_notice`.
    pub fn flash_notice(&self, key: &str, icon: &str, text: &str) {
        if let Some(i) = self.focused_island() {
            i.flash_notice(key, icon, text);
        }
    }

    /// Changes the config and saves it. The file monitor then reloads it.
    pub fn edit_config(&self, f: impl FnOnce(&mut Config)) {
        let mut c = self.config.get();
        f(&mut c);
        if crate::is_fake() {
            // Gallery: keep the change in memory only.
        } else if let Err(e) = c.save() {
            eprintln!("config: cannot save: {e}");
        }
        self.config.update(c);
    }

    fn watch_config_file(&self) {
        let path = Config::path();
        // inotify needs the folder to exist to see the file appear.
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let file = gio::File::for_path(path);
        match file.monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) {
            Ok(monitor) => {
                let config = self.config.clone();
                monitor.connect_changed(move |_, _, _, _| config.update(Config::load()));
                std::mem::forget(monitor); // lives as long as the shell
            }
            Err(e) => eprintln!("config: cannot watch file: {e}"),
        }
    }

    pub fn style(&self) -> &Style {
        &self.style
    }

    pub fn open_settings(&self) {
        self.open_settings_at(None);
    }

    /// Opens the settings app, on a module's page if given.
    pub fn open_settings_at(&self, module: Option<&str>) {
        if crate::is_fake() {
            return eprintln!("fake mode: settings app not opened");
        }
        nirikara_plugin::launch::settings(module);
    }
}

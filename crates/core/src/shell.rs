//! The shell: one island per monitor, plus the modules' wings and windows.
//! It starts the modules and keeps the pieces they register.

use crate::appearance::Appearance;
use crate::island::{self, Island};
use crate::module::{Ctx, Module, Registry};
use crate::niri::Niri;
use crate::style::Style;
use crate::{Observable, layer, widgets, wings};
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use niri_shell_config::Config;
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Set on the process that [`restart`] starts.
const RESTARTED: &str = "NIRI_GTK_SHELL_RESTARTED";

/// Runs this binary again, in the same process.
fn restart(app: &adw::Application) {
    eprintln!("modules changed: restarting");
    use std::os::unix::process::CommandExt;
    // Close the bus connection first, so the new process gets the names
    // (dev.nirigtk.Shell, org.freedesktop.Notifications) without a race.
    if let Some(bus) = app.dbus_connection() {
        let _ = bus.close_sync(gio::Cancellable::NONE);
    }
    match std::env::current_exe() {
        // The new process skips the login intro.
        Ok(exe) => eprintln!("restart: {}", std::process::Command::new(exe).env(RESTARTED, "1").exec()),
        Err(e) => eprintln!("restart: {e}"),
    }
}

struct Output {
    connector: Option<String>,
    island: Rc<Island>,
    windows: Vec<gtk::Window>,
}

pub struct Shell {
    pub app: adw::Application,
    pub config: Rc<Observable<Config>>,
    pub niri: Rc<Niri>,
    pub appearance: Rc<Appearance>,
    style: Style,
    registry: OnceCell<Registry>,
    outputs: RefCell<Vec<Output>>,
    /// Until then, new windows play the login intro. `None` after a restart.
    intro_until: Option<Instant>,
}

impl Shell {
    pub fn new(app: &adw::Application, modules: &[Module]) -> Rc<Self> {
        std::mem::forget(app.hold()); // keep running even with no monitor
        let this = Self::create(app, Config::load(), modules);
        this.watch_config_file();
        let disabled = RefCell::new(this.config.get().modules.disabled);
        let app = app.clone();
        this.config.subscribe(move |c| {
            // A module starts its service once, so turning one on or off needs a restart.
            if *disabled.borrow() != c.modules.disabled {
                disabled.replace(c.modules.disabled.clone());
                restart(&app);
            }
        });

        let monitors = gdk::Display::default().expect("a display").monitors();
        let weak = Rc::downgrade(&this);
        monitors.connect_items_changed(move |_, _, _, _| {
            // Monitor details (connector) arrive a moment after the add.
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(this) = weak.upgrade() {
                    this.rebuild_outputs();
                }
            });
        });
        this.rebuild_outputs();
        this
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
            registry: OnceCell::new(),
            outputs: RefCell::new(Vec::new()),
            // Monitor details can arrive just after start and rebuild the windows:
            // they still play the intro.
            intro_until: std::env::var_os(RESTARTED).is_none().then(|| Instant::now() + Duration::from_secs(2)),
        });
        let weak = Rc::downgrade(&this);
        this.config.subscribe(move |c| {
            if let Some(this) = weak.upgrade() {
                this.style.set_opacity(c.appearance.opacity, c.appearance.opacity_open);
            }
        });
        let mut reg = Registry::default();
        this.register_core(&mut reg);
        let disabled = this.config.get().modules.disabled;
        for m in modules.iter().filter(|m| !disabled.iter().any(|d| d == m.id)) {
            (m.start)(&this, &mut reg);
        }
        reg.css.iter().for_each(|css| this.style.add(css));
        let _ = this.registry.set(reg);
        this
    }

    /// The pieces that belong to no module.
    fn register_core(self: &Rc<Self>, reg: &mut Registry) {
        reg.quick_button(|ctx| {
            let ctx = ctx.clone();
            widgets::round_button("emblem-system-symbolic", "Settings", move || {
                ctx.shell.open_settings();
                ctx.collapse();
            })
            .upcast()
        });
    }

    /// New windows play the login intro: just after start, not after a restart.
    pub fn intro(&self) -> bool {
        self.intro_until.is_some_and(|t| Instant::now() < t)
    }

    /// The pieces the modules registered.
    pub fn registry(&self) -> &Registry {
        self.registry.get().expect("the modules have started")
    }

    /// Island pages that keybinds can open.
    pub fn actions(&self) -> Vec<&'static str> {
        let pages = self.registry().pages.iter().filter(|p| p.interactive).map(|p| p.name);
        std::iter::once(island::QUICK_SETTINGS).chain(pages).collect()
    }

    /// An island with no window. It gets OSDs and popups like a real one.
    pub fn embed_island(self: &Rc<Self>) -> Rc<Island> {
        let island = Island::embedded(self);
        self.outputs.borrow_mut().push(Output { connector: None, island: island.clone(), windows: Vec::new() });
        island
    }

    fn rebuild_outputs(self: &Rc<Self>) {
        for old in self.outputs.take() {
            if let Some(s) = &old.island.surface {
                s.window.destroy();
                s.catcher.destroy();
            }
            old.windows.iter().for_each(|w| w.destroy());
        }
        let reg = self.registry();
        let intro = self.intro();
        let attached = self.config.get().appearance.attached;
        let monitors = gdk::Display::default().expect("a display").monitors();
        let mut outputs = Vec::new();
        for monitor in monitors.iter::<gdk::Monitor>().flatten() {
            let connector = monitor.connector().map(|c| c.to_string());
            let island = Island::new(self, &monitor);
            let ctx = Ctx { shell: self.clone(), island: Rc::downgrade(&island), connector: connector.clone() };
            let mut windows = Vec::new();
            for make in &reg.screen_windows {
                for w in make(&monitor) {
                    w.present();
                    windows.push(w);
                }
            }
            for (k, (side, make)) in reg.wings.iter().enumerate() {
                let w = wings::window(&ctx, &monitor, *side, &make(&ctx));
                if intro {
                    let edge = match side {
                        layer::Side::Top => layer::Edge::Top,
                        layer::Side::Left => layer::Edge::Left,
                        layer::Side::TopRight => layer::Edge::Right,
                    };
                    layer::slide_in(&w, edge, attached, 700 + 100 * k as u32);
                }
                windows.push(w);
            }
            if let Some(s) = &island.surface {
                if intro {
                    // After the wallpaper's fade, and once the start-up work is done.
                    layer::slide_in(&s.window, layer::Edge::Top, attached, 600);
                }
                s.window.present();
            }
            outputs.push(Output { connector, island, windows });
        }
        self.outputs.replace(outputs);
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

    /// Volume or brightness feedback on the focused island.
    pub fn flash_osd(&self, icon: &str, level: f64) {
        if let Some(i) = self.focused_island() {
            i.flash_osd(icon, level);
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
        if crate::is_fake() {
            return eprintln!("fake mode: settings app not opened");
        }
        // Prefer the settings binary built next to this one.
        let sibling = std::env::current_exe().ok().map(|p| p.with_file_name("niri-gtk-shell-settings"));
        let cmd = match sibling.filter(|p| p.exists()) {
            Some(p) => glib::shell_quote(p).to_string_lossy().to_string(),
            None => "niri-gtk-shell-settings".to_string(),
        };
        if let Err(e) = glib::spawn_command_line_async(&cmd) {
            eprintln!("settings: {e}");
        }
    }
}

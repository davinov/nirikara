//! The shell: one island and two wings per monitor, plus the glue that
//! routes service events (OSD, notification popups) to the focused island.

use crate::background::Background;
use crate::island::{Island, Page};
use crate::style::Style;
use crate::{icons, wings};
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use niri_shell_config::Config;
use niri_shell_services::{Observable, Services};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

struct Output {
    connector: Option<String>,
    island: Rc<Island>,
    windows: Vec<gtk::Window>,
}

pub struct Shell {
    pub app: adw::Application,
    pub services: Rc<Services>,
    pub config: Rc<Observable<Config>>,
    pub background: Rc<Background>,
    style: Style,
    outputs: RefCell<Vec<Output>>,
}

impl Shell {
    pub fn new(app: &adw::Application) -> Rc<Self> {
        std::mem::forget(app.hold()); // keep running even with no monitor
        let this = Self::create(app, Config::load());
        this.watch_config_file();
        // Namespace and margins are set when a layer window is created, so recreate them.
        let weak = Rc::downgrade(&this);
        let attached = Cell::new(this.config.get().appearance.attached);
        this.config.subscribe(move |c| {
            if attached.replace(c.appearance.attached) != c.appearance.attached {
                let weak = weak.clone();
                glib::idle_add_local_once(move || {
                    if let Some(this) = weak.upgrade() {
                        this.rebuild_outputs();
                    }
                });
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
    /// Call `niri_shell_services::enable_fake` first.
    pub fn headless(app: &adw::Application) -> Rc<Self> {
        Self::create(app, Config::default())
    }

    fn create(app: &adw::Application, config: Config) -> Rc<Self> {
        let config = Observable::new(config);
        let this = Rc::new(Self {
            app: app.clone(),
            services: Services::start(),
            background: Background::new(&config),
            config,
            style: Style::load(),
            outputs: RefCell::new(Vec::new()),
        });
        let weak = Rc::downgrade(&this);
        this.config.subscribe(move |c| {
            if let Some(this) = weak.upgrade() {
                this.style.set_opacity(c.appearance.opacity);
            }
        });
        this.route_events();
        this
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
        let monitors = gdk::Display::default().expect("a display").monitors();
        let mut outputs = Vec::new();
        for monitor in monitors.iter::<gdk::Monitor>().flatten() {
            let connector = monitor.connector().map(|c| c.to_string());
            let island = Island::new(self, &monitor);
            let windows = vec![
                self.background.window(&self.app, &monitor, false),
                self.background.window(&self.app, &monitor, true),
                wings::left(self, &monitor, connector.clone()),
                wings::right(self, &monitor),
            ];
            windows[..2].iter().for_each(|w| w.present());
            if let Some(s) = &island.surface {
                s.window.present();
            }
            outputs.push(Output { connector, island, windows });
        }
        self.outputs.replace(outputs);
    }

    /// The island on the output niri has focused.
    pub fn focused_island(&self) -> Option<Rc<Island>> {
        let focused = self.services.niri.state.get().focused_output;
        let outputs = self.outputs.borrow();
        outputs
            .iter()
            .find(|o| o.connector.is_some() && o.connector == focused)
            .or(outputs.first())
            .map(|o| o.island.clone())
    }

    pub fn toggle(&self, page: Page) {
        if let Some(island) = self.focused_island() {
            island.toggle(page);
        }
    }

    pub fn islands(&self) -> Vec<Rc<Island>> {
        self.outputs.borrow().iter().map(|o| o.island.clone()).collect()
    }

    /// Changes the config and saves it. The file monitor then reloads it.
    pub fn edit_config(&self, f: impl FnOnce(&mut Config)) {
        let mut c = self.config.get();
        f(&mut c);
        if niri_shell_services::is_fake() {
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

    /// OSD and notification popups go to the focused island.
    fn route_events(self: &Rc<Self>) {
        let svc = &self.services;

        // The first call of subscribe is the current state, not a change.
        let started = Rc::new(Cell::new(false));
        let weak = Rc::downgrade(self);
        let s = started.clone();
        svc.audio.state.subscribe(move |a| {
            let (Some(this), Some(a)) = (weak.upgrade(), a) else { return };
            if s.replace(true)
                && let Some(i) = this.focused_island()
            {
                i.flash_osd(icons::volume(Some(*a)), if a.muted { 0.0 } else { a.volume });
            }
        });
        let started = Rc::new(Cell::new(false));
        let weak = Rc::downgrade(self);
        svc.brightness.level.subscribe(move |level| {
            let (Some(this), Some(level)) = (weak.upgrade(), level) else { return };
            if started.replace(true)
                && let Some(i) = this.focused_island()
            {
                i.flash_osd(icons::BRIGHTNESS, *level);
            }
        });

        let weak = Rc::downgrade(self);
        svc.notifications.popup.subscribe(move |n| {
            let Some(this) = weak.upgrade() else { return };
            let cfg = this.config.get().notifications;
            match n {
                Some(n) if n.critical || !cfg.do_not_disturb => {
                    let timeout = match n.timeout {
                        _ if n.critical => 0,
                        Some(ms) => ms,
                        None => cfg.timeout_secs * 1000,
                    };
                    if let Some(i) = this.focused_island() {
                        i.show_popup(n, timeout);
                    }
                }
                _ => this.islands().iter().for_each(|i| i.hide_popup()),
            }
        });
    }

    pub fn style(&self) -> &Style {
        &self.style
    }

    pub fn lock(&self) {
        if niri_shell_services::is_fake() {
            return eprintln!("fake mode: lock skipped");
        }
        let cmd = self.config.get().commands.lock;
        if let Err(e) = glib::spawn_command_line_async(&cmd) {
            eprintln!("lock: {e}");
        }
    }

    pub fn log_out(&self) {
        self.services.niri.action(niri_ipc::Action::Quit { skip_confirmation: true });
    }

    pub fn open_settings(&self) {
        if niri_shell_services::is_fake() {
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

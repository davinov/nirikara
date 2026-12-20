//! The three switches of GNOME's accessibility menu, on GNOME's own keys.
//! Apps read them too, through the settings portal.

use gtk::gio;
use gtk::prelude::*;
use nirikara_core::Observable;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Opt {
    ScreenReader,
    LargeText,
    HighContrast,
}

pub const OPTS: [Opt; 3] = [Opt::ScreenReader, Opt::LargeText, Opt::HighContrast];

/// GNOME's large text factor.
const LARGE: f64 = 1.25;

impl Opt {
    pub fn title(self) -> &'static str {
        match self {
            Opt::ScreenReader => "Screen Reader",
            Opt::LargeText => "Large Text",
            Opt::HighContrast => "High Contrast",
        }
    }

    fn schema(self) -> &'static str {
        match self {
            Opt::ScreenReader => "org.gnome.desktop.a11y.applications",
            Opt::LargeText => "org.gnome.desktop.interface",
            Opt::HighContrast => "org.gnome.desktop.a11y.interface",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Opt::ScreenReader => "screen-reader-enabled",
            Opt::LargeText => "text-scaling-factor",
            Opt::HighContrast => "high-contrast",
        }
    }

    fn read(self, s: &gio::Settings) -> bool {
        match self {
            Opt::LargeText => s.double(self.key()) > 1.0,
            _ => s.boolean(self.key()),
        }
    }

    fn write(self, s: &gio::Settings, on: bool) {
        let r = match self {
            // Like GNOME: off goes back to the default factor.
            Opt::LargeText if on => s.set_double(self.key(), LARGE),
            Opt::LargeText => {
                s.reset(self.key());
                Ok(())
            }
            _ => s.set_boolean(self.key(), on),
        };
        if let Err(e) = r {
            eprintln!("accessibility: {}: {e}", self.key());
        }
    }
}

struct Switch {
    opt: Opt,
    on: Rc<Observable<bool>>,
    /// `None` when the schema is missing, and in the gallery.
    settings: Option<gio::Settings>,
}

pub struct Accessibility {
    switches: Vec<Switch>,
    /// True when one of the options is on.
    pub any: Rc<Observable<bool>>,
}

impl Accessibility {
    pub fn new() -> Rc<Self> {
        let any = Observable::new(false);
        let mut switches = Vec::new();
        for opt in OPTS {
            let on = Observable::new(false);
            let settings = gio::SettingsSchemaSource::default()
                .filter(|_| !nirikara_core::is_fake())
                .and_then(|s| s.lookup(opt.schema(), true))
                .map(|_| gio::Settings::new(opt.schema()));
            if let Some(s) = &settings {
                let o = on.clone();
                on.update(opt.read(s));
                s.connect_changed(Some(opt.key()), move |s, _| o.update(opt.read(s)));
                if opt == Opt::ScreenReader {
                    // The session starts Orca on this key only under GNOME. Start it here
                    // too: at login when the key is on, and when it turns on.
                    // `--replace` keeps one Orca when the session also starts it.
                    // Orca quits by itself when the key turns off.
                    on.subscribe(|on| {
                        if *on && gtk::glib::find_program_in_path("orca").is_some() {
                            nirikara_core::cmd::spawn(&["orca", "--replace"]);
                        }
                    });
                }
            } else if !nirikara_core::is_fake() {
                eprintln!("accessibility: schema {} is missing", opt.schema());
            }
            switches.push(Switch { opt, on, settings });
        }
        let this = Rc::new(Self { switches, any });
        for s in &this.switches {
            let weak = Rc::downgrade(&this);
            s.on.subscribe(move |_| {
                if let Some(this) = weak.upgrade() {
                    this.any.update(this.switches.iter().any(|s| s.on.get()));
                }
            });
        }
        this
    }

    pub fn state(&self, opt: Opt) -> Rc<Observable<bool>> {
        self.switch(opt).on.clone()
    }

    pub fn set(&self, opt: Opt, on: bool) {
        let s = self.switch(opt);
        match &s.settings {
            Some(settings) => opt.write(settings, on),
            None if nirikara_core::is_fake() => s.on.update(on),
            None => {}
        }
    }

    pub fn all_off(&self) {
        for opt in OPTS {
            if self.state(opt).get() {
                self.set(opt, false);
            }
        }
    }

    fn switch(&self, opt: Opt) -> &Switch {
        self.switches.iter().find(|s| s.opt == opt).expect("every option has a switch")
    }
}

//! Screen backlight. Reads sysfs, writes through logind (no root needed).

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use niri_shell_core::Observable;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

pub struct Brightness {
    /// 0.0 to 1.0, `None` when there is no backlight.
    pub level: Rc<Observable<Option<f64>>>,
    dir: Option<PathBuf>,
}

fn read_num(path: PathBuf) -> Option<f64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

impl Brightness {
    pub fn new() -> Rc<Self> {
        let dir = std::fs::read_dir("/sys/class/backlight")
            .ok()
            .filter(|_| !niri_shell_core::is_fake())
            .and_then(|mut d| d.next())
            .and_then(|e| e.ok())
            .map(|e| e.path());
        let this = Rc::new(Self { level: Observable::new(None), dir });
        this.read();
        // sysfs has no change events, so we poll. A file read every 300 ms is cheap.
        let weak = Rc::downgrade(&this);
        glib::timeout_add_local(Duration::from_millis(300), move || match weak.upgrade() {
            Some(this) if this.dir.is_some() => {
                this.read();
                glib::ControlFlow::Continue
            }
            _ => glib::ControlFlow::Break,
        });
        this
    }

    fn max(&self) -> Option<f64> {
        read_num(self.dir.as_ref()?.join("max_brightness")).filter(|m| *m > 0.0)
    }

    fn read(&self) {
        let Some(dir) = &self.dir else { return };
        let level = (|| Some(read_num(dir.join("brightness"))? / self.max()?))();
        self.level.update(level);
    }

    /// Brighter or darker by `delta` (a brightness key). The level updates at
    /// once, so quick presses add up before sysfs is read again.
    pub fn step(&self, delta: f64) {
        let Some(level) = self.level.get() else { return };
        let level = (level + delta).clamp(0.01, 1.0);
        self.set(level);
        self.level.update(Some(level));
    }

    pub fn set(&self, fraction: f64) {
        if niri_shell_core::is_fake() {
            return self.level.update(Some(fraction.clamp(0.01, 1.0)));
        }
        let (Some(dir), Some(max)) = (&self.dir, self.max()) else { return };
        let name = dir.file_name().unwrap().to_string_lossy().to_string();
        // Never go fully black: the user could not see the screen to fix it.
        let value = (fraction.clamp(0.01, 1.0) * max).round() as u32;
        niri_shell_core::spawn(async move {
            let res = async {
                let bus = gio::bus_get_future(gio::BusType::System).await?;
                bus.call_future(
                    Some("org.freedesktop.login1"),
                    "/org/freedesktop/login1/session/auto",
                    "org.freedesktop.login1.Session",
                    "SetBrightness",
                    Some(&("backlight", name.as_str(), value).to_variant()),
                    None,
                    gio::DBusCallFlags::NONE,
                    -1,
                )
                .await
            }
            .await;
            if let Err(e) = res {
                eprintln!("brightness: {e}");
            }
        });
        self.level.update(Some(value as f64 / max));
    }
}

//! Keyboard backlight, through UPower's `KbdBacklight` interface.

use gtk::gio;
use gtk::glib::Variant;
use gtk::prelude::*;
use nirikara_core::{Observable, dbus};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub struct KbdBacklight {
    /// 0.0 to 1.0, `None` when there is no keyboard backlight.
    pub level: Rc<Observable<Option<f64>>>,
    proxy: RefCell<Option<gio::DBusProxy>>,
    /// The number of steps UPower gives, often 2 or 3.
    max: Cell<i32>,
}

impl KbdBacklight {
    pub fn new() -> Rc<Self> {
        let this = Rc::new(Self { level: Observable::new(None), proxy: RefCell::new(None), max: Cell::new(0) });
        let weak = Rc::downgrade(&this);
        nirikara_core::spawn(async move {
            let Ok(proxy) = dbus::proxy(gio::BusType::System, "org.freedesktop.UPower", "/org/freedesktop/UPower/KbdBacklight", "org.freedesktop.UPower.KbdBacklight").await else { return };
            // The call fails when the laptop has no keyboard backlight.
            let Some(max) = get(&proxy, "GetMaxBrightness").await.filter(|m| *m > 0) else { return };
            let Some(value) = get(&proxy, "GetBrightness").await else { return };
            let Some(this) = weak.upgrade() else { return };
            this.max.set(max);
            this.level.update(Some(fraction(value, max)));
            let level = this.level.clone();
            dbus::on_signal(&proxy, "BrightnessChangedWithSource", move |args| {
                if let Some((value, _source)) = args.get::<(i32, String)>() {
                    level.update(Some(fraction(value, max)));
                }
            });
            this.proxy.replace(Some(proxy));
        });
        this
    }

    /// The number of steps after 0. 0 until UPower answers.
    pub fn steps(&self) -> u32 {
        self.max.get().max(0) as u32
    }

    /// Sets the level, rounded to the nearest step. 0 turns the light off.
    pub fn set(&self, fraction: f64) {
        if nirikara_core::is_fake() {
            return self.level.update(Some(fraction.clamp(0.0, 1.0)));
        }
        let Some(proxy) = self.proxy.borrow().clone() else { return };
        let max = self.max.get();
        let value = step(fraction, max);
        if self.level.get().map(|l| step(l, max)) == Some(value) {
            return;
        }
        self.level.update(Some(self::fraction(value, max)));
        nirikara_core::spawn(async move {
            dbus::call(&proxy, "SetBrightness", Some((value,).to_variant())).await;
        });
    }
}

async fn get(proxy: &gio::DBusProxy, method: &str) -> Option<i32> {
    let reply: Variant = proxy.call_future(method, None, gio::DBusCallFlags::NONE, -1).await.ok()?;
    reply.get::<(i32,)>().map(|(v,)| v)
}

fn fraction(value: i32, max: i32) -> f64 {
    (f64::from(value) / f64::from(max)).clamp(0.0, 1.0)
}

fn step(fraction: f64, max: i32) -> i32 {
    (fraction.clamp(0.0, 1.0) * f64::from(max)).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_snap_to_steps() {
        assert_eq!(step(0.0, 3), 0);
        assert_eq!(step(0.4, 3), 1);
        assert_eq!(step(0.9, 3), 3);
        assert_eq!(step(2.0, 3), 3);
        assert_eq!(fraction(1, 2), 0.5);
    }
}

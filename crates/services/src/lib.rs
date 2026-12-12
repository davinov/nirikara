//! System services for the shell. Each module watches one part of the
//! system and exposes its state as an [`Observable`].
//! Everything runs on the GLib main loop, except niri and the tray,
//! which read in their own thread.

pub mod appearance;
pub mod audio;
pub mod battery;
pub mod bluetooth;
pub mod brightness;
mod cmd;
mod dbus;
pub mod network;
pub mod niri;
pub mod notifications;
mod observable;
pub mod power_profiles;
pub mod session;
pub mod tray;

pub use observable::Observable;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

static FAKE: AtomicBool = AtomicBool::new(false);

/// Fake mode, for the gallery: services touch nothing on the system.
/// They start empty, and setters only update their state.
/// Call it before [`Services::start`].
pub fn enable_fake() {
    FAKE.store(true, Ordering::Relaxed);
}

pub fn is_fake() -> bool {
    FAKE.load(Ordering::Relaxed)
}

/// All services, created once and shared by every output.
pub struct Services {
    pub appearance: Rc<appearance::Appearance>,
    pub audio: Rc<audio::Audio>,
    pub battery: Rc<battery::Battery>,
    pub bluetooth: Rc<bluetooth::Bluetooth>,
    pub brightness: Rc<brightness::Brightness>,
    pub network: Rc<network::Network>,
    pub niri: Rc<niri::Niri>,
    pub notifications: Rc<notifications::Notifications>,
    pub power_profiles: Rc<power_profiles::PowerProfiles>,
    pub tray: Rc<tray::Tray>,
}

impl Services {
    /// Must be called on the GLib main thread.
    pub fn start() -> Rc<Self> {
        Rc::new(Self {
            appearance: appearance::Appearance::new(),
            audio: audio::Audio::new(),
            battery: battery::Battery::new(),
            bluetooth: bluetooth::Bluetooth::new(),
            brightness: brightness::Brightness::new(),
            network: network::Network::new(),
            niri: niri::Niri::new(),
            notifications: notifications::Notifications::new(),
            power_profiles: power_profiles::PowerProfiles::new(),
            tray: tray::Tray::new(),
        })
    }
}

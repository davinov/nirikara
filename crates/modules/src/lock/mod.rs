//! Screen lock: starts our lock screen (`nirikara-lock`) when logind
//! asks (`loginctl lock-session`, the lock button), before sleep, and after
//! idle time. Also turns the screens off after idle time, with a fade to black.

mod fade;
mod idle;
mod locker;

pub use locker::exe;

/// Set by scripts/nested.sh. A nested session shares logind with the real one.
pub fn nested() -> bool {
    std::env::var_os("NIRIKARA_NESTED").is_some()
}

use adw::prelude::*;
use gtk::{gio, glib};
use locker::Locker;
use nirikara_core::prefs::Prefs;
use nirikara_core::widgets::tile::Tile;
use nirikara_core::{Module, Observable, Registry, Shell, dbus};
use std::cell::{Cell, RefCell};
use std::os::fd::OwnedFd;
use std::rc::Rc;

pub const MODULE: Module = Module { id: "lock", title: "Screen Lock", icon: "system-lock-screen-symbolic", description: "The lock screen, and locking when the computer is idle.", start, prefs };

/// Idle timer indexes.
const LOCK: usize = 0;
const SCREENS_OFF: usize = 1;
/// How dark the screens get before the idle lock, 0.0 to 1.0.
const DIM: f64 = 0.6;

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    // Like GNOME's Caffeine: pauses the idle lock and screens off until turned off. Not saved.
    let awake = Observable::new(false);
    let a = awake.clone();
    reg.status_icon(move |_| {
        let img = gtk::Image::builder().icon_name("preferences-desktop-screensaver-symbolic").tooltip_text("Keep Awake").build();
        nirikara_core::widgets::name(&img, "Keep Awake");
        let i = img.clone();
        a.subscribe(move |&on| i.set_visible(on));
        img.upcast()
    });
    let (a, a2) = (awake.clone(), awake.clone());
    reg.find_toggle(
        "Keep Awake",
        "caffeine idle sleep inhibit",
        "preferences-desktop-screensaver-symbolic",
        move || Some(a.get()),
        move |on| a2.update(on),
    );
    let a = awake.clone();
    reg.quick_tile(move |_| {
        let tile = Tile::new("preferences-desktop-screensaver-symbolic", "Keep Awake", false);
        let a2 = a.clone();
        tile.on_toggle(move |on| a2.update(on));
        let t = tile.clone();
        a.subscribe(move |&on| t.set(on, if on { "No auto lock" } else { "" }));
        tile.root.upcast()
    });
    if nirikara_core::is_fake() {
        return;
    }
    let locker = Rc::new(Locker::new(shell.config.clone()));
    if !nested() {
        nirikara_core::spawn(logind(locker.clone()));
    }

    let (tx, rx) = async_channel::unbounded();
    let Some(idle) = idle::shared() else { return };
    idle.send_to(Some(tx));
    let i = idle.clone();
    nirikara_core::on_drop(move || {
        i.set(&[]);
        i.send_to(None);
    });
    let apply = {
        let (config, awake, idle) = (shell.config.clone(), awake.clone(), idle.clone());
        move || match awake.get() {
            true => idle.set(&[]),
            false => {
                let c = config.get().idle;
                idle.set(&[c.lock_after, c.screens_off_after]);
            }
        }
    };
    let ap = apply.clone();
    shell.config.subscribe(move |_| ap());
    awake.subscribe(move |_| apply());
    let fade = Rc::new(fade::Fade::new(&shell.app));
    // Input then idle again within the fade must not turn the screens off early.
    let fading = Rc::new(Pending::default());
    let locking = Rc::new(Pending::default());
    let shell = Rc::downgrade(shell);
    nirikara_core::spawn(async move {
        while let Ok((timer, is_idle)) = rx.recv().await {
            let Some(shell) = shell.upgrade() else { break };
            match (timer, is_idle) {
                // Like GNOME's lock delay: dim first, and lock only if no input comes
                // during the grace. The lock then blurs the dimmed screen. Through
                // logind, like the lock button.
                (LOCK, true) => match shell.config.get().idle.lock_grace {
                    0 => crate::power::lock(),
                    grace => {
                        fade.to(DIM);
                        let n = locking.start();
                        let locking = locking.clone();
                        nirikara_core::spawn(async move {
                            glib::timeout_future_seconds(grace).await;
                            if locking.is(n) {
                                crate::power::lock();
                            }
                        });
                    }
                },
                // Input during the grace: no lock. After the lock, the dim is behind it.
                (LOCK, false) => {
                    locking.cancel();
                    fade.back();
                }
                (SCREENS_OFF, true) => {
                    fade.to(1.0);
                    locker.send("fade-to-black");
                    let n = fading.start();
                    let (fading, niri) = (fading.clone(), shell.niri.clone());
                    nirikara_core::spawn(async move {
                        glib::timeout_future(std::time::Duration::from_millis(fade::OUT_MS.into())).await;
                        // niri turns them back on at the next input.
                        if fading.is(n) {
                            niri.action(niri_ipc::Action::PowerOffMonitors {});
                        }
                    });
                }
                // Input: during the fade, or waking the screens.
                (SCREENS_OFF, false) => {
                    fading.cancel();
                    fade.back();
                    locker.send("fade-from-black");
                }
                _ => {}
            }
        }
    });
}

/// Something that waits, until input cancels it. Each start has its own number,
/// so input then idle again within the wait does not run the old one.
#[derive(Default)]
struct Pending(Cell<u32>);

impl Pending {
    fn start(&self) -> u32 {
        self.cancel();
        self.0.get()
    }

    fn cancel(&self) {
        self.0.set(self.0.get() + 1);
    }

    fn is(&self, n: u32) -> bool {
        self.0.get() == n
    }
}

/// Locks on logind's `Lock` signal, and before sleep.
async fn logind(locker: Rc<Locker>) {
    let manager = match logind_manager().await {
        Ok(m) => m,
        Err(e) => return eprintln!("lock: logind: {e}"),
    };
    let session = match logind_session().await {
        Ok(s) => s,
        Err(e) => return eprintln!("lock: logind session: {e}"),
    };
    let l = locker.clone();
    dbus::on_signal(&session, "Lock", move |_| l.lock());

    // A delay inhibitor makes logind wait for the lock before sleeping.
    let inhibitor: Rc<RefCell<Option<OwnedFd>>> = Rc::default();
    inhibit(&manager, &inhibitor).await;
    let m = manager.clone();
    dbus::on_signal(&manager, "PrepareForSleep", move |args| {
        let (going_to_sleep,) = args.get::<(bool,)>().unwrap_or_default();
        let (locker, inhibitor, m) = (locker.clone(), inhibitor.clone(), m.clone());
        nirikara_core::spawn(async move {
            if going_to_sleep {
                locker.lock_and_wait().await;
                inhibitor.replace(None); // closing the fd lets the system sleep
            } else {
                inhibit(&m, &inhibitor).await;
            }
        });
    });
    // Keeps the proxies, and so their signals, for the shell's lifetime.
    std::mem::forget((session, manager));
}

async fn logind_manager() -> Result<gio::DBusProxy, glib::Error> {
    dbus::proxy(gio::BusType::System, "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager").await
}

/// This session in logind, for its `Lock` and `Unlock` signals.
pub async fn logind_session() -> Result<gio::DBusProxy, glib::Error> {
    let path = session_path(&logind_manager().await?).await?;
    dbus::proxy(gio::BusType::System, "org.freedesktop.login1", &path, "org.freedesktop.login1.Session").await
}

/// The session's real object path. logind answers calls on `session/auto`, but
/// sends its signals (like `Lock`) from the real path only.
async fn session_path(manager: &gio::DBusProxy) -> Result<String, gtk::glib::Error> {
    let auto = dbus::proxy(gio::BusType::System, "org.freedesktop.login1", "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session").await?;
    let id: String = dbus::prop(&auto, "Id").unwrap_or_default();
    let reply = manager.call_future("GetSession", Some(&(id,).to_variant()), gio::DBusCallFlags::NONE, -1).await?;
    let (path,) = reply.get::<(gtk::glib::variant::ObjectPath,)>().unwrap_or_else(|| ("/".try_into().expect("a valid path"),));
    Ok(path.as_str().to_string())
}

async fn inhibit(manager: &gio::DBusProxy, into: &RefCell<Option<OwnedFd>>) {
    let args = ("sleep", "nirikara", "Lock the screen before sleep", "delay").to_variant();
    match manager
        .call_with_unix_fd_list_future("Inhibit", Some(&args), gio::DBusCallFlags::NONE, -1, None::<&gio::UnixFDList>)
        .await
    {
        Ok((_, Some(fds))) => match fds.get(0) {
            Ok(fd) => {
                into.replace(Some(fd));
            }
            Err(e) => eprintln!("lock: inhibit: {e}"),
        },
        Ok((_, None)) => eprintln!("lock: inhibit: no fd"),
        Err(e) => eprintln!("lock: inhibit: {e}"),
    }
}

/// Seconds, and how they read.
const CHOICES: &[(u32, &str)] = &[
    (0, "Never"),
    (60, "1 minute"),
    (120, "2 minutes"),
    (180, "3 minutes"),
    (300, "5 minutes"),
    (330, "5 min 30 s"),
    (600, "10 minutes"),
    (900, "15 minutes"),
    (1800, "30 minutes"),
];

fn prefs(p: &mut Prefs) {
    let lock = choice_row("Lock After", "Without input", p.config.idle.lock_after, p.set(|c, s| c.idle.lock_after = s));
    let off = choice_row(
        "Turn Screens Off After",
        "Without input",
        p.config.idle.screens_off_after,
        p.set(|c, s| c.idle.screens_off_after = s),
    );
    let set = p.set(|c, s| c.idle.lock_grace = s);
    let grace = nirikara_core::prefs::spin_row("Lock Delay", 0.0, 60.0, 1.0, p.config.idle.lock_grace.into(), move |v| set(v as u32));
    grace.set_subtitle("Seconds of dimmed screen before the lock. Input cancels it");
    p.row("shell", "Screen Lock", &lock);
    p.row("shell", "Screen Lock", &grace);
    p.row("shell", "Screen Lock", &off);
}

fn choice_row(title: &str, subtitle: &str, value: u32, on_change: impl Fn(u32) + 'static) -> adw::ComboRow {
    // A value from the file that is not a choice still shows, as seconds.
    let mut choices: Vec<(u32, String)> = CHOICES.iter().map(|(s, t)| (*s, t.to_string())).collect();
    if !choices.iter().any(|(s, _)| *s == value) {
        choices.push((value, format!("{value} seconds")));
    }
    let labels: Vec<&str> = choices.iter().map(|(_, t)| t.as_str()).collect();
    let row = adw::ComboRow::builder()
        .title(title)
        .subtitle(subtitle)
        .model(&gtk::StringList::new(&labels))
        .selected(choices.iter().position(|(s, _)| *s == value).unwrap_or(0) as u32)
        .build();
    row.connect_selected_notify(move |r| on_change(choices[r.selected() as usize].0));
    row
}

#[cfg(test)]
mod tests {
    #[test]
    fn input_cancels_the_pending_lock() {
        let p = super::Pending::default();
        let n = p.start();
        assert!(p.is(n));
        p.cancel();
        assert!(!p.is(n), "input cancels it");
        let old = n;
        let n = p.start();
        assert!(p.is(n) && !p.is(old), "idle again: only the new one runs");
    }
}

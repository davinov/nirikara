//! `nirikara-lock`: locks the session with ext-session-lock. niri keeps
//! the screens locked even if this process crashes. Prints `locked` once the
//! lock holds, and exits after a correct password.

use adw::prelude::*;
use gtk::{gio, glib};
use gtk4_session_lock::Instance;
use nirikara_lock::{View, auth, shots};
use nirikara_config::Config;
use nirikara_core::Observable;
use nirikara_core::auth::{Conversation, Event};
use nirikara_modules::background::Background;
use nirikara_modules::notifications::lock_screen::{self, Item};
use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

fn main() -> glib::ExitCode {
    // Demo mode accepts "demo" and skips PAM, to test in a nested niri. Debug builds only.
    let demo = cfg!(debug_assertions) && std::env::args().any(|a| a == "--demo");
    // Before sleep: lock at once, with no screenshots and no wait for the wallpaper.
    let quick = std::env::args().any(|a| a == "--quick");
    // Not unique: another process could own the D-Bus name first and so stop the
    // lock. niri allows one lock at a time: a second lock is refused and exits.
    let app = adw::Application::builder()
        .application_id("dev.nirikara.Lock")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| start(app, demo, quick));
    app.run_with_args(&[] as &[&str])
}

fn start(app: &adw::Application, demo: bool, quick: bool) {
    if !gtk4_session_lock::is_supported() {
        eprintln!("lock: the compositor does not support ext-session-lock");
        return;
    }
    // Keeps running between the lock and the first window.
    std::mem::forget(app.hold());
    let app = app.clone();
    let config = Config::load();
    // The shell's sheet and Settings > Appearance: the lock's panes are its glass panes.
    let a = &config.appearance;
    nirikara_core::style::Style::load().set_appearance(a.opacity, a.opacity_open, a.always_dark, a.glass_light, a.ears);
    // The generative background draws at once on the GPU: only an image needs the wait.
    let has_image = config.background.mode == nirikara_config::Mode::Image && !config.background.image.is_empty();
    // A style change while locked is not followed: rare, and the lock is short-lived.
    let background = Background::new(&Observable::new(config), &nirikara_core::appearance::Appearance::new().dark);
    glib::spawn_future_local(async move {
        // Before locking: once locked, a screenshot would only show the lock.
        let shots = if quick { shots::Shots::default() } else { shots::take().await };
        // So the fade shows the wallpaper, not its color alone. It loads while the screenshots are taken.
        if has_image && !quick {
            let (tx, rx) = async_channel::bounded(1);
            background.look.subscribe(move |look| {
                if look.texture.is_some() {
                    let _ = tx.try_send(());
                }
            });
            let _ = glib::future_with_timeout(std::time::Duration::from_secs(1), rx.recv()).await;
        }
        lock(&app, demo, shots, background);
    });
}

fn lock(app: &adw::Application, demo: bool, shots: shots::Shots, background: Rc<Background>) {
    let lock = Instance::new();
    lock.connect_locked(|_| {
        // Not println: it panics when the shell is gone and the pipe is closed.
        let mut out = std::io::stdout();
        let _ = writeln!(out, "locked").and_then(|_| out.flush());
    });
    let a = app.clone();
    lock.connect_failed(move |_| {
        eprintln!("lock: niri refused the lock");
        a.quit();
    });
    let a = app.clone();
    lock.connect_unlocked(move |_| a.quit());
    // One PAM conversation for every screen: any screen can answer.
    let unlock = Unlock {
        views: RefCell::default(),
        conv: RefCell::default(),
        current: RefCell::default(),
        side: RefCell::default(),
        side_try: RefCell::default(),
        demo,
        notes: RefCell::default(),
    };
    let unlock = Rc::new(unlock);
    read_notifications(&unlock);
    unlock.next_try(&lock);
    unlock.next_side_try(&lock);
    // A demo or nested lock shares logind with the real session.
    if !demo && !nirikara_modules::lock::nested() {
        glib::spawn_future_local(on_logind_unlock(unlock.clone(), lock.clone()));
    }
    let a = app.clone();
    // Each shot once: a screen that comes back while locked must not show it again.
    let shots = RefCell::new(shots);
    lock.connect_monitor(move |lock, monitor| {
        let shot = monitor.connector().and_then(|name| shots.borrow_mut().remove(name.as_str()));
        let view = View::new(&background, shot.as_ref());
        view.set(&unlock.conv.borrow(), &unlock.side.borrow());
        let (count, items) = &*unlock.notes.borrow();
        view.set_notifications(*count, items);
        unlock.views.borrow_mut().push(view.clone());
        let u = unlock.clone();
        view.connect_submit(move |answer| u.answer(answer));
        let window = gtk::Window::builder().application(&a).child(&view.root).build();
        lock.assign_window_to_monitor(&window, monitor);
        window.present();
        view.entry.grab_focus();
        view.show();
    });
    lock.lock();
}

struct Unlock {
    views: RefCell<Vec<Rc<View>>>,
    conv: RefCell<Conversation>,
    current: RefCell<Option<auth::Try>>,
    /// The fingerprint conversation beside the password one: its message, and its try.
    side: RefCell<String>,
    side_try: RefCell<Option<auth::Try>>,
    demo: bool,
    /// The notifications the shell sends on stdin, for screens that come later.
    notes: RefCell<(u32, Vec<Item>)>,
}

/// The shell sends what to show of the notifications on stdin, one line per
/// change (see `notifications::lock_screen`), and its fades to black. Started
/// by hand, stdin is a terminal or empty, and nothing shows.
fn read_notifications(unlock: &Rc<Unlock>) {
    let (tx, rx) = async_channel::unbounded::<String>();
    // A thread: reading stdin blocks. It ends with stdin, or with the lock.
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if tx.send_blocking(line).is_err() {
                return;
            }
        }
    });
    let unlock = unlock.clone();
    glib::spawn_future_local(async move {
        while let Ok(line) = rx.recv().await {
            // The shell's fade before the screens turn off (lock::fade).
            let black = match line.trim() {
                "fade-to-black" => Some(true),
                "fade-from-black" => Some(false),
                _ => None,
            };
            if let Some(black) = black {
                unlock.views.borrow().iter().for_each(|v| v.fade_to_black(black));
                continue;
            }
            let Some(notes) = lock_screen::parse(&line) else { continue };
            unlock.views.borrow().iter().for_each(|v| v.set_notifications(notes.0, &notes.1));
            unlock.notes.replace(notes);
        }
        // The shell is gone (a restart, a crash): it can no longer ask to fade back.
        unlock.views.borrow().iter().for_each(|v| v.fade_to_black(false));
    });
}

/// Unlocks on logind's `Unlock` signal (`loginctl unlock-session <id>`), to get out
/// from another terminal. logind allows it only to the session's user and to admins.
async fn on_logind_unlock(unlock: Rc<Unlock>, lock: Instance) {
    match nirikara_modules::lock::logind_session().await {
        Ok(session) => {
            nirikara_core::dbus::on_signal(&session, "Unlock", move |_| unlock.unlock(&lock));
            // Keeps the proxy, and so its signal, until the lock exits.
            std::mem::forget(session);
        }
        Err(e) => eprintln!("lock: logind session: {e}"),
    }
}

impl Unlock {
    /// Starts a PAM try, and shows its messages on every screen until it ends.
    fn next_try(self: &Rc<Self>, lock: &Instance) {
        let t = auth::start(auth::PASSWORD, self.demo);
        let events = t.events.clone();
        self.current.replace(Some(t));
        let (this, lock) = (self.clone(), lock.clone());
        glib::spawn_future_local(async move {
            while let Ok(event) = events.recv().await {
                let done = this.conv.borrow_mut().apply(event);
                this.show();
                match done {
                    Some(true) => return this.unlock(&lock),
                    Some(false) => {
                        // PAM gave up before asking (account locked): wait, so it does not loop.
                        if !this.conv.borrow().checked {
                            glib::timeout_future_seconds(1).await;
                        }
                        return this.next_try(&lock);
                    }
                    None => {}
                }
            }
        });
    }

    /// The fingerprint side, when its PAM service exists. It never asks: it
    /// only says things, and restarts after a timeout or a bad finger.
    fn next_side_try(self: &Rc<Self>, lock: &Instance) {
        if !self.demo && !auth::has_service(auth::FINGERPRINT) {
            return;
        }
        let t = auth::start(auth::FINGERPRINT, self.demo);
        let events = t.events.clone();
        self.side_try.replace(Some(t));
        let (this, lock, started) = (self.clone(), lock.clone(), std::time::Instant::now());
        glib::spawn_future_local(async move {
            while let Ok(event) = events.recv().await {
                match event {
                    Event::Info(text) | Event::Error(text) => this.side.replace(text),
                    Event::Prompt(..) => {
                        eprintln!("lock: {} asks a question; it should only use the reader", auth::FINGERPRINT);
                        this.side_try.take();
                        this.side.take();
                        return this.show();
                    }
                    Event::Done(true) => return this.unlock(&lock),
                    Event::Done(false) => {
                        // Failing at once: no reader, or fprintd is off. Stop asking.
                        if started.elapsed() < std::time::Duration::from_secs(1) {
                            this.side.take();
                            return this.show();
                        }
                        glib::timeout_future(std::time::Duration::from_secs(1)).await;
                        return this.next_side_try(&lock);
                    }
                };
                this.show();
            }
        });
    }

    /// Every screen animates; one unlock is enough.
    fn unlock(&self, lock: &Instance) {
        let views = self.views.borrow();
        views.iter().skip(1).for_each(|v| v.hide(|| {}));
        let lock = lock.clone();
        match views.first() {
            Some(v) => v.hide(move || lock.unlock()),
            None => lock.unlock(),
        }
    }

    fn answer(&self, text: String) {
        if self.conv.borrow().prompt.is_none() {
            return;
        }
        self.conv.borrow_mut().answered();
        self.show();
        if let Some(t) = self.current.borrow().as_ref() {
            t.answer(text);
        }
    }

    fn show(&self) {
        let (conv, side) = (self.conv.borrow(), self.side.borrow());
        self.views.borrow().iter().for_each(|v| v.set(&conv, &side));
    }
}

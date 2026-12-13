//! `niri-gtk-shell-lock`: locks the session with ext-session-lock. niri keeps
//! the screens locked even if this process crashes. Prints `locked` once the
//! lock holds, and exits after a correct password.

use adw::prelude::*;
use gtk::glib;
use gtk4_session_lock::Instance;
use niri_gtk_shell_lock::{View, auth, shots};
use niri_shell_config::Config;
use niri_shell_core::Observable;
use niri_shell_modules::background::Background;
use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

fn main() -> glib::ExitCode {
    // Demo mode accepts "demo" and skips PAM, to test in a nested niri. Debug builds only.
    let demo = cfg!(debug_assertions) && std::env::args().any(|a| a == "--demo");
    // One lock at a time: a second start just exits.
    let app = adw::Application::builder().application_id("dev.nirigtk.Lock").build();
    app.connect_activate(move |app| {
        if app.windows().is_empty() {
            start(app, demo);
        }
    });
    app.run_with_args(&[] as &[&str])
}

fn start(app: &adw::Application, demo: bool) {
    if !gtk4_session_lock::is_supported() {
        eprintln!("lock: the compositor does not support ext-session-lock");
        return;
    }
    // Keeps running between the lock and the first window.
    std::mem::forget(app.hold());
    let app = app.clone();
    let config = Config::load();
    // A generative background has no image file, but its first frame takes a moment too.
    let has_image =
        config.background.mode == niri_shell_config::Mode::Generative || !config.background.image.is_empty();
    let background = Background::new(&Observable::new(config));
    glib::spawn_future_local(async move {
        // Before locking: once locked, a screenshot would only show the lock.
        let shots = shots::take().await;
        // So the fade shows the wallpaper, not its color alone. It loads while the screenshots are taken.
        if has_image {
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
        println!("locked");
        let _ = std::io::stdout().flush();
    });
    let a = app.clone();
    lock.connect_failed(move |_| {
        eprintln!("lock: niri refused the lock");
        a.quit();
    });
    let a = app.clone();
    lock.connect_unlocked(move |_| a.quit());
    let views: Rc<RefCell<Vec<Rc<View>>>> = Rc::default();
    let a = app.clone();
    lock.connect_monitor(move |lock, monitor| {
        let shot = monitor.connector().and_then(|name| shots.get(name.as_str()));
        let view = View::new(&background, shot);
        views.borrow_mut().push(view.clone());
        if demo {
            view.hint("Demo mode: the password is \"demo\"");
        }
        let (v, l, all) = (view.clone(), lock.clone(), views.clone());
        view.connect_submit(move |password| {
            let (v, lock, all) = (v.clone(), l.clone(), all.clone());
            glib::spawn_future_local(async move {
                let result = if demo {
                    if password == "demo" { Ok(()) } else { Err("Wrong password".into()) }
                } else {
                    auth::check(password).await
                };
                match result {
                    Ok(()) => {
                        // Every screen animates; one unlock is enough.
                        for view in all.borrow().iter() {
                            view.hide(|| {});
                        }
                        v.hide(move || lock.unlock());
                    }
                    Err(e) => {
                        eprintln!("lock: {e}");
                        v.done(Some("Wrong password"));
                    }
                }
            });
        });
        let window = gtk::Window::builder().application(&a).child(&view.root).build();
        lock.assign_window_to_monitor(&window, monitor);
        window.present();
        view.entry.grab_focus();
        view.show();
    });
    lock.lock();
}

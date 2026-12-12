//! `niri-gtk-shell-lock`: locks the session with ext-session-lock. niri keeps
//! the screens locked even if this process crashes. Prints `locked` once the
//! lock holds, and exits after a correct password.

use adw::prelude::*;
use gtk::glib;
use gtk4_session_lock::Instance;
use niri_gtk_shell_lock::{View, auth};
use niri_shell_config::Config;
use niri_shell_core::Observable;
use niri_shell_modules::background::Background;
use std::io::Write;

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
    let background = Background::new(&Observable::new(Config::load()));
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
    let a = app.clone();
    lock.connect_monitor(move |lock, monitor| {
        let view = View::new(&background);
        if demo {
            view.hint("Demo mode: the password is \"demo\"");
        }
        let (v, l) = (view.clone(), lock.clone());
        view.connect_submit(move |password| {
            let (v, lock) = (v.clone(), l.clone());
            glib::spawn_future_local(async move {
                let result = if demo {
                    if password == "demo" { Ok(()) } else { Err("Wrong password".into()) }
                } else {
                    auth::check(password).await
                };
                match result {
                    Ok(()) => lock.unlock(),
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
    });
    lock.lock();
}

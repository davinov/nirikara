//! The settings app's window, on fake storage: config edits go to the
//! gallery's in-memory config (so the island updates live), and GNOME
//! settings go to a GSettings memory backend, never to dconf.

use crate::stage::Stage;
use gtk::gio;
use gtk::prelude::*;
use niri_gtk_shell_settings::{Backend, GNOME_SCHEMA, content};
use niri_shell_core::Shell;
use std::cell::OnceCell;
use std::rc::Rc;

thread_local! {
    static GNOME: OnceCell<Option<gio::Settings>> = const { OnceCell::new() };
}

/// Fake GNOME settings, made once. Dark style is linked to the fake appearance service.
fn gnome(shell: &Shell) -> Option<gio::Settings> {
    GNOME.with(|cell| {
        cell.get_or_init(|| {
            gio::SettingsSchemaSource::default().and_then(|s| s.lookup(GNOME_SCHEMA, true))?;
            let gs = gio::Settings::with_backend(GNOME_SCHEMA, &gio::memory_settings_backend_new());
            let appearance = shell.appearance.clone();
            gs.connect_changed(Some("color-scheme"), move |gs, _| {
                appearance.set_dark(gs.string("color-scheme") == "prefer-dark");
            });
            let g = gs.clone();
            shell.appearance.dark.subscribe(move |dark| {
                let _ = g.set_string("color-scheme", if *dark { "prefer-dark" } else { "default" });
            });
            Some(gs)
        })
        .clone()
    })
}

/// Shows the settings window on the stage.
pub fn open(stage: &Stage) {
    let shell = &stage.shell;
    let config = shell.config.clone();
    let backend = Backend {
        config: config.get(),
        edit: Rc::new(move |f| {
            let mut c = config.get();
            f(&mut c);
            config.update(c);
        }),
        gnome: gnome(shell),
        file: "In memory (gallery)".into(),
        niri_binds: false,
    };
    stage.show_window(&content(backend, false));
}

//! Screenshots of each screen, taken just before locking, so the lock can
//! blur the current screen into the lock screen. Uses `grim`; without it the
//! lock fades in from black.

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::collections::HashMap;
use std::time::Duration;

/// Output name to its screenshot.
pub type Shots = HashMap<String, gdk::Texture>;

pub async fn take() -> Shots {
    let mut shots = Shots::new();
    let Some(display) = gdk::Display::default() else { return shots };
    for monitor in display.monitors().iter::<gdk::Monitor>().flatten() {
        let Some(name) = monitor.connector() else { continue };
        // shortcut: one output at a time; parallel captures if locking many screens feels slow.
        match glib::future_with_timeout(Duration::from_millis(500), capture(&name)).await {
            Ok(Ok(texture)) => {
                shots.insert(name.into(), texture);
            }
            Ok(Err(e)) => eprintln!("lock: screenshot of {name}: {e}"),
            Err(_) => eprintln!("lock: screenshot of {name}: too slow"),
        }
    }
    shots
}

async fn capture(output: &str) -> Result<gdk::Texture, glib::Error> {
    // Uncompressed PNG: fast to write and to read.
    let grim = gio::Subprocess::newv(
        &["grim".as_ref(), "-l".as_ref(), "0".as_ref(), "-o".as_ref(), output.as_ref(), "-".as_ref()],
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE,
    )?;
    let (out, _) = grim.communicate_future(None).await?;
    gdk::Texture::from_bytes(&out.unwrap_or_else(|| glib::Bytes::from_static(b"")))
}

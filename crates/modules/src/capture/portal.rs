//! The ScreenCast portal: asks the user what to record (a screen or a window, in
//! the portal's own dialog), then gives a PipeWire stream for GStreamer.

use gtk::gio::{self, prelude::*};
use gtk::glib::{self, variant::ToVariant};
use std::collections::HashMap;
use std::os::fd::OwnedFd;

const BUS: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const IFACE: &str = "org.freedesktop.portal.ScreenCast";

/// A running screencast: the PipeWire connection and stream to read.
pub struct Cast {
    pub fd: OwnedFd,
    pub node: u32,
    session: String,
    conn: gio::DBusConnection,
}

impl Drop for Cast {
    /// Ends the portal session: the screencast indicator goes away.
    fn drop(&mut self) {
        let iface = "org.freedesktop.portal.Session";
        self.conn.call(Some(BUS), &self.session, iface, "Close", None, None, gio::DBusCallFlags::NONE, -1, gio::Cancellable::NONE, |_| {});
    }
}

/// Asks the portal for a screen or a window to record. `Err` when the user
/// cancels or the portal is missing.
pub async fn start() -> Result<Cast, String> {
    let conn = gio::bus_get_future(gio::BusType::Session).await.map_err(|e| e.to_string())?;
    let opts = |token: &str, more: &[(&str, glib::Variant)]| {
        let mut m: HashMap<String, glib::Variant> = more.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        m.insert("handle_token".into(), token.to_variant());
        m
    };
    let r = request(&conn, "CreateSession", |t| (opts(t, &[("session_handle_token", "ngs".to_variant())]),).to_variant()).await?;
    let session: String = r.get("session_handle").and_then(|v| v.get()).ok_or("no session")?;
    // Screen or window; the cursor drawn into the video.
    let select = [("types", 3u32.to_variant()), ("multiple", false.to_variant()), ("cursor_mode", 2u32.to_variant())];
    let s = session.clone();
    request(&conn, "SelectSources", move |t| (glib::variant::ObjectPath::try_from(s.clone()).unwrap(), opts(t, &select)).to_variant()).await?;
    let s = session.clone();
    let r = request(&conn, "Start", move |t| (glib::variant::ObjectPath::try_from(s.clone()).unwrap(), "", opts(t, &[])).to_variant()).await?;
    let streams: Vec<(u32, HashMap<String, glib::Variant>)> = r.get("streams").and_then(|v| v.get()).ok_or("no stream")?;
    let node = streams.first().ok_or("no stream")?.0;
    let args = (glib::variant::ObjectPath::try_from(session.clone()).unwrap(), HashMap::<String, glib::Variant>::new()).to_variant();
    let (reply, fds) = conn
        .call_with_unix_fd_list_future(Some(BUS), PATH, IFACE, "OpenPipeWireRemote", Some(&args), None, gio::DBusCallFlags::NONE, -1, gio::UnixFDList::NONE)
        .await
        .map_err(|e| e.to_string())?;
    let index: glib::variant::Handle = reply.child_value(0).get().ok_or("no fd")?;
    let fd = fds.ok_or("no fd")?.get(index.0).map_err(|e| e.to_string())?;
    Ok(Cast { fd, node, session, conn })
}

/// Calls a portal method that answers later, through a Request object's
/// Response signal. Returns the results when the response is 0 (success).
async fn request(
    conn: &gio::DBusConnection,
    method: &str,
    args: impl FnOnce(&str) -> glib::Variant,
) -> Result<HashMap<String, glib::Variant>, String> {
    let token = format!("ngs{}", glib::random_int());
    let sender = conn.unique_name().ok_or("no bus name")?;
    let path = format!("{PATH}/request/{}/{token}", sender.trim_start_matches(':').replace('.', "_"));
    let (tx, rx) = async_channel::bounded(1);
    // Before the call, so the answer cannot come first.
    let _sub = conn.subscribe_to_signal(Some(BUS), Some("org.freedesktop.portal.Request"), Some("Response"), Some(&path), None, gio::DBusSignalFlags::NONE, move |s| {
        let _ = tx.try_send(s.parameters.clone());
    });
    conn.call_future(Some(BUS), PATH, IFACE, method, Some(&args(&token)), None, gio::DBusCallFlags::NONE, -1)
        .await
        .map_err(|e| e.to_string())?;
    let reply = rx.recv().await.map_err(|e| e.to_string())?;
    let (code, results): (u32, HashMap<String, glib::Variant>) = reply.get().ok_or("bad response")?;
    match code {
        0 => Ok(results),
        1 => Err("cancelled".into()),
        _ => Err(format!("{method} failed")),
    }
}

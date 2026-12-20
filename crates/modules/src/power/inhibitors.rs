//! The apps that block suspend or shutdown, from logind's `ListInhibitors`.

use gtk::gio;
use gtk::prelude::*;

/// One app that holds a block.
#[derive(Clone, Debug, PartialEq)]
pub struct Inhibitor {
    pub who: String,
    pub why: String,
    pub pid: u32,
}

/// One row of `ListInhibitors`: what, who, why, mode, uid, pid.
type Row = (String, String, String, String, u32, u32);

/// The apps that block suspend or shutdown, now. Empty when logind is missing.
pub async fn list() -> Vec<Inhibitor> {
    let res = async {
        let bus = gio::bus_get_future(gio::BusType::System).await?;
        bus.call_future(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "ListInhibitors",
            None,
            None,
            gio::DBusCallFlags::NONE,
            -1,
        )
        .await
    }
    .await;
    match res {
        Ok(reply) => blocking(reply.get::<(Vec<Row>,)>().map(|r| r.0).unwrap_or_default()),
        Err(e) => {
            eprintln!("ListInhibitors: {e}");
            Vec::new()
        }
    }
}

/// Keeps the blocks on sleep or shutdown. Delays only make logind wait a
/// little, like the shell's own lock before sleep: they stay out.
fn blocking(rows: Vec<Row>) -> Vec<Inhibitor> {
    let rows = rows
        .into_iter()
        .filter(|(what, who, _, mode, _, _)| mode == "block" && who != "nirikara" && what.split(':').any(|w| w == "sleep" || w == "shutdown"));
    let mut out: Vec<Inhibitor> = Vec::new();
    for (_, who, why, _, _, pid) in rows {
        // An app can hold one block for sleep and one for shutdown: show it once.
        if !out.iter().any(|i| i.who == who && i.why == why) {
            out.push(Inhibitor { who, why, pid });
        }
    }
    out
}

/// The app behind a block: its name in a desktop entry, its desktop id, or
/// the program of its process.
pub fn app(inhibitor: &Inhibitor) -> Option<gio::AppInfo> {
    let all = gio::AppInfo::all();
    let who = inhibitor.who.to_lowercase();
    let id = |a: &gio::AppInfo| a.id().map(|s| s.trim_end_matches(".desktop").to_lowercase()).unwrap_or_default();
    let by_name = all.iter().find(|a| a.name().to_lowercase() == who || id(a) == who || id(a).ends_with(&format!(".{who}")));
    by_name.cloned().or_else(|| {
        // /proc keeps 15 characters of a program name.
        let comm = std::fs::read_to_string(format!("/proc/{}/comm", inhibitor.pid)).ok()?;
        let comm = comm.trim().to_lowercase();
        all.into_iter().find(|a| {
            let exe = a.executable();
            let base = exe.as_deref().and_then(|e| e.file_name()).map(|b| b.to_string_lossy().to_lowercase()).unwrap_or_default();
            !base.is_empty() && base.chars().take(15).collect::<String>() == comm
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(what: &str, who: &str, mode: &str) -> Row {
        (what.into(), who.into(), "Because".into(), mode.into(), 1000, 42)
    }

    #[test]
    fn keeps_only_blocks_on_sleep_or_shutdown() {
        let rows = vec![
            row("sleep", "nirikara", "delay"),
            row("sleep", "nirikara", "block"),
            row("shutdown:sleep", "Firefox", "block"),
            row("sleep", "Firefox", "delay"),
            row("idle", "Videos", "block"),
            row("handle-lid-switch", "GNOME", "block"),
            row("shutdown", "Updates", "block"),
        ];
        let who: Vec<String> = blocking(rows).into_iter().map(|i| i.who).collect();
        assert_eq!(who, ["Firefox", "Updates"]);
    }

    #[test]
    fn shows_an_app_once() {
        let rows = vec![row("sleep", "Firefox", "block"), row("sleep", "Updates", "block"), row("shutdown", "Firefox", "block")];
        let who: Vec<String> = blocking(rows).into_iter().map(|i| i.who).collect();
        assert_eq!(who, ["Firefox", "Updates"]);
    }
}

//! The window of the app on a call, to focus it from the call pill.

use super::Call;
use nirikara_core::niri::Win;

/// The call's window: the one of its process, or of a parent process (a
/// browser records from a child process). Else, a window whose app id
/// matches the program or the app name. With several, the last focused.
pub fn find(windows: &[Win], call: &Call) -> Option<u64> {
    find_by(windows, &ancestors(call.pid), call)
}

fn find_by(windows: &[Win], pids: &[i32], call: &Call) -> Option<u64> {
    let last_focused = |ws: Vec<&Win>| ws.into_iter().max_by_key(|w| w.focused_at).map(|w| w.id);
    for pid in pids {
        let found = last_focused(windows.iter().filter(|w| w.pid == Some(*pid)).collect());
        if found.is_some() {
            return found;
        }
    }
    let names: Vec<&str> = call.binary.iter().map(String::as_str).chain([call.app.as_str()]).collect();
    let matches = |w: &&Win| w.app_id.as_deref().is_some_and(|id| names.iter().any(|n| same_app(id, n)));
    last_focused(windows.iter().filter(matches).collect())
}

/// `firefox` matches `firefox` and `org.mozilla.firefox`; `Google Chrome`
/// matches `google-chrome`.
fn same_app(app_id: &str, name: &str) -> bool {
    let (id, name) = (app_id.to_lowercase(), name.trim().to_lowercase().replace(' ', "-"));
    !name.is_empty() && (id == name || id.split(['.', '-', '_']).any(|w| w == name))
}

/// The process and up to 4 of its parents, from /proc. Not init.
fn ancestors(pid: Option<i32>) -> Vec<i32> {
    let mut pids = Vec::new();
    let mut next = pid;
    while let Some(pid) = next.filter(|p| *p > 1 && pids.len() < 5) {
        pids.push(pid);
        next = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok().and_then(|s| parent(&s));
    }
    pids
}

/// The parent pid in /proc/PID/stat: `pid (name) state ppid …`. The name can
/// hold spaces and parentheses, so read after the last ")".
fn parent(stat: &str) -> Option<i32> {
    stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(id: u64, app_id: &str, pid: i32, focused: u64) -> Win {
        Win { id, app_id: Some(app_id.into()), pid: Some(pid), focused_at: Some((focused, 0)), ..Default::default() }
    }

    fn call(app: &str, binary: Option<&str>) -> Call {
        Call { app: app.into(), binary: binary.map(String::from), ..Default::default() }
    }

    #[test]
    fn finds_the_window_by_pid_then_parent() {
        let windows = [win(1, "firefox", 100, 5), win(2, "org.gnome.Console", 200, 9)];
        let c = call("Something", None);
        assert_eq!(find_by(&windows, &[100], &c), Some(1));
        // A child process: its parent has the window.
        assert_eq!(find_by(&windows, &[150, 200], &c), Some(2));
        assert_eq!(find_by(&windows, &[150], &c), None);
    }

    #[test]
    fn finds_the_window_by_name() {
        let windows = [
            win(1, "org.mozilla.firefox", 1, 1),
            win(2, "google-chrome", 2, 1),
            win(3, "Zoom", 3, 1),
            win(4, "zoom", 4, 7),
        ];
        assert_eq!(find_by(&windows, &[], &call("Firefox", None)), Some(1));
        assert_eq!(find_by(&windows, &[], &call("Google Chrome", None)), Some(2));
        assert_eq!(find_by(&windows, &[], &call("Chromium input", Some("chrome"))), Some(2));
        // Two windows: the last focused one.
        assert_eq!(find_by(&windows, &[], &call("ZOOM", None)), Some(4));
        assert_eq!(find_by(&windows, &[], &call("parec", Some("parec"))), None);
        assert_eq!(find_by(&windows, &[], &call("", None)), None);
    }

    #[test]
    fn reads_the_parent_pid() {
        assert_eq!(parent("1234 (Web Content) S 1200 1234 1234 0 -1"), Some(1200));
        assert_eq!(parent("42 (a) b) R 7 42"), Some(7));
        assert_eq!(parent("garbage"), None);
    }
}

//! Run external commands without blocking the main loop.

use gtk::gio;
use gtk::prelude::*;

/// Runs a command and returns its stdout. Fails on a non-zero exit.
pub async fn run(args: &[&str]) -> Result<String, String> {
    if crate::is_fake() {
        return Err("fake mode".into());
    }
    let argv: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
    let proc = gio::Subprocess::newv(&argv, gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE)
        .map_err(|e| format!("{}: {e}", args[0]))?;
    let (out, err) = proc.communicate_utf8_future(None).await.map_err(|e| e.to_string())?;
    if proc.is_successful() {
        Ok(out.map(|s| s.to_string()).unwrap_or_default())
    } else {
        Err(err.map(|s| s.trim().to_string()).unwrap_or_default())
    }
}

/// Fire and forget: runs the command and logs a failure.
pub fn spawn(args: &[&str]) {
    if crate::is_fake() {
        return;
    }
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    gtk::glib::spawn_future_local(async move {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        if let Err(e) = run(&refs).await {
            eprintln!("{}: {e}", args.join(" "));
        }
    });
}

/// Calls `on_line` for each line the command prints, until it exits.
/// `on_line` returns `false` to stop the command (its owner is gone).
/// The command also stops when the current scope ends (its module stops).
pub fn watch_lines(args: &[&str], on_line: impl Fn(&str) -> bool + 'static) {
    watch_lines_then(args, on_line, || {});
}

/// Like [`watch_lines`], then calls `on_exit` when the command exits or cannot start.
pub fn watch_lines_then(args: &[&str], on_line: impl Fn(&str) -> bool + 'static, on_exit: impl FnOnce() + 'static) {
    if crate::is_fake() {
        return;
    }
    let proc = match subprocess(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}: {e}", args[0]);
            return on_exit();
        }
    };
    let stdout = gio::DataInputStream::new(&proc.stdout_pipe().expect("stdout is piped"));
    let p = proc.clone();
    crate::on_drop(move || p.force_exit());
    crate::spawn(async move {
        while let Ok(line) = stdout.read_line_utf8_future(gtk::glib::Priority::DEFAULT).await {
            match line {
                Some(line) if on_line(&line) => {}
                Some(_) => return proc.force_exit(),
                None => break,
            }
        }
        on_exit();
    });
}

/// Starts a long-running command with its stdout piped. It dies with the shell,
/// even after a crash: without this, each shell exit left a `pactl subscribe`
/// behind, until PulseAudio refused clients.
pub fn subprocess(args: &[&str]) -> Result<gio::Subprocess, gtk::glib::Error> {
    let mut args: Vec<&str> = args.to_vec();
    if gtk::glib::find_program_in_path("setpriv").is_some() {
        args.splice(0..0, ["setpriv", "--pdeathsig", "TERM", "--"]);
    }
    let argv: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
    gio::Subprocess::newv(&argv, gio::SubprocessFlags::STDOUT_PIPE)
}

/// True when GNOME Settings is installed. The shell links to its panels for what
/// it does not set itself (users, printers…).
pub fn has_gnome_settings() -> bool {
    gtk::glib::find_program_in_path("gnome-control-center").is_some()
}

/// Opens a GNOME Settings panel: "wifi", or "system users" for a sub-page.
pub fn open_gnome_settings(panel: &str) {
    if crate::is_fake() {
        return eprintln!("fake mode: GNOME Settings not opened ({panel})");
    }
    // Outside GNOME, GNOME Settings hides some panels.
    let mut argv = vec!["env", "XDG_CURRENT_DESKTOP=GNOME", "gnome-control-center"];
    argv.extend(panel.split(' '));
    nirikara_plugin::launch::command(&argv);
}

//! Gamma tables, with wlr-gamma-control-unstable-v1. GTK does not expose this
//! protocol, so it uses its own Wayland connection, read in its own thread.
//! When a gamma control is destroyed, niri gives the output its own gamma back.
//! `stop` does that for every output, and ends the thread.

use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::os::fd::AsFd;
use std::sync::{Arc, Mutex};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_callback::WlCallback, wl_output::WlOutput, wl_registry};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_wlr::gamma_control::v1::client::zwlr_gamma_control_manager_v1::ZwlrGammaControlManagerV1;
use wayland_protocols_wlr::gamma_control::v1::client::zwlr_gamma_control_v1::{self, ZwlrGammaControlV1};

/// Red, green and blue at about 2700 K, GNOME's default Night Light temperature.
const WARM: [f64; 3] = [1.0, 0.71, 0.45];

pub struct Gamma {
    conn: Connection,
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    qh: QueueHandle<State>,
    manager: ZwlrGammaControlManagerV1,
    on: bool,
    stopped: bool,
    outputs: Vec<Output>,
}

/// An output, by its registry name, and its gamma control while Night Light is on.
struct Output {
    name: u32,
    output: WlOutput,
    control: Option<ZwlrGammaControlV1>,
}

struct State(Arc<Mutex<Inner>>);

impl Inner {
    fn add(&mut self, name: u32, output: WlOutput) {
        let control = self.on.then(|| self.manager.get_gamma_control(&output, &self.qh, ()));
        self.outputs.push(Output { name, output, control });
    }
}

impl Gamma {
    pub fn start() -> Result<Self, String> {
        let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
        let qh = queue.handle();
        let manager = globals.bind(&qh, 1..=1, ()).map_err(|e| e.to_string())?;
        let mut inner = Inner { qh: qh.clone(), manager, on: false, stopped: false, outputs: Vec::new() };
        globals.contents().with_list(|list| {
            for g in list.iter().filter(|g| g.interface == WlOutput::interface().name) {
                inner.add(g.name, globals.registry().bind(g.name, g.version.min(4), &qh, ()));
            }
        });
        let inner = Arc::new(Mutex::new(inner));
        let mut state = State(inner.clone());
        std::thread::spawn(move || {
            while queue.blocking_dispatch(&mut state).is_ok() && !state.0.lock().expect("not poisoned").stopped {}
        });
        Ok(Self { conn, inner })
    }

    /// Turns the warm gamma on or off, on every output.
    pub fn set(&self, on: bool) {
        let mut inner = self.inner.lock().expect("not poisoned");
        if inner.stopped || inner.on == on {
            return;
        }
        inner.on = on;
        let Inner { qh, manager, outputs, .. } = &mut *inner;
        for o in outputs {
            match o.control.take() {
                Some(c) => c.destroy(),
                None if on => o.control = Some(manager.get_gamma_control(&o.output, qh, ())),
                None => {}
            }
        }
        if let Err(e) = self.conn.flush() {
            eprintln!("night light: {e}");
        }
    }

    /// Gives every output its own gamma back, and ends the thread. Run when
    /// the module stops, so the screens do not stay warm without a tile.
    pub fn stop(&self) {
        self.set(false);
        let mut inner = self.inner.lock().expect("not poisoned");
        if inner.stopped {
            return;
        }
        inner.stopped = true;
        for o in inner.outputs.drain(..) {
            if o.output.version() >= 3 {
                o.output.release();
            }
        }
        inner.manager.destroy();
        // The thread waits for an event: this one wakes it, and it sees `stopped`.
        self.conn.display().sync(&inner.qh, ());
        if let Err(e) = self.conn.flush() {
            eprintln!("night light: {e}");
        }
    }
}

/// The three ramps, red then green then blue, `size` values each.
fn ramps(size: usize) -> Vec<u16> {
    let last = size.saturating_sub(1).max(1) as f64;
    WARM.iter().flat_map(|m| (0..size).map(move |i| (i as f64 / last * m * 65535.0).round() as u16)).collect()
}

/// The ramps in an unlinked file, to send its fd.
fn ramps_file(size: u32) -> std::io::Result<File> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let path = dir.join(format!("nirikara-gamma-{}", std::process::id()));
    let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&path)?;
    std::fs::remove_file(&path)?;
    let bytes: Vec<u8> = ramps(size as usize).iter().flat_map(|v| v.to_ne_bytes()).collect();
    file.write_all(&bytes)?;
    file.seek(SeekFrom::Start(0))?;
    Ok(file)
}

impl Dispatch<ZwlrGammaControlV1, ()> for State {
    fn event(
        _: &mut Self,
        control: &ZwlrGammaControlV1,
        event: zwlr_gamma_control_v1::Event,
        _: &(),
        conn: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_gamma_control_v1::Event::GammaSize { size } => match ramps_file(size) {
                Ok(file) => control.set_gamma(file.as_fd()),
                Err(e) => eprintln!("night light: {e}"),
            },
            // Another app holds this output's gamma, or the output is gone.
            zwlr_gamma_control_v1::Event::Failed => eprintln!("night light: an output refused the gamma"),
            _ => {}
        }
        let _ = conn.flush();
    }
}

/// Outputs that come and go while the shell runs.
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let mut inner = state.0.lock().expect("not poisoned");
        if inner.stopped {
            return;
        }
        match event {
            wl_registry::Event::Global { name, interface, version } if interface == WlOutput::interface().name => {
                inner.add(name, registry.bind(name, version.min(4), qh, ()));
            }
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(i) = inner.outputs.iter().position(|o| o.name == name) {
                    let o = inner.outputs.remove(i);
                    if let Some(c) = o.control {
                        c.destroy();
                    }
                    if o.output.version() >= 3 {
                        o.output.release();
                    }
                }
            }
            _ => {}
        }
        let _ = conn.flush();
    }
}

macro_rules! ignore {
    ($($t:ty, $d:ty);*) => {$(
        impl Dispatch<$t, $d> for State {
            fn event(_: &mut Self, _: &$t, _: <$t as Proxy>::Event, _: &$d, _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
ignore!(WlOutput, (); ZwlrGammaControlManagerV1, (); WlCallback, ());

#[cfg(test)]
mod tests {
    #[test]
    fn ramps_go_from_black_to_warm_white() {
        let r = super::ramps(256);
        assert_eq!(r.len(), 3 * 256);
        assert_eq!((r[0], r[255]), (0, 65535));
        assert_eq!(r[511], (0.71 * 65535.0f64).round() as u16);
        assert_eq!(r[767], (0.45 * 65535.0f64).round() as u16);
    }
}

//! Gamma tables, with wlr-gamma-control-unstable-v1. GTK does not expose this
//! protocol, so it uses its own Wayland connection, read in its own thread.
//! When a gamma control is destroyed, niri gives the output its own gamma back.
//! `stop` does that for every output, and ends the thread. `Fade` turns it on
//! and off slowly, on the GTK main loop.

use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::os::fd::AsFd;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_callback::WlCallback, wl_output::WlOutput, wl_registry};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_wlr::gamma_control::v1::client::zwlr_gamma_control_manager_v1::ZwlrGammaControlManagerV1;
use wayland_protocols_wlr::gamma_control::v1::client::zwlr_gamma_control_v1::{self, ZwlrGammaControlV1};

/// Red, green and blue of a light at `kelvin`, from 0 to 1. Tanner Helland's
/// fit of the black body colors; 6500 K is about white.
pub fn rgb(kelvin: u32) -> [f64; 3] {
    let t = kelvin.clamp(1000, 6500) as f64 / 100.0;
    let green = 99.470_802_586_1 * t.ln() - 161.119_568_166_1;
    let blue = if t <= 19.0 { 0.0 } else { 138.517_731_223_1 * (t - 10.0).ln() - 305.044_792_730_7 };
    [1.0, (green / 255.0).clamp(0.0, 1.0), (blue / 255.0).clamp(0.0, 1.0)]
}

pub struct Gamma {
    conn: Connection,
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    qh: QueueHandle<State>,
    manager: ZwlrGammaControlManagerV1,
    kelvin: u32,
    /// How warm, from 0 (each output's own gamma) to 1 (`kelvin`).
    strength: f64,
    stopped: bool,
    outputs: Vec<Output>,
}

/// An output, by its registry name, and its gamma control while Night Light is on.
struct Output {
    name: u32,
    output: WlOutput,
    control: Option<ZwlrGammaControlV1>,
    /// The size of its ramps, once niri has sent it.
    size: Option<u32>,
}

struct State(Arc<Mutex<Inner>>);

impl Inner {
    fn add(&mut self, name: u32, output: WlOutput) {
        let control = (self.strength > 0.0).then(|| self.manager.get_gamma_control(&output, &self.qh, ()));
        self.outputs.push(Output { name, output, control, size: None });
    }
}

impl Gamma {
    pub fn start() -> Result<Self, String> {
        let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
        let qh = queue.handle();
        let manager = globals.bind(&qh, 1..=1, ()).map_err(|e| e.to_string())?;
        let mut inner = Inner { qh: qh.clone(), manager, kelvin: 6500, strength: 0.0, stopped: false, outputs: Vec::new() };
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

    /// Makes every output warm, at `kelvin` and `strength`. At strength 0, each
    /// output gets its own gamma back.
    pub fn set(&self, kelvin: u32, strength: f64) {
        let mut inner = self.inner.lock().expect("not poisoned");
        if inner.stopped || (inner.kelvin, inner.strength) == (kelvin, strength) {
            return;
        }
        (inner.kelvin, inner.strength) = (kelvin, strength);
        let Inner { qh, manager, outputs, .. } = &mut *inner;
        for o in outputs {
            match (strength > 0.0, o.control.take()) {
                (false, Some(c)) => {
                    c.destroy();
                    o.size = None;
                }
                (false, None) => {}
                // niri sends the size, then the ramps go.
                (true, None) => o.control = Some(manager.get_gamma_control(&o.output, qh, ())),
                (true, Some(c)) => {
                    if let Some(size) = o.size {
                        send(&c, size, kelvin, strength);
                    }
                    o.control = Some(c);
                }
            }
        }
        if let Err(e) = self.conn.flush() {
            eprintln!("night light: {e}");
        }
    }

    /// Gives every output its own gamma back, and ends the thread. Run when
    /// the module stops, so the screens do not stay warm without a tile.
    pub fn stop(&self) {
        self.set(6500, 0.0);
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
fn ramps(size: usize, kelvin: u32, strength: f64) -> Vec<u16> {
    let last = size.saturating_sub(1).max(1) as f64;
    let rgb = rgb(kelvin).map(|m| 1.0 - (1.0 - m) * strength);
    rgb.into_iter().flat_map(|m| (0..size).map(move |i| (i as f64 / last * m * 65535.0).round() as u16)).collect()
}

fn send(control: &ZwlrGammaControlV1, size: u32, kelvin: u32, strength: f64) {
    match ramps_file(size, kelvin, strength) {
        Ok(file) => control.set_gamma(file.as_fd()),
        Err(e) => eprintln!("night light: {e}"),
    }
}

/// The ramps in an unlinked file, to send its fd.
fn ramps_file(size: u32, kelvin: u32, strength: f64) -> std::io::Result<File> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let path = dir.join(format!("nirikara-gamma-{}", std::process::id()));
    let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&path)?;
    std::fs::remove_file(&path)?;
    let bytes: Vec<u8> = ramps(size as usize, kelvin, strength).iter().flat_map(|v| v.to_ne_bytes()).collect();
    file.write_all(&bytes)?;
    file.seek(SeekFrom::Start(0))?;
    Ok(file)
}

impl Dispatch<ZwlrGammaControlV1, ()> for State {
    fn event(
        state: &mut Self,
        control: &ZwlrGammaControlV1,
        event: zwlr_gamma_control_v1::Event,
        _: &(),
        conn: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_gamma_control_v1::Event::GammaSize { size } => {
                let mut inner = state.0.lock().expect("not poisoned");
                let (kelvin, strength) = (inner.kelvin, inner.strength);
                // A control destroyed since then has no output any more: skip it.
                if let Some(o) = inner.outputs.iter_mut().find(|o| o.control.as_ref() == Some(control)) {
                    o.size = Some(size);
                    send(control, size, kelvin, strength);
                }
            }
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

/// How long Night Light takes to turn on or off.
const FADE: Duration = Duration::from_millis(2500);
/// One step of the fade: about 30 frames a second.
const STEP: Duration = Duration::from_millis(33);

/// Turns the gamma on and off slowly. A new temperature applies at once.
pub struct Fade {
    gamma: Gamma,
    kelvin: Cell<u32>,
    /// Where the fade is, from 0 (off) to 1 (on), and where it goes.
    shown: Cell<f64>,
    target: Cell<f64>,
    timer: RefCell<Option<gtk::glib::SourceId>>,
}

impl Fade {
    pub fn new(gamma: Gamma) -> Rc<Self> {
        Rc::new(Self { gamma, kelvin: Cell::new(6500), shown: Cell::new(0.0), target: Cell::new(0.0), timer: RefCell::default() })
    }

    /// Fades to `kelvin`, or back to each output's own gamma (`None`).
    pub fn set(self: &Rc<Self>, kelvin: Option<u32>) {
        if let Some(k) = kelvin {
            self.kelvin.set(k);
        }
        self.target.set(if kelvin.is_some() { 1.0 } else { 0.0 });
        self.apply();
        if self.timer.borrow().is_some() || self.shown.get() == self.target.get() {
            return;
        }
        let me = Rc::downgrade(self);
        let id = gtk::glib::timeout_add_local(STEP, move || {
            let Some(me) = me.upgrade() else { return gtk::glib::ControlFlow::Break };
            let step = STEP.as_secs_f64() / FADE.as_secs_f64();
            let (shown, target) = (me.shown.get(), me.target.get());
            me.shown.set(if shown < target { (shown + step).min(target) } else { (shown - step).max(target) });
            me.apply();
            if me.shown.get() != me.target.get() {
                return gtk::glib::ControlFlow::Continue;
            }
            me.timer.take();
            gtk::glib::ControlFlow::Break
        });
        *self.timer.borrow_mut() = Some(id);
    }

    fn apply(&self) {
        self.gamma.set(self.kelvin.get(), ease(self.shown.get()));
    }

    /// Gives every output its own gamma back at once, and ends the thread.
    pub fn stop(&self) {
        if let Some(id) = self.timer.take() {
            id.remove();
        }
        self.gamma.stop();
    }
}

/// Slow at the start and the end, like GNOME's fades.
fn ease(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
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
        let r = super::ramps(256, 2700, 1.0);
        assert_eq!(r.len(), 3 * 256);
        assert_eq!((r[0], r[255]), (0, 65535));
        assert!(r[511] < 50000 && r[767] < r[511]);
    }

    #[test]
    fn strength_zero_is_the_own_gamma_and_the_fade_is_smooth() {
        let r = super::ramps(256, 2700, 0.0);
        assert!((0..3).all(|c| r[c * 256 + 255] == 65535));
        assert_eq!((super::ease(0.0), super::ease(0.5), super::ease(1.0)), (0.0, 0.5, 1.0));
    }

    #[test]
    fn lower_is_warmer() {
        let [_, g, b] = super::rgb(6500);
        assert!(g > 0.98 && b > 0.97);
        let [_, g1, b1] = super::rgb(4000);
        let [_, g2, b2] = super::rgb(2000);
        assert!(g2 < g1 && b2 < b1);
    }
}

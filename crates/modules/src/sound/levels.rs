//! Bass, mid and high levels of what the speakers play, for the media bars and
//! the sound glow. `parec` records the default output's monitor: 8 kHz mono
//! floats, read in chunks of about 33 ms. Nothing is stored; only three levels
//! come out. One recorder for the whole shell, running while someone wants it.

use gtk::glib;
use gtk::prelude::*;
use niri_shell_core::{Observable, cmd};
use std::cell::RefCell;
use std::collections::HashSet;
use std::f32::consts::TAU;
use std::rc::Rc;

const RATE: f32 = 8000.0;
/// 264 samples: about 33 ms, so about 30 updates a second.
const CHUNK: usize = 264 * 4;

/// Splits a signal in three bands with two one-pole low-pass filters:
/// below 250 Hz, 250 Hz to 2 kHz, above 2 kHz.
#[derive(Default)]
pub struct Bands {
    low: f32,
    mid: f32,
    shown: [f32; 3],
}

impl Bands {
    /// Levels from 0 to 1 for one chunk. They rise at once and fall slowly.
    pub fn process(&mut self, samples: &[f32]) -> [f32; 3] {
        let a = |fc: f32| 1.0 - (-TAU * fc / RATE).exp();
        let (a_low, a_mid) = (a(250.0), a(2000.0));
        let mut sum = [0.0f32; 3];
        for &x in samples {
            self.low += a_low * (x - self.low);
            self.mid += a_mid * (x - self.mid);
            let bands = [self.low, self.mid - self.low, x - self.mid];
            sum.iter_mut().zip(bands).for_each(|(s, b)| *s += b * b);
        }
        let n = samples.len().max(1) as f32;
        // Highs carry less energy: give them a small boost.
        let gain = [1.0, 1.4, 2.5];
        for i in 0..3 {
            let rms = (sum[i] / n).sqrt() * gain[i];
            // -50 dB is an empty bar, -10 dB a full one.
            let level = ((20.0 * rms.max(1e-6).log10() + 50.0) / 40.0).clamp(0.0, 1.0);
            self.shown[i] = level.max(self.shown[i] * 0.85);
        }
        self.shown
    }
}

pub struct Levels {
    pub bands: Rc<Observable<[f32; 3]>>,
    proc: RefCell<Option<gtk::gio::Subprocess>>,
    timer: RefCell<Option<glib::SourceId>>,
    wanted: RefCell<HashSet<&'static str>>,
}

thread_local! {
    static SHARED: Rc<Levels> = Rc::new(Levels {
        bands: Observable::new([0.0; 3]),
        proc: RefCell::new(None),
        timer: RefCell::new(None),
        wanted: RefCell::new(HashSet::new()),
    });
}

/// The shell's one level meter.
pub fn shared() -> Rc<Levels> {
    SHARED.with(Rc::clone)
}

impl Levels {
    /// `who` ("media", "glow") wants the levels, or not anymore. The recorder
    /// runs while anyone wants them.
    pub fn want(self: &Rc<Self>, who: &'static str, on: bool) {
        let mut wanted = self.wanted.borrow_mut();
        match on {
            true => wanted.insert(who),
            false => wanted.remove(who),
        };
        let any = !wanted.is_empty();
        drop(wanted);
        match any {
            true => self.start(),
            false => self.stop(),
        }
    }

    /// Starts reading the levels, if not already running.
    fn start(self: &Rc<Self>) {
        if self.proc.borrow().is_some() || self.timer.borrow().is_some() {
            return;
        }
        let args = [
            "parec",
            "--device=@DEFAULT_MONITOR@",
            "--format=float32le",
            "--rate=8000",
            "--channels=1",
            "--latency-msec=30",
        ];
        let proc = (!niri_shell_core::is_fake() && glib::find_program_in_path("parec").is_some())
            .then(|| cmd::subprocess(&args).ok())
            .flatten();
        let Some(proc) = proc else { return self.start_calm() };
        let stdout = proc.stdout_pipe().expect("stdout is piped");
        self.proc.replace(Some(proc));
        let (bands, weak) = (self.bands.clone(), Rc::downgrade(self));
        glib::spawn_future_local(async move {
            let mut meter = Bands::default();
            let mut buf = Vec::new();
            while let Ok(bytes) = stdout.read_bytes_future(CHUNK, glib::Priority::DEFAULT).await {
                if bytes.is_empty() || weak.upgrade().is_none() {
                    break;
                }
                buf.extend_from_slice(&bytes);
                let whole = buf.len() / 4 * 4;
                let samples: Vec<f32> =
                    buf[..whole].chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
                buf.drain(..whole);
                bands.set(meter.process(&samples));
            }
        });
    }

    /// Without `parec` (or in the gallery): a calm motion, not tied to the sound.
    fn start_calm(&self) {
        let bands = self.bands.clone();
        let start = std::time::Instant::now();
        let id = glib::timeout_add_local(std::time::Duration::from_millis(33), move || {
            let t = start.elapsed().as_secs_f32();
            bands.set([0.0, 1.3, 2.1].map(|phase| 0.35 + 0.3 * (t * 3.0 + phase).sin()));
            glib::ControlFlow::Continue
        });
        self.timer.replace(Some(id));
    }

    fn stop(&self) {
        if let Some(p) = self.proc.take() {
            p.force_exit();
        }
        if let Some(id) = self.timer.take() {
            id.remove();
        }
        self.bands.set([0.0; 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(freq: f32) -> Vec<f32> {
        (0..2000).map(|i| 0.3 * (TAU * freq * i as f32 / RATE).sin()).collect()
    }

    #[test]
    fn each_band_hears_its_tone() {
        let level = |freq| {
            let mut b = Bands::default();
            b.process(&tone(freq));
            b.process(&tone(freq))
        };
        let bass = level(80.0);
        let high = level(3000.0);
        assert!(bass[0] > bass[2], "{bass:?}");
        assert!(high[2] > high[0], "{high:?}");
        assert_eq!(Bands::default().process(&[0.0; 264]), [0.0; 3]);
    }
}

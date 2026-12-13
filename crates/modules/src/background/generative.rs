//! The generative background's inputs: the colors in OKLab, and where the blobs
//! and waves are at a given time. The GPU draws it (see `generative.frag`).

use std::f64::consts::TAU;

pub const MAX_COLORS: usize = 6;
/// Speed 1.0 in the config: one blob crosses the screen in a few minutes.
const TIME_SCALE: f64 = 0.35;

/// What the config asks for, ready for the shader.
#[derive(Clone, PartialEq, Debug)]
pub struct Params {
    /// OKLab, so mixes stay bright instead of going grey.
    pub colors: Vec<[f32; 3]>,
    pub swirl: f32,
    pub speed: f64,
}

impl Params {
    /// Colors as `#rrggbb`; invalid ones are skipped. Fewer than 2 falls back to greys.
    pub fn new(colors: &[String], swirl: f64, speed: f64) -> Self {
        let mut colors: Vec<[f32; 3]> = colors
            .iter()
            .filter_map(|c| parse_hex(c))
            .map(|c| oklab(srgb_to_linear(c)).map(|v| v as f32))
            .take(MAX_COLORS)
            .collect();
        if colors.len() < 2 {
            colors = vec![oklab([0.2; 3]).map(|v| v as f32), oklab([0.5; 3]).map(|v| v as f32)];
        }
        Self { colors, swirl: swirl.clamp(0.0, 2.0) as f32, speed: speed.clamp(0.0, 10.0) }
    }
}

/// The moving parts at one moment.
pub struct Frame {
    pub top: Vec<[f32; 2]>,
    pub bottom: Vec<[f32; 2]>,
    pub phase: [f32; 4],
    pub wave: f32,
}

/// Wall-clock time drives it, so the lock screen and the desktop show the same frame.
pub fn now(p: &Params) -> Frame {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64();
    frame(p, secs * p.speed * TIME_SCALE)
}

/// Phases are computed here in f64 and wrapped, so the GPU's f32 math stays precise.
pub fn frame(p: &Params, t: f64) -> Frame {
    let wrap = |v: f64| v.rem_euclid(TAU) as f32;
    let centers = |seed: f64| -> Vec<[f32; 2]> {
        (0..p.colors.len())
            .map(|i| {
                let (i, ph) = (i as f64, i as f64 * 2.399 + seed);
                let x = 0.5 + 0.5 * (0.11 * t * (1.0 + 0.13 * i) + ph).sin();
                let y = 0.5 + 0.5 * (0.09 * t * (1.0 + 0.17 * i) + ph * 1.7).cos();
                [x as f32, y as f32]
            })
            .collect()
    };
    Frame {
        top: centers(0.0),
        bottom: centers(3.1),
        phase: [wrap(0.3 * t), wrap(0.4 * t), wrap(0.25 * t), wrap(0.35 * t)],
        wave: wrap(0.2 * t),
    }
}

fn parse_hex(s: &str) -> Option<[f64; 3]> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|v| v as f64 / 255.0);
    Some([c(0)?, c(2)?, c(4)?])
}

fn srgb_to_linear(c: [f64; 3]) -> [f64; 3] {
    c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) })
}

/// Björn Ottosson's OKLab. The shader has the way back.
fn oklab([r, g, b]: [f64; 3]) -> [f64; 3] {
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_is_oklab_white() {
        let [l, a, b] = oklab(srgb_to_linear([1.0, 1.0, 1.0]));
        assert!((l - 1.0).abs() < 1e-4 && a.abs() < 1e-4 && b.abs() < 1e-4);
    }

    #[test]
    fn params_skip_bad_colors_and_cap_the_count() {
        let p = Params::new(&["#f8c825".into(), "bad".into(), "#3d82e0".into()], 5.0, 1.0);
        assert_eq!(p.colors.len(), 2);
        assert_eq!(p.swirl, 2.0);
        let many = vec!["#000000".to_string(); 9];
        assert_eq!(Params::new(&many, 1.0, 1.0).colors.len(), MAX_COLORS);
    }

    #[test]
    fn frames_move_and_stay_in_range() {
        let p = Params::new(&["#f8c825".into(), "#3d82e0".into()], 1.0, 1.0);
        let (a, b) = (frame(&p, 1.7e9), frame(&p, 1.7e9 + 5.0));
        assert_ne!(a.top, b.top);
        assert!(a.top.iter().chain(&a.bottom).flatten().all(|v| (0.0..=1.0).contains(v)));
        assert!(a.phase.iter().all(|v| (0.0..=std::f32::consts::TAU).contains(v)));
    }
}

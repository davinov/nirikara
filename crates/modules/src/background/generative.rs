//! The generative background's inputs: the colors in OKLab, and where the blobs
//! and waves are at a given time. The GPU draws it (see `generative.frag`).

use std::f64::consts::TAU;

pub const MAX_COLORS: usize = 6;
/// The glass pattern's hexagons. Keep in sync with `u_hex` in the shader.
pub const HEXAGONS: usize = 5;
/// Speed 1.0 in the config: one blob crosses the screen in a few minutes.
const TIME_SCALE: f64 = 0.35;

/// What the config asks for, ready for the shader.
#[derive(Clone, PartialEq, Debug)]
pub struct Params {
    /// OKLab, so mixes stay bright instead of going grey.
    pub colors: Vec<[f32; 3]>,
    pub swirl: f32,
    pub speed: f64,
    /// Glass hexagons instead of the fold.
    pub glass: bool,
}

impl Params {
    /// Colors as `#rrggbb`; invalid ones are skipped. Fewer than 2 falls back to greys.
    pub fn new(colors: &[String], swirl: f64, speed: f64, glass: bool) -> Self {
        let mut colors: Vec<[f32; 3]> = colors
            .iter()
            .filter_map(|c| parse_hex(c))
            .map(|c| oklab(srgb_to_linear(c)).map(|v| v as f32))
            .take(MAX_COLORS)
            .collect();
        if colors.len() < 2 {
            colors = vec![oklab([0.2; 3]).map(|v| v as f32), oklab([0.5; 3]).map(|v| v as f32)];
        }
        Self { colors, swirl: swirl.clamp(0.0, 2.0) as f32, speed: speed.clamp(0.0, 10.0), glass }
    }
}

/// The moving parts at one moment.
pub struct Frame {
    pub top: Vec<[f32; 2]>,
    pub bottom: Vec<[f32; 2]>,
    pub phase: [f32; 4],
    pub wave: f32,
    /// Each hexagon: center x and y (0..1, x is scaled by the aspect), radius, angle.
    pub hex: [[f32; 4]; HEXAGONS],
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
        hex: hexagons(t),
    }
}

/// Hexagons spread over the screen, from the back to the front (the shader
/// draws the back ones fainter and softer). Each drifts on a small loop, the
/// front ones farther, and turns back and forth.
fn hexagons(t: f64) -> [[f32; 4]; HEXAGONS] {
    // x, y, radius, angle at rest.
    const REST: [[f64; 4]; HEXAGONS] = [
        [0.80, 0.25, 0.13, 0.30],
        [0.22, 0.20, 0.15, 0.05],
        [0.62, 0.70, 0.18, 0.55],
        [0.12, 0.68, 0.21, 0.20],
        [0.45, 0.40, 0.24, 0.40],
    ];
    std::array::from_fn(|i| {
        let [x, y, r, a] = REST[i];
        let (ph, near) = (i as f64 * 2.399, 0.5 + i as f64 / (HEXAGONS - 1) as f64);
        let x = x + 0.05 * near * (0.07 * t + ph).sin();
        let y = y + 0.05 * near * (0.05 * t + ph * 1.3).cos();
        let a = a + 0.25 * (0.04 * t + ph).sin();
        [x as f32, y as f32, r as f32, a.rem_euclid(TAU) as f32]
    })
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
        let p = Params::new(&["#f8c825".into(), "bad".into(), "#3d82e0".into()], 5.0, 1.0, false);
        assert_eq!(p.colors.len(), 2);
        assert_eq!(p.swirl, 2.0);
        let many = vec!["#000000".to_string(); 9];
        assert_eq!(Params::new(&many, 1.0, 1.0, false).colors.len(), MAX_COLORS);
    }

    #[test]
    fn frames_move_and_stay_in_range() {
        let p = Params::new(&["#f8c825".into(), "#3d82e0".into()], 1.0, 1.0, true);
        let (a, b) = (frame(&p, 1.7e9), frame(&p, 1.7e9 + 5.0));
        assert_ne!(a.top, b.top);
        assert_ne!(a.hex, b.hex);
        assert!(a.top.iter().chain(&a.bottom).flatten().all(|v| (0.0..=1.0).contains(v)));
        assert!(a.phase.iter().all(|v| (0.0..=std::f32::consts::TAU).contains(v)));
    }
}

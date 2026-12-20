//! The generative background's inputs: the colors in OKLab, and where the blobs
//! and waves are at a given time. The GPU draws it (see `generative.frag`).

use std::f64::consts::TAU;

/// Keep in sync with the arrays in the shader.
pub const MAX_COLORS: usize = 12;
/// The glass pattern's hexagons, at most. Keep in sync with `u_hex` in the shader.
pub const MAX_HEXAGONS: usize = 7;
/// Speed 1.0 in the config: one blob crosses the screen in a few minutes.
const TIME_SCALE: f64 = 0.35;

/// What the config asks for, ready for the shader.
#[derive(Clone, PartialEq, Debug)]
pub struct Params {
    /// OKLab, so mixes stay bright instead of going grey.
    pub colors: Vec<[f32; 3]>,
    pub swirl: f32,
    pub speed: f64,
    /// Glass hexagons instead of the fold: how many (0 for the fold), and their size.
    pub hexagons: usize,
    pub size: f64,
    /// Stripes instead of the fold: 0 none, 1 up and down, 2 across.
    pub stripes: i32,
    /// A custom fragment shader's source, ready to compile. None: the built-in one.
    pub shader: Option<String>,
}

impl Params {
    /// Colors as `#rrggbb`; invalid ones are skipped. Fewer than 2 falls back to greys.
    /// `hexagons` 0 draws the fold; otherwise 3 to 7 glass hexagons.
    pub fn new(colors: &[String], swirl: f64, speed: f64, hexagons: u32, size: f64) -> Self {
        let mut colors: Vec<[f32; 3]> = colors
            .iter()
            .filter_map(|c| parse_hex(c))
            .map(|c| oklab(srgb_to_linear(c)).map(|v| v as f32))
            .take(MAX_COLORS)
            .collect();
        if colors.len() < 2 {
            colors = vec![oklab([0.2; 3]).map(|v| v as f32), oklab([0.5; 3]).map(|v| v as f32)];
        }
        Self {
            colors,
            swirl: swirl.clamp(0.0, 2.0) as f32,
            speed: speed.clamp(0.0, 10.0),
            hexagons: if hexagons == 0 { 0 } else { (hexagons as usize).clamp(3, MAX_HEXAGONS) },
            size: size.clamp(0.5, 1.5),
            stripes: 0,
            shader: None,
        }
    }
}

/// Reads a custom fragment shader. It may leave out `#version`: then it is GLSL 330 core.
pub fn read_shader(path: &str) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    if text.contains('\0') {
        return Err("the file has a NUL byte".into());
    }
    Ok(if text.trim_start().starts_with("#version") { text } else { format!("#version 330 core\n{text}") })
}

/// The moving parts at one moment.
pub struct Frame {
    pub top: Vec<[f32; 2]>,
    pub bottom: Vec<[f32; 2]>,
    pub phase: [f32; 4],
    pub wave: f32,
    /// Each hexagon, back to front: center x and y (0..1, x is scaled by the
    /// aspect), radius, angle. Only the first `Params::hexagons` are drawn.
    pub hex: [[f32; 4]; MAX_HEXAGONS],
    /// How far each layer of stripes has drifted, in stripes. It wraps at
    /// `STRIPES_PERIOD`, where the shader's pattern repeats, so it never jumps.
    pub stripes: [f32; 3],
    /// Seconds times the speed, for custom shaders. It wraps every hour, so f32 stays precise.
    pub time: f32,
}

/// The stripes repeat after this many. Keep in sync with the shader.
const STRIPES_PERIOD: f64 = 256.0;

/// Wall-clock time drives it, so the lock screen and the desktop show the same frame.
pub fn now(p: &Params) -> Frame {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64();
    Frame { time: (secs * p.speed).rem_euclid(3600.0) as f32, ..frame(p, secs * p.speed * TIME_SCALE) }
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
        hex: hexagons(p.hexagons, p.size, t),
        // Each layer drifts at its own speed, the middle one the other way.
        stripes: [0.057, -0.091, 0.125].map(|v| (v * t).rem_euclid(STRIPES_PERIOD) as f32),
        time: 0.0,
    }
}

/// `n` hexagons spread over the screen, from the back to the front (the shader
/// draws the back ones fainter and softer). They sit on a spiral: the front ones
/// near the middle, the back ones around. Each drifts on a small loop, the front
/// ones farther, and turns back and forth.
fn hexagons(n: usize, size: f64, t: f64) -> [[f32; 4]; MAX_HEXAGONS] {
    // Fewer hexagons are bigger, so they cover about as much.
    let scale = size * (5.0 / n.max(1) as f64).sqrt();
    std::array::from_fn(|i| {
        if i >= n {
            return [0.0; 4];
        }
        let near = i as f64 / (n - 1).max(1) as f64;
        let spot = (n - 1 - i) as f64;
        let (dist, turn) = (0.42 * ((spot + 0.5) / n as f64).sqrt(), spot * 2.399 + 0.6);
        let ph = i as f64 * 2.399;
        let x = 0.5 + dist * turn.cos() + 0.05 * (0.5 + near) * (0.07 * t + ph).sin();
        let y = 0.5 + dist * turn.sin() + 0.05 * (0.5 + near) * (0.05 * t + ph * 1.3).cos();
        let r = scale * (0.13 + 0.11 * near);
        let a = i as f64 * 0.7 + 0.25 * (0.04 * t + ph).sin();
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
        let p = Params::new(&["#f8c825".into(), "bad".into(), "#3d82e0".into()], 5.0, 1.0, 0, 1.0);
        assert_eq!(p.colors.len(), 2);
        assert_eq!(p.swirl, 2.0);
        let many = vec!["#000000".to_string(); 15];
        assert_eq!(Params::new(&many, 1.0, 1.0, 0, 1.0).colors.len(), MAX_COLORS);
        assert_eq!(Params::new(&many, 1.0, 1.0, 20, 1.0).hexagons, MAX_HEXAGONS);
    }

    #[test]
    fn custom_shaders_get_a_version() {
        let dir = std::env::temp_dir().join(format!("nirikara-shader-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (bare, versioned, nul) = (dir.join("a.frag"), dir.join("b.frag"), dir.join("c.frag"));
        std::fs::write(&bare, "void main() {}").unwrap();
        std::fs::write(&versioned, "#version 300 es\nvoid main() {}").unwrap();
        std::fs::write(&nul, "void\0").unwrap();
        assert!(read_shader(bare.to_str().unwrap()).unwrap().starts_with("#version 330 core\n"));
        assert!(read_shader(versioned.to_str().unwrap()).unwrap().starts_with("#version 300 es"));
        assert!(read_shader(nul.to_str().unwrap()).is_err());
        assert!(read_shader(dir.join("none").to_str().unwrap()).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn frames_move_and_stay_in_range() {
        let p = Params::new(&["#f8c825".into(), "#3d82e0".into()], 1.0, 1.0, 5, 1.0);
        let (a, b) = (frame(&p, 1.7e9), frame(&p, 1.7e9 + 5.0));
        assert_ne!(a.top, b.top);
        assert_ne!(a.hex, b.hex);
        assert!(a.top.iter().chain(&a.bottom).flatten().all(|v| (0.0..=1.0).contains(v)));
        assert!(a.phase.iter().all(|v| (0.0..=std::f32::consts::TAU).contains(v)));
        assert_ne!(a.stripes, b.stripes);
        assert!(a.stripes.iter().all(|v| (0.0..STRIPES_PERIOD as f32).contains(v)));
    }

    #[test]
    fn hexagons_stay_on_screen_and_apart() {
        for n in 3..=MAX_HEXAGONS {
            let h = hexagons(n, 1.0, 1.7e9);
            for (i, a) in h[..n].iter().enumerate() {
                assert!((0.0..=1.0).contains(&a[0]) && (0.0..=1.0).contains(&a[1]), "{n}: {a:?}");
                for b in &h[i + 1..n] {
                    assert!((a[0] - b[0]).hypot(a[1] - b[1]) > 0.08, "{n}: {a:?} {b:?}");
                }
            }
            assert!(h[n..].iter().all(|a| *a == [0.0; 4]));
        }
    }
}

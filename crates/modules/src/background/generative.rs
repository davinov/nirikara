//! The generative background: soft color blobs that drift, and a fold across
//! the screen, like GNOME's "amber" wallpaper. Drawn small on the CPU; GTK
//! scales it up, which keeps it smooth.

use std::f64::consts::PI;

/// Small on purpose: the image is all soft gradients, and a frame costs a few ms.
pub const WIDTH: usize = 192;
pub const HEIGHT: usize = 120;

pub struct Params {
    /// The colors in OKLab, so mixes stay bright instead of going grey.
    colors: Vec<[f64; 3]>,
    swirl: f64,
}

impl Params {
    /// Colors as `#rrggbb`; invalid ones are skipped. Fewer than 2 falls back to grey.
    pub fn new(colors: &[String], swirl: f64) -> Self {
        let mut colors: Vec<[f64; 3]> =
            colors.iter().filter_map(|c| parse_hex(c)).map(|c| oklab(srgb_to_linear(c))).collect();
        if colors.len() < 2 {
            colors = vec![oklab([0.2; 3]), oklab([0.5; 3])];
        }
        Self { colors, swirl: swirl.clamp(0.0, 2.0) }
    }
}

/// RGB floats, sRGB-encoded, `WIDTH` x `HEIGHT`, at time `t` (seconds times speed).
pub fn render(p: &Params, t: f64) -> Vec<f32> {
    let aspect = WIDTH as f64 / HEIGHT as f64;
    // Where each color sits, for the two layers of the fold.
    let centers = |seed: f64| -> Vec<(f64, f64)> {
        (0..p.colors.len())
            .map(|i| {
                let (i, ph) = (i as f64, i as f64 * 2.399 + seed);
                let x = aspect * (0.5 + 0.5 * (0.11 * t * (1.0 + 0.13 * i) + ph).sin());
                let y = 0.5 + 0.5 * (0.09 * t * (1.0 + 0.17 * i) + ph * 1.7).cos();
                (x, y)
            })
            .collect()
    };
    let (top, bottom) = (centers(0.0), centers(3.1));
    let field = |centers: &[(f64, f64)], x: f64, y: f64| -> [f64; 3] {
        let (mut acc, mut sum) = ([0.0; 3], 1e-9);
        for (c, (cx, cy)) in p.colors.iter().zip(centers) {
            let w = (-((x - cx).powi(2) + (y - cy).powi(2)) / 0.14).exp();
            for k in 0..3 {
                acc[k] += w * c[k];
            }
            sum += w;
        }
        acc.map(|v| v / sum)
    };

    let s = p.swirl;
    let mut out = Vec::with_capacity(WIDTH * HEIGHT * 3);
    for j in 0..HEIGHT {
        for i in 0..WIDTH {
            let (x, y) = (i as f64 / HEIGHT as f64, j as f64 / HEIGHT as f64);
            // Waves bend the space, so the blobs and the fold look like cloth.
            let wx = x + s * 0.18 * (2.1 * y + 1.3 * (1.7 * x + 0.3 * t).sin() + 0.4 * t).sin();
            let wy = y + s * 0.18 * (1.9 * x + 1.1 * (2.3 * y - 0.25 * t).sin() - 0.35 * t).sin();
            // The fold: the lower layer starts under a slow wave, with a soft edge and a light shadow below it.
            let wave = 0.55 + 0.14 * s * (PI * wx / aspect * 1.5 - 0.6 + 0.2 * t).sin();
            let dy = wy - wave;
            let m = smoothstep(((dy + 0.04) / 0.12).clamp(0.0, 1.0));
            let (a, b) = (field(&top, wx, wy), field(&bottom, wx, wy));
            let lab = [0, 1, 2].map(|k| a[k] * (1.0 - m) + b[k] * m);
            let under = dy.max(0.0) / 0.18;
            let shade = 1.0 - 0.25 * s.min(1.0) * under * (-under).exp();
            for v in linear_from_oklab(lab) {
                out.push(linear_to_srgb(v * shade) as f32);
            }
        }
    }
    out
}

fn smoothstep(x: f64) -> f64 {
    x * x * (3.0 - 2.0 * x)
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

fn linear_to_srgb(v: f64) -> f64 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// Björn Ottosson's OKLab.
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

fn linear_from_oklab([l, a, b]: [f64; 3]) -> [f64; 3] {
    let l_ = (l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m_ = (l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s_ = (l - 0.0894841775 * a - 1.2914855480 * b).powi(3);
    [
        4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
        -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
        -0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklab_roundtrips() {
        let c = srgb_to_linear([0.97, 0.5, 0.05]);
        let back = linear_from_oklab(oklab(c));
        assert!(c.iter().zip(back).all(|(a, b)| (a - b).abs() < 1e-6));
    }

    #[test]
    fn renders_a_full_frame_that_moves() {
        let p = Params::new(&["#f8c825".into(), "#3d82e0".into(), "bad".into()], 1.0);
        let (a, b) = (render(&p, 0.0), render(&p, 5.0));
        assert_eq!(a.len(), WIDTH * HEIGHT * 3);
        assert!(a.iter().all(|v| (0.0..=1.0).contains(v)));
        assert_ne!(a, b);
    }
}

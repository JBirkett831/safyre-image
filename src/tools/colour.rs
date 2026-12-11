//! Recolouring: tint toward a colour, or shift hue, saturation and
//! brightness. Done in Oklch so shading survives.

use std::f32::consts::TAU;

use crate::doc::{image::Image, mask::Mask};

fn to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn to_oklab(c: [u8; 4]) -> [f32; 3] {
    let (r, g, b) = (to_linear(c[0]), to_linear(c[1]), to_linear(c[2]));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// Linear RGB of an Oklab colour (may be out of range).
fn oklab_to_linear(lab: [f32; 3]) -> [f32; 3] {
    let l = lab[0] + 0.396_337_78 * lab[1] + 0.215_803_76 * lab[2];
    let m = lab[0] - 0.105_561_346 * lab[1] - 0.063_854_17 * lab[2];
    let s = lab[0] - 0.089_484_18 * lab[1] - 1.291_485_5 * lab[2];
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

/// Lightness, chroma, hue (radians, 0..τ).
pub fn to_oklch(c: [u8; 4]) -> [f32; 3] {
    let [l, a, b] = to_oklab(c);
    [l, (a * a + b * b).sqrt(), b.atan2(a).rem_euclid(TAU)]
}

/// Back to sRGB with alpha `alpha`. Colours outside sRGB lose chroma (not
/// lightness or hue) until they fit.
pub fn from_oklch(lch: [f32; 3], alpha: u8) -> [u8; 4] {
    let lab = |c: f32| [lch[0], c * lch[2].cos(), c * lch[2].sin()];
    let fits = |v: [f32; 3]| v.iter().all(|x| (-1e-4..=1.0001).contains(x));
    let mut c = lch[1];
    if !fits(oklab_to_linear(lab(c))) {
        let (mut lo, mut hi) = (0.0, c);
        for _ in 0..20 {
            let mid = (lo + hi) / 2.0;
            if fits(oklab_to_linear(lab(mid))) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        c = lo;
    }
    let v = oklab_to_linear(lab(c));
    let ch = |x: f32| (from_linear(x.clamp(0.0, 1.0)) * 255.0).round() as u8;
    [ch(v[0]), ch(v[1]), ch(v[2]), alpha]
}

/// How much pixel `(x, y)` of a layer at `off` is chosen (1 with no mask).
fn coverage(area: Option<(&Mask, i32, i32)>, x: u32, y: u32) -> f32 {
    match area {
        None => 1.0,
        Some((m, ox, oy)) => {
            let (px, py) = (x as i32 + ox, y as i32 + oy);
            if px < 0 || py < 0 || px as u32 >= m.w || py as u32 >= m.h {
                0.0
            } else {
                m.get(px as u32, py as u32) as f32 / 255.0
            }
        }
    }
}

fn each(img: &mut Image, area: Option<(&Mask, i32, i32)>, f: impl Fn([f32; 3], f32) -> [f32; 3]) {
    for y in 0..img.h {
        for x in 0..img.w {
            let k = coverage(area, x, y);
            if k <= 0.0 {
                continue;
            }
            let p = img.get(x, y);
            if p[3] == 0 {
                continue;
            }
            let out = from_oklch(f(to_oklch(p), k), p[3]);
            img.set(x, y, out);
        }
    }
}

/// Move hue and chroma toward `colour` by `strength` (0–1), keeping each
/// pixel's lightness, so shading stays. `area`: the selection and the
/// layer's offset in the picture.
pub fn tint(img: &mut Image, area: Option<(&Mask, i32, i32)>, colour: [u8; 3], strength: f32) {
    let s = strength.clamp(0.0, 1.0);
    if s == 0.0 {
        return;
    }
    let t = to_oklch([colour[0], colour[1], colour[2], 255]);
    let (ta, tb) = (t[1] * t[2].cos(), t[1] * t[2].sin());
    // Move the colour (Oklab a, b) straight toward the tint's, keeping
    // lightness: smooth everywhere, greys and near-greys alike.
    each(img, area, |p, k| {
        let k = k * s;
        let (a, b) = (p[1] * p[2].cos(), p[1] * p[2].sin());
        let (a, b) = (a + (ta - a) * k, b + (tb - b) * k);
        [p[0], (a * a + b * b).sqrt(), b.atan2(a).rem_euclid(TAU)]
    });
}

/// Turn the hue by `hue_deg`, scale saturation (−1 grey … 1 double) and
/// move brightness (−1 black … 1 white).
pub fn hsb(img: &mut Image, area: Option<(&Mask, i32, i32)>, hue_deg: f32, sat: f32, bright: f32) {
    let (sat, bright) = (sat.clamp(-1.0, 1.0), bright.clamp(-1.0, 1.0));
    if hue_deg == 0.0 && sat == 0.0 && bright == 0.0 {
        return;
    }
    each(img, area, |p, k| {
        let l = if bright >= 0.0 {
            p[0] + (1.0 - p[0]) * bright
        } else {
            p[0] * (1.0 + bright)
        };
        let c = p[1] * (1.0 + sat);
        let h = p[2] + hue_deg.to_radians();
        [
            p[0] + (l - p[0]) * k,
            p[1] + (c - p[1]) * k,
            p[2] + (h - p[2]) * k,
        ]
    });
}

/// Grid points per channel in the recolour lookup.
const GRID: usize = 49;

/// A recolour worked out once for a grid of colours, then looked up for
/// every pixel (much quicker than converting each pixel to Oklch).
pub struct Recolour {
    lut: Vec<[f32; 3]>,
}

impl Recolour {
    pub fn new(colour: [u8; 3], strength: f32, hue_deg: f32, sat: f32, bright: f32) -> Recolour {
        let mut grid = Image::new((GRID * GRID * GRID) as u32, 1);
        let at = |i: usize| ((i * 255) as f32 / (GRID - 1) as f32).round() as u8;
        for r in 0..GRID {
            for g in 0..GRID {
                for b in 0..GRID {
                    let i = (r * GRID + g) * GRID + b;
                    grid.set(i as u32, 0, [at(r), at(g), at(b), 255]);
                }
            }
        }
        tint(&mut grid, None, colour, strength);
        hsb(&mut grid, None, hue_deg, sat, bright);
        let lut = grid
            .px
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
            .collect();
        Recolour { lut }
    }

    fn look(&self, p: [u8; 4]) -> [f32; 3] {
        let pos = |c: u8| {
            let f = c as f32 / 255.0 * (GRID - 1) as f32;
            let i = (f as usize).min(GRID - 2);
            (i, f - i as f32)
        };
        let ((r, fr), (g, fg), (b, fb)) = (pos(p[0]), pos(p[1]), pos(p[2]));
        let mut out = [0.0; 3];
        for (dr, wr) in [(0, 1.0 - fr), (1, fr)] {
            for (dg, wg) in [(0, 1.0 - fg), (1, fg)] {
                for (db, wb) in [(0, 1.0 - fb), (1, fb)] {
                    let w = wr * wg * wb;
                    if w == 0.0 {
                        continue;
                    }
                    let v = self.lut[((r + dr) * GRID + g + dg) * GRID + b + db];
                    for c in 0..3 {
                        out[c] += v[c] * w;
                    }
                }
            }
        }
        out
    }

    /// Recolour `img` (alpha kept), as much as `area` chooses each pixel.
    pub fn apply(&self, img: &mut Image, area: Option<(&Mask, i32, i32)>) {
        for y in 0..img.h {
            for x in 0..img.w {
                let k = coverage(area, x, y);
                if k <= 0.0 {
                    continue;
                }
                let p = img.get(x, y);
                if p[3] == 0 {
                    continue;
                }
                let v = self.look(p);
                let mix = |c: usize| {
                    (p[c] as f32 + (v[c] - p[c] as f32) * k)
                        .round()
                        .clamp(0.0, 255.0) as u8
                };
                img.set(x, y, [mix(0), mix(1), mix(2), p[3]]);
            }
        }
    }
}

/// Hue (0..1 round the wheel), saturation and value (0..1) to RGB.
pub fn hsv_to_rgb([h, s, v]: [f32; 3]) -> [u8; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let (s, v) = (s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
    let f = h - h.floor();
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match h as u32 % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    let u = |c: f32| (c * 255.0).round() as u8;
    [u(r), u(g), u(b)]
}

/// RGB to hue (0..1), saturation and value (0..1).
pub fn rgb_to_hsv(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(|c| c as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    [h, s, max]
}

/// Where on a colour wheel of radius 1 a hue and saturation sit, from its
/// centre (red to the right, turning anticlockwise on screen).
pub fn wheel_spot(h: f32, s: f32) -> (f32, f32) {
    let a = h * TAU;
    (s * a.cos(), -s * a.sin())
}

/// The hue and saturation at `d` from a wheel's centre (radius 1).
pub fn wheel_at(d: (f32, f32)) -> (f32, f32) {
    let h = (-d.1).atan2(d.0) / TAU;
    (h.rem_euclid(1.0), (d.0 * d.0 + d.1 * d.1).sqrt().min(1.0))
}

/// A `side`×`side` colour wheel at value `v`; clear outside the circle.
pub fn wheel(side: u32, v: f32) -> Image {
    let mut img = Image::new(side, side);
    let r = side as f32 / 2.0;
    for y in 0..side {
        for x in 0..side {
            let d = ((x as f32 + 0.5 - r) / r, (y as f32 + 0.5 - r) / r);
            let len = (d.0 * d.0 + d.1 * d.1).sqrt();
            if len > 1.0 + 1.0 / r {
                continue;
            }
            let (h, s) = wheel_at(d);
            let c = hsv_to_rgb([h, s, v]);
            let a = ((1.0 + 1.0 / r - len) * r).clamp(0.0, 1.0);
            img.set(x, y, [c[0], c[1], c[2], (a * 255.0) as u8]);
        }
    }
    img
}

/// A `w`×1 strip from black to the hue and saturation at full value.
pub fn shade_strip(w: u32, h: f32, s: f32) -> Image {
    let mut img = Image::new(w, 1);
    for x in 0..w {
        let c = hsv_to_rgb([h, s, x as f32 / (w - 1).max(1) as f32]);
        img.set(x, 0, [c[0], c[1], c[2], 255]);
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{image::Image, mask::Mask};

    #[test]
    fn hsv_round_trip() {
        for c in [
            [220, 38, 38],
            [40, 160, 150],
            [17, 17, 17],
            [255, 255, 255],
            [138, 43, 226],
        ] {
            let back = hsv_to_rgb(rgb_to_hsv(c));
            for k in 0..3 {
                assert!(
                    (back[k] as i32 - c[k] as i32).abs() <= 1,
                    "{c:?} → {back:?}"
                );
            }
        }
    }

    #[test]
    fn wheel_spot_and_back() {
        for (h, s) in [(0.0, 1.0), (0.25, 0.5), (0.6, 0.9), (0.95, 0.3)] {
            let (h2, s2) = wheel_at(wheel_spot(h, s));
            assert!((h2 - h).abs() < 1e-4 && (s2 - s).abs() < 1e-4, "{h},{s}");
        }
        // Red to the right, full colour at the rim, white in the middle.
        let w = wheel(101, 1.0);
        let rim = w.get(99, 50);
        assert!(rim[0] > 240 && rim[1] < 20 && rim[2] < 20, "{rim:?}");
        let mid = w.get(50, 50);
        assert!(mid[0] > 240 && mid[1] > 240 && mid[2] > 240, "{mid:?}");
        assert_eq!(w.get(0, 0)[3], 0, "clear outside");
    }

    fn one(c: [u8; 4]) -> Image {
        let mut i = Image::new(1, 1);
        i.set(0, 0, c);
        i
    }

    #[test]
    fn tint_full_strength_takes_hue_keeps_lightness() {
        // Teal eyes tinted violet.
        let mut img = one([40, 160, 150, 255]);
        let before = to_oklch(img.get(0, 0));
        tint(&mut img, None, [138, 43, 226], 1.0);
        let after = to_oklch(img.get(0, 0));
        let violet = to_oklch([138, 43, 226, 255]);
        assert!(
            (after[0] - before[0]).abs() < 0.01,
            "L {} → {}",
            before[0],
            after[0]
        );
        let dh = (after[2] - violet[2]).abs();
        assert!(
            dh.min(std::f32::consts::TAU - dh) < 0.15,
            "hue {} vs {}",
            after[2],
            violet[2]
        );
    }

    #[test]
    fn tint_zero_strength_noop() {
        let mut img = one([40, 160, 150, 255]);
        tint(&mut img, None, [255, 0, 0], 0.0);
        assert_eq!(img.get(0, 0), [40, 160, 150, 255]);
    }

    #[test]
    fn tint_respects_mask_coverage() {
        let mut img = Image::new(3, 1);
        for x in 0..3 {
            img.set(x, 0, [40, 160, 150, 255]);
        }
        let mut m = Mask::new(5, 1);
        m.a = vec![0, 0, 255, 128, 0];
        // The layer sits 2 px to the right in the picture.
        tint(&mut img, Some((&m, 2, 0)), [220, 30, 30], 1.0);
        let (full, half, none) = (img.get(0, 0), img.get(1, 0), img.get(2, 0));
        assert_eq!(none, [40, 160, 150, 255]);
        assert!(
            full[0] > half[0] && half[0] > none[0],
            "{full:?} {half:?} {none:?}"
        );
    }

    #[test]
    fn hue_rotate_180_red_to_cyanish() {
        let mut img = one([220, 40, 40, 255]);
        hsb(&mut img, None, 180.0, 0.0, 0.0);
        let c = img.get(0, 0);
        assert!(c[1] > c[0] && c[2] > c[0], "{c:?}");
    }

    #[test]
    fn saturation_minus_one_is_grey() {
        let mut img = one([220, 40, 40, 255]);
        hsb(&mut img, None, 0.0, -1.0, 0.0);
        let c = img.get(0, 0);
        assert!(
            (c[0] as i32 - c[1] as i32).abs() <= 2 && (c[1] as i32 - c[2] as i32).abs() <= 2,
            "{c:?}"
        );
    }

    #[test]
    fn brightness_moves_toward_white_and_black() {
        let mut up = one([100, 100, 100, 255]);
        hsb(&mut up, None, 0.0, 0.0, 0.5);
        assert!(up.get(0, 0)[0] > 150);
        let mut down = one([100, 100, 100, 255]);
        hsb(&mut down, None, 0.0, 0.0, -1.0);
        assert!(down.get(0, 0)[0] < 5);
    }

    #[test]
    fn alpha_untouched() {
        let mut img = one([40, 160, 150, 77]);
        tint(&mut img, None, [255, 0, 0], 1.0);
        hsb(&mut img, None, 90.0, 0.5, 0.2);
        assert_eq!(img.get(0, 0)[3], 77);
    }

    #[test]
    fn round_trip_oklch() {
        for c in [
            [0u8, 0, 0, 255],
            [255, 255, 255, 255],
            [12, 200, 99, 255],
            [200, 10, 250, 255],
        ] {
            let back = from_oklch(to_oklch(c), c[3]);
            for k in 0..3 {
                assert!(
                    (back[k] as i32 - c[k] as i32).abs() <= 1,
                    "{c:?} → {back:?}"
                );
            }
        }
    }
}

#[cfg(test)]
mod lut_tests {
    use super::*;
    use crate::doc::image::Image;

    #[test]
    fn lookup_matches_exact_recolour() {
        let mut exact = Image::new(64, 64);
        for (i, p) in exact.px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *p = [
                (i * 37 % 256) as u8,
                (i * 91 % 256) as u8,
                (i * 53 % 256) as u8,
                200,
            ];
        }
        let mut fast = exact.clone();
        tint(&mut exact, None, [138, 43, 226], 0.7);
        hsb(&mut exact, None, 20.0, 0.2, -0.1);
        Recolour::new([138, 43, 226], 0.7, 20.0, 0.2, -0.1).apply(&mut fast, None);
        let worst = exact
            .px
            .iter()
            .zip(&fast.px)
            .map(|(a, b)| (*a as i32 - *b as i32).abs())
            .max()
            .unwrap();
        assert!(worst <= 6, "off by {worst}");
    }
}

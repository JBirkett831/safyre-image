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
    each(img, area, |p, k| {
        let k = k * s;
        let mut dh = (t[2] - p[2]).rem_euclid(TAU);
        if dh > TAU / 2.0 {
            dh -= TAU;
        }
        // A grey pixel has no hue of its own: take the tint's.
        let h = if p[1] < 1e-3 { t[2] } else { p[2] + dh * k };
        [p[0], p[1] + (t[1] - p[1]) * k, h.rem_euclid(TAU)]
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{image::Image, mask::Mask};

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

//! The magic wand: one click takes the whole background around that spot.

//!
//! It fills outward from the clicked pixel through every *connected* pixel
//! that looks like background, so same-coloured spots inside the subject
//! (the whites of the eyes) stay. "Looks like background" is either:
//! - near the clicked colour, or a small step from an already-taken
//!   neighbour (so JPEG speckle and gentle shading flow), or
//! - when the clicked spot sits in a two-colour repeating pattern (the fake
//!   grey-and-white checkerboard, stripes), any mix of those two colours.
//!
//! Colours are compared in Oklab, with alpha; fully see-through pixels all
//! match each other.

use crate::doc::{image::Image, mask::Mask};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WandOpts {
    /// 0–100: how different a colour may be and still count.
    pub tolerance: u8,
    /// Soften the cut edge.
    pub smooth: bool,
}

impl Default for WandOpts {
    fn default() -> WandOpts {
        WandOpts {
            tolerance: 32,
            smooth: true,
        }
    }
}

/// Oklab distance a tolerance allows (32 ≈ 0.08).
fn allowed(tolerance: u8) -> f32 {
    tolerance.min(100) as f32 / 100.0 * 0.25
}

type Lab = [f32; 4];

fn to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Oklab plus alpha (0–1).
fn oklab(c: [u8; 4], lin: &[f32; 256]) -> Lab {
    let (r, g, b) = (lin[c[0] as usize], lin[c[1] as usize], lin[c[2] as usize]);
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
        c[3] as f32 / 255.0,
    ]
}

fn dist(p: Lab, q: Lab) -> f32 {
    if p[3] < 0.5 / 255.0 && q[3] < 0.5 / 255.0 {
        return 0.0;
    }
    // A colour under low alpha hardly shows: weigh it by the alphas.
    let w = p[3].min(q[3]);
    let d = |i: usize| (p[i] - q[i]) * w;
    (d(0).powi(2) + d(1).powi(2) + d(2).powi(2) + (p[3] - q[3]).powi(2)).sqrt()
}

/// Distance from `c` to the nearest mix of `a` and `b`.
fn seg_dist(c: Lab, a: Lab, b: Lab) -> f32 {
    let ab: Vec<f32> = (0..4).map(|i| b[i] - a[i]).collect();
    let len2: f32 = ab.iter().map(|v| v * v).sum();
    let t = if len2 > 0.0 {
        ((0..4).map(|i| (c[i] - a[i]) * ab[i]).sum::<f32>() / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut p = [0.0; 4];
    for i in 0..4 {
        p[i] = a[i] + ab[i] * t;
    }
    dist(c, p)
}

/// Each pixel's Oklab, remembered by colour (pictures repeat colours a lot).
struct Colours<'a> {
    img: &'a Image,
    lin: [f32; 256],
    keys: Vec<u32>,
    vals: Vec<Lab>,
    used: Vec<bool>,
}

const CACHE: usize = 1 << 16;

impl<'a> Colours<'a> {
    fn new(img: &'a Image) -> Colours<'a> {
        let mut lin = [0.0; 256];
        for (i, v) in lin.iter_mut().enumerate() {
            *v = to_linear(i as u8);
        }
        Colours {
            img,
            lin,
            keys: vec![0; CACHE],
            vals: vec![[0.0; 4]; CACHE],
            used: vec![false; CACHE],
        }
    }

    fn at(&mut self, i: usize) -> Lab {
        let p = &self.img.px[i * 4..i * 4 + 4];
        let key = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
        let slot = (key.wrapping_mul(0x9E37_79B9) >> 16) as usize;
        if self.used[slot] && self.keys[slot] == key {
            return self.vals[slot];
        }
        let lab = oklab([p[0], p[1], p[2], p[3]], &self.lin);
        self.keys[slot] = key;
        self.vals[slot] = lab;
        self.used[slot] = true;
        lab
    }
}

/// In a pattern, a pixel must be a mix of its two colours: it gets this
/// share of the tolerance (light skin sits close to a checker's light grey).
const PATTERN_SHARE: f32 = 0.5;

/// Side of the square looked at around the click to find a pattern.
const WINDOW: u32 = 128;

/// The two colours of a repeating two-colour pattern around `(x, y)`, if
/// it sits in one.
fn pattern(c: &mut Colours, x: u32, y: u32, t: f32) -> Option<(Lab, Lab)> {
    let (w, h) = (c.img.w, c.img.h);
    let span = |p: u32, n: u32| {
        let lo = p.saturating_sub(WINDOW / 2).min(n.saturating_sub(WINDOW));
        (lo, (lo + WINDOW).min(n))
    };
    let ((x0, x1), (y0, y1)) = (span(x, w), span(y, h));
    let (ww, wh) = ((x1 - x0) as usize, (y1 - y0) as usize);
    if ww < 8 || wh < 8 {
        return None;
    }
    let mut labs = Vec::with_capacity(ww * wh);
    for yy in y0..y1 {
        for xx in x0..x1 {
            labs.push(c.at((yy * w + xx) as usize));
        }
    }
    let seed = c.at((y * w + x) as usize);
    // The other colour: the most common one clearly unlike the clicked one
    // (not merely the farthest, which may be the subject).
    let near = t.max(0.04);
    let mut counts: std::collections::HashMap<[i32; 4], (usize, Lab)> = Default::default();
    for l in &labs {
        if dist(seed, *l) > near {
            let key = l.map(|v| (v / 0.03).round() as i32);
            let e = counts.entry(key).or_insert((0, [0.0; 4]));
            e.0 += 1;
            (0..4).for_each(|i| e.1[i] += l[i]);
        }
    }
    let (n, sum) = counts.into_values().max_by_key(|(n, _)| *n)?;
    let far = sum.map(|v| v / n as f32);
    // Two-means, twice, starting from the clicked colour and the farthest.
    let (mut m1, mut m2) = (seed, far);
    for _ in 0..2 {
        let (mut s1, mut s2, mut n1, mut n2) = ([0.0f32; 4], [0.0f32; 4], 0.0, 0.0);
        for l in &labs {
            if dist(*l, m1) <= dist(*l, m2) {
                (0..4).for_each(|i| s1[i] += l[i]);
                n1 += 1.0;
            } else {
                (0..4).for_each(|i| s2[i] += l[i]);
                n2 += 1.0;
            }
        }
        if n1 == 0.0 || n2 == 0.0 {
            return None;
        }
        m1 = s1.map(|v| v / n1);
        m2 = s2.map(|v| v / n2);
    }
    // Label each pixel 1 or 2 by its nearer colour, 0 if near neither.
    let mut labels = vec![0u8; labs.len()];
    let (mut n1, mut n2) = (0usize, 0usize);
    for (l, out) in labs.iter().zip(&mut labels) {
        let (d1, d2) = (dist(*l, m1), dist(*l, m2));
        if d1.min(d2) <= near {
            if d1 <= d2 {
                *out = 1;
                n1 += 1;
            } else {
                *out = 2;
                n2 += 1;
            }
        }
    }
    let total = labs.len() as f32;
    if ((n1 + n2) as f32) < total * 0.75 || (n1.min(n2) as f32) < total * 0.15 {
        return None;
    }
    let repeats = |dx: usize, dy: usize| -> bool {
        let len = if dx > 0 { ww } else { wh };
        let same = |p: usize| -> f32 {
            let (mut s, mut n) = (0usize, 0usize);
            for yy in 0..wh - if dy > 0 { p } else { 0 } {
                for xx in 0..ww - if dx > 0 { p } else { 0 } {
                    let a = labels[yy * ww + xx];
                    let b = labels
                        [(yy + if dy > 0 { p } else { 0 }) * ww + xx + if dx > 0 { p } else { 0 }];
                    if a != 0 && b != 0 {
                        n += 1;
                        s += (a == b) as usize;
                    }
                }
            }
            if n == 0 { 0.0 } else { s as f32 / n as f32 }
        };
        (4..len.min(129))
            .step_by(2)
            .any(|p| same(p) >= 0.85 && same(p / 2) <= 0.35)
    };
    (repeats(1, 0) || repeats(0, 1)).then_some((m1, m2))
}

/// One filled region: what it looked like, and where it reached.
struct Region {
    pat: Option<(Lab, Lab)>,
    seed: Lab,
    count: usize,
    /// Touches the top, bottom, left, right edge.
    sides: [bool; 4],
}

/// Fill from `(x, y)` through every connected pixel that looks like it,
/// marking them `id` in `label` (pixels already labelled are left alone).
fn fill(c: &mut Colours, x: u32, y: u32, o: WandOpts, label: &mut [u32], id: u32) -> Region {
    let (w, h) = (c.img.w as usize, c.img.h as usize);
    let t = allowed(o.tolerance);
    let pat = pattern(c, x, y, t);
    let seed = c.at(y as usize * w + x as usize);
    let (step, cap) = (t / 4.0, 3.0 * t);
    let start = y as usize * w + x as usize;
    let mut r = Region {
        pat,
        seed,
        count: 0,
        sides: [false; 4],
    };
    if label[start] != 0 {
        return r;
    }
    label[start] = id;
    let mut stack = vec![start];
    while let Some(i) = stack.pop() {
        r.count += 1;
        let (px, py) = (i % w, i / w);
        r.sides[0] |= py == 0;
        r.sides[1] |= py + 1 == h;
        r.sides[2] |= px == 0;
        r.sides[3] |= px + 1 == w;
        let from = c.at(i);
        let ns = [
            (px > 0).then(|| i - 1),
            (px + 1 < w).then(|| i + 1),
            (py > 0).then(|| i - w),
            (py + 1 < h).then(|| i + w),
        ];
        for n in ns.into_iter().flatten() {
            if label[n] != 0 {
                continue;
            }
            let col = c.at(n);
            let ok = match pat {
                Some((a, b)) => seg_dist(col, a, b) <= t * PATTERN_SHARE,
                None => {
                    let ds = dist(col, seed);
                    ds <= t || (dist(col, from) <= step && ds <= cap)
                }
            };
            if ok {
                label[n] = id;
                stack.push(n);
            }
        }
    }
    r
}

/// The mask of the regions in `keep` (by id), softened once at their edge.
fn finish(c: &mut Colours, label: &[u32], keep: &[(u32, &Region)], o: WandOpts) -> Mask {
    let mut m = Mask::new(c.img.w, c.img.h);
    let ids: std::collections::HashSet<u32> = keep.iter().map(|(id, _)| *id).collect();
    let taken: Vec<bool> = label.iter().map(|l| ids.contains(l)).collect();
    for (a, &on) in m.a.iter_mut().zip(&taken) {
        if on {
            *a = 255;
        }
    }
    if o.smooth {
        let t = allowed(o.tolerance);
        soften(
            &mut m,
            &taken,
            c,
            |i| {
                keep.iter()
                    .find(|(id, _)| *id == label[i])
                    .map(|(_, r)| (r.pat, r.seed))
            },
            t,
        );
    }
    m
}

/// Pick the background at `(x, y)`: everything connected to it that looks
/// like it (see the module notes).
pub fn wand(img: &Image, x: u32, y: u32, o: WandOpts) -> Mask {
    if x >= img.w || y >= img.h {
        return Mask::new(img.w, img.h);
    }
    let mut c = Colours::new(img);
    let mut label = vec![0u32; img.w as usize * img.h as usize];
    let r = fill(&mut c, x, y, o, &mut label, 1);
    finish(&mut c, &label, &[(1, &r)], o)
}

/// Give the pixels just outside the cut part coverage: by how much they
/// look like background (an anti-aliased edge is part background), and a
/// little by how much taken ground surrounds them. `region_at(i)`: the
/// look of the taken region pixel `i` belongs to.
fn soften(
    m: &mut Mask,
    taken: &[bool],
    c: &mut Colours,
    region_at: impl Fn(usize) -> Option<(Option<(Lab, Lab)>, Lab)>,
    t: f32,
) {
    let (w, h) = (m.w as usize, m.h as usize);
    let reach = 2.0 * t.max(0.04);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if taken[i] {
                continue;
            }
            let mut around = 0;
            let mut side = None;
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if (dx, dy) == (0, 0) || nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let n = ny as usize * w + nx as usize;
                    if taken[n] {
                        around += 1;
                        if side.is_none() || dx == 0 || dy == 0 {
                            side = Some(n);
                        }
                    }
                }
            }
            let Some(n) = side else { continue };
            let Some((pat, seed)) = region_at(n) else {
                continue;
            };
            let col = c.at(i);
            let d = match pat {
                Some((a, b)) => seg_dist(col, a, b) / PATTERN_SHARE,
                None => dist(col, seed).min(dist(col, c.at(n))),
            };
            let by_colour = (1.0 - (d - t) / reach).clamp(0.0, 1.0);
            let by_ground = 0.25 * around as f32 / 8.0;
            m.a[i] = (by_colour.max(by_ground) * 255.0).round() as u8;
        }
    }
}

/// The background without a click: every region the wand finds from the
/// picture's border that is big and edge-hugging enough to be background.
/// All border seeds share one fill, so no ground is filled twice.
pub fn remove_background(img: &Image, o: WandOpts) -> Mask {
    if img.w == 0 || img.h == 0 {
        return Mask::new(img.w, img.h);
    }
    let (w, h) = (img.w, img.h);
    let mut seeds = Vec::new();
    for x in (0..w).step_by(8).chain([w - 1]) {
        seeds.push((x, 0));
        seeds.push((x, h - 1));
    }
    for y in (0..h).step_by(8).chain([h - 1]) {
        seeds.push((0, y));
        seeds.push((w - 1, y));
    }
    let mut c = Colours::new(img);
    let mut label = vec![0u32; w as usize * h as usize];
    let total = (w * h) as f32;
    let mut regions = Vec::new();
    for (x, y) in seeds {
        if label[(y * w + x) as usize] != 0 {
            continue;
        }
        let id = regions.len() as u32 + 1;
        let r = fill(&mut c, x, y, o, &mut label, id);
        regions.push((id, r));
    }
    let keep: Vec<(u32, &Region)> = regions
        .iter()
        .filter(|(_, r)| {
            let area = r.count as f32 / total;
            let sides = r.sides.iter().filter(|&&s| s).count();
            area >= 0.15 || (sides >= 2 && area >= 0.02)
        })
        .map(|(id, r)| (*id, r))
        .collect();
    finish(&mut c, &label, &keep, o)
}

#[cfg(test)]
#[path = "wand_tests.rs"]
mod tests;

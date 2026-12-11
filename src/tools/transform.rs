//! Resize, rotate, flip, crop and canvas size.

use crate::doc::{
    Doc, LayerKind,
    image::{Image, Rect},
};

/// Pixels as premultiplied floats, so blending never darkens clear edges.
fn premul(img: &Image) -> Vec<f32> {
    img.px
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = p[3] as f32 / 255.0;
            [
                p[0] as f32 * a,
                p[1] as f32 * a,
                p[2] as f32 * a,
                p[3] as f32,
            ]
        })
        .collect()
}

fn unpremul(w: u32, h: u32, v: &[f32]) -> Image {
    let px = v
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = p[3].clamp(0.0, 255.0);
            if a < 0.5 {
                return [0, 0, 0, 0];
            }
            let k = 255.0 / a;
            let c = |x: f32| (x * k).round().clamp(0.0, 255.0) as u8;
            [c(p[0]), c(p[1]), c(p[2]), a.round() as u8]
        })
        .collect();
    Image { w, h, px }
}

/// Weights of the source pixels for each of `n` outputs from `m` inputs:
/// linear when growing, box (area) when shrinking.
fn weights(m: u32, n: u32) -> Vec<Vec<(usize, f32)>> {
    let scale = m as f32 / n as f32;
    (0..n)
        .map(|i| {
            if scale <= 1.0 {
                let s = ((i as f32 + 0.5) * scale - 0.5).clamp(0.0, (m - 1) as f32);
                let i0 = s.floor() as usize;
                let i1 = (i0 + 1).min(m as usize - 1);
                let f = s - i0 as f32;
                vec![(i0, 1.0 - f), (i1, f)]
            } else {
                let (a, b) = (i as f32 * scale, (i as f32 + 1.0) * scale);
                let mut v = Vec::new();
                for j in a.floor() as usize..(b.ceil() as usize).min(m as usize) {
                    let o = (b.min(j as f32 + 1.0) - a.max(j as f32)).max(0.0);
                    if o > 0.0 {
                        v.push((j, o / scale));
                    }
                }
                v
            }
        })
        .collect()
}

/// A small picture of `img` fitting in `side`×`side`, made quickly by
/// averaging a few sampled pixels per output pixel (for beads and the
/// start screen). Smaller pictures come back as they are.
pub fn thumb(img: &Image, side: u32) -> Image {
    let k = side as f32 / img.w.max(img.h).max(1) as f32;
    if k >= 1.0 {
        return img.clone();
    }
    let (w, h) = (
        ((img.w as f32 * k).round() as u32).max(1),
        ((img.h as f32 * k).round() as u32).max(1),
    );
    let mut out = Image::new(w, h);
    // Up to 4×4 samples per output pixel, premultiplied.
    for y in 0..h {
        for x in 0..w {
            let (x0, x1) = (x * img.w / w, ((x + 1) * img.w / w).max(x * img.w / w + 1));
            let (y0, y1) = (y * img.h / h, ((y + 1) * img.h / h).max(y * img.h / h + 1));
            let (sx, sy) = (((x1 - x0) / 4).max(1), ((y1 - y0) / 4).max(1));
            let mut acc = [0u32; 4];
            let mut n = 0u32;
            for yy in (y0..y1).step_by(sy as usize) {
                for xx in (x0..x1).step_by(sx as usize) {
                    let p = img.get(xx.min(img.w - 1), yy.min(img.h - 1));
                    let a = p[3] as u32;
                    for c in 0..3 {
                        acc[c] += p[c] as u32 * a;
                    }
                    acc[3] += a;
                    n += 1;
                }
            }
            let a = acc[3];
            let ch = |v: u32| v.checked_div(a).unwrap_or(0) as u8;
            let px = [ch(acc[0]), ch(acc[1]), ch(acc[2]), (a / n.max(1)) as u8];
            out.set(x, y, px);
        }
    }
    out
}

/// `img` at `w`×`h` (each at least 1).
pub fn resize(img: &Image, w: u32, h: u32) -> Image {
    let (w, h) = (w.max(1), h.max(1));
    if (w, h) == (img.w, img.h) || img.w == 0 || img.h == 0 {
        return if img.w == 0 || img.h == 0 {
            Image::new(w, h)
        } else {
            img.clone()
        };
    }
    let src = premul(img);
    let (sw, sh) = (img.w as usize, img.h as usize);
    // Across, then down.
    let wx = weights(img.w, w);
    let mut mid = vec![0.0f32; w as usize * sh * 4];
    for y in 0..sh {
        for (x, ws) in wx.iter().enumerate() {
            let o = (y * w as usize + x) * 4;
            for &(j, k) in ws {
                let i = (y * sw + j) * 4;
                for c in 0..4 {
                    mid[o + c] += src[i + c] * k;
                }
            }
        }
    }
    let wy = weights(img.h, h);
    let mut out = vec![0.0f32; w as usize * h as usize * 4];
    for (y, ws) in wy.iter().enumerate() {
        for x in 0..w as usize {
            let o = (y * w as usize + x) * 4;
            for &(j, k) in ws {
                let i = (j * w as usize + x) * 4;
                for c in 0..4 {
                    out[o + c] += mid[i + c] * k;
                }
            }
        }
    }
    unpremul(w, h, &out)
}

/// The size of a `w`×`h` picture turned by `deg`.
pub fn rotated_size(w: u32, h: u32, deg: f32) -> (u32, u32) {
    let quarters = deg / 90.0;
    if (quarters - quarters.round()).abs() < 1e-4 {
        return if (quarters.round() as i64).rem_euclid(2) == 0 {
            (w, h)
        } else {
            (h, w)
        };
    }
    let (sin, cos) = deg.to_radians().sin_cos();
    let (w, h) = (w as f32, h as f32);
    (
        ((w * cos).abs() + (h * sin).abs() - 1e-3).ceil().max(1.0) as u32,
        ((w * sin).abs() + (h * cos).abs() - 1e-3).ceil().max(1.0) as u32,
    )
}

/// `img` cut down to the part that isn't fully clear, and where that part
/// started (a fully clear picture stays 1×1).
pub fn trim(img: &Image) -> (Image, i32, i32) {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..img.h {
        for x in 0..img.w {
            if img.get(x, y)[3] > 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    if x0 == u32::MAX {
        return (Image::new(1, 1), 0, 0);
    }
    let r = Rect {
        x: x0 as i32,
        y: y0 as i32,
        w: x1 - x0 + 1,
        h: y1 - y0 + 1,
    };
    (img.crop(r), r.x, r.y)
}

/// Turned clockwise by `deg`. Quarter turns move pixels exactly; other
/// angles grow the picture to hold it, with clear corners.
pub fn rotate(img: &Image, deg: f32) -> Image {
    let quarters = deg / 90.0;
    if (quarters - quarters.round()).abs() < 1e-4 {
        let mut out = img.clone();
        for _ in 0..(quarters.round() as i64).rem_euclid(4) {
            out = quarter(&out);
        }
        return out;
    }
    let (sin, cos) = deg.to_radians().sin_cos();
    let (w, h) = (img.w as f32, img.h as f32);
    let (nw, nh) = rotated_size(img.w, img.h, deg);
    let src = premul(img);
    let mut out = vec![0.0f32; nw as usize * nh as usize * 4];
    let (cx, cy, ncx, ncy) = (w / 2.0, h / 2.0, nw as f32 / 2.0, nh as f32 / 2.0);
    let sample = |x: i64, y: i64, c: usize| -> f32 {
        if x < 0 || y < 0 || x >= img.w as i64 || y >= img.h as i64 {
            0.0
        } else {
            src[(y as usize * img.w as usize + x as usize) * 4 + c]
        }
    };
    for oy in 0..nh {
        for ox in 0..nw {
            let (dx, dy) = (ox as f32 + 0.5 - ncx, oy as f32 + 0.5 - ncy);
            let sx = dx * cos + dy * sin + cx - 0.5;
            let sy = -dx * sin + dy * cos + cy - 0.5;
            let (x0, y0) = (sx.floor(), sy.floor());
            let (fx, fy) = (sx - x0, sy - y0);
            let (x0, y0) = (x0 as i64, y0 as i64);
            let o = (oy as usize * nw as usize + ox as usize) * 4;
            for c in 0..4 {
                let top = sample(x0, y0, c) * (1.0 - fx) + sample(x0 + 1, y0, c) * fx;
                let bot = sample(x0, y0 + 1, c) * (1.0 - fx) + sample(x0 + 1, y0 + 1, c) * fx;
                out[o + c] = top * (1.0 - fy) + bot * fy;
            }
        }
    }
    unpremul(nw, nh, &out)
}

/// A quarter turn clockwise.
fn quarter(img: &Image) -> Image {
    let mut out = Image::new(img.h, img.w);
    for y in 0..out.h {
        for x in 0..out.w {
            out.set(x, y, img.get(y, img.h - 1 - x));
        }
    }
    out
}

pub fn flip_h(img: &mut Image) {
    let w = img.w as usize * 4;
    for row in img.px.chunks_mut(w.max(1)) {
        let px = row.as_chunks_mut::<4>().0;
        px.reverse();
    }
}

pub fn flip_v(img: &mut Image) {
    let w = img.w as usize * 4;
    let h = img.h as usize;
    for y in 0..h / 2 {
        let (top, bottom) = img.px.split_at_mut((h - 1 - y) * w);
        top[y * w..(y + 1) * w].swap_with_slice(&mut bottom[..w]);
    }
}

impl Doc {
    /// Keep only `r` of the picture; layers stay where they were on it.
    pub fn crop(&mut self, r: Rect) {
        for l in &mut self.layers {
            l.x -= r.x;
            l.y -= r.y;
        }
        (self.w, self.h) = (r.w.max(1), r.h.max(1));
        self.selection = None;
    }

    /// Make the picture `w`×`h` without scaling: `anchor` (0–1 each way)
    /// says where the old picture sits in the new one.
    pub fn canvas_size(&mut self, w: u32, h: u32, anchor: (f32, f32)) {
        let dx = ((w as f32 - self.w as f32) * anchor.0).round() as i32;
        let dy = ((h as f32 - self.h as f32) * anchor.1).round() as i32;
        for l in &mut self.layers {
            l.x += dx;
            l.y += dy;
        }
        (self.w, self.h) = (w.max(1), h.max(1));
        self.selection = None;
    }

    /// Scale the whole picture, every layer and where it sits, to `w`×`h`.
    pub fn resize_picture(&mut self, w: u32, h: u32) {
        let (sx, sy) = (w as f32 / self.w as f32, h as f32 / self.h as f32);
        for l in &mut self.layers {
            let nw = (l.image.w as f32 * sx).round().max(1.0) as u32;
            let nh = (l.image.h as f32 * sy).round().max(1.0) as u32;
            l.image = std::sync::Arc::new(resize(&l.image, nw, nh));
            l.x = (l.x as f32 * sx).round() as i32;
            l.y = (l.y as f32 * sy).round() as i32;
            l.kind = LayerKind::Raster;
        }
        (self.w, self.h) = (w.max(1), h.max(1));
        self.selection = None;
    }

    /// Change layer `i`'s pixels with `f`, keeping its centre in place.
    pub fn transform_layer(&mut self, i: usize, f: impl FnOnce(&Image) -> Image) {
        let Some(l) = self.layers.get_mut(i) else {
            return;
        };
        let cx = l.x as f32 + l.image.w as f32 / 2.0;
        let cy = l.y as f32 + l.image.h as f32 / 2.0;
        l.image = std::sync::Arc::new(f(&l.image));
        l.x = (cx - l.image.w as f32 / 2.0).round() as i32;
        l.y = (cy - l.image.h as f32 / 2.0).round() as i32;
        l.kind = LayerKind::Raster;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{
        Doc, Layer,
        image::{Image, Rect},
    };

    fn solid(w: u32, h: u32, c: [u8; 4]) -> Image {
        let mut i = Image::new(w, h);
        for y in 0..h {
            for x in 0..w {
                i.set(x, y, c);
            }
        }
        i
    }

    fn numbered(w: u32, h: u32) -> Image {
        let mut i = Image::new(w, h);
        for y in 0..h {
            for x in 0..w {
                i.set(x, y, [x as u8, y as u8, 7, 255]);
            }
        }
        i
    }

    #[test]
    fn resize_dims_and_mean_colour() {
        let mut img = solid(10, 10, [200, 100, 50, 255]);
        for y in 0..10 {
            for x in 0..5 {
                img.set(x, y, [0, 0, 0, 255]);
            }
        }
        let small = resize(&img, 2, 1);
        assert_eq!((small.w, small.h), (2, 1));
        assert_eq!(small.get(0, 0), [0, 0, 0, 255]);
        assert_eq!(small.get(1, 0), [200, 100, 50, 255]);
        let big = resize(&solid(3, 2, [9, 8, 7, 255]), 30, 20);
        assert_eq!((big.w, big.h), (30, 20));
        assert_eq!(big.get(15, 10), [9, 8, 7, 255]);
    }

    #[test]
    fn resize_keeps_clear_edges_clean() {
        // Half see-through red, half clear: no dark fringe where they meet.
        let mut img = Image::new(4, 1);
        img.set(0, 0, [255, 0, 0, 255]);
        img.set(1, 0, [255, 0, 0, 255]);
        let r = resize(&img, 2, 1);
        assert_eq!(r.get(0, 0), [255, 0, 0, 255]);
        let big = resize(&img, 16, 1);
        for x in 0..16 {
            let c = big.get(x, 0);
            if c[3] > 0 {
                assert_eq!(c[0], 255, "fringe at {x}: {c:?}");
            }
        }
    }

    #[test]
    fn rotate_90_exact() {
        let img = numbered(3, 2);
        let r = rotate(&img, 90.0);
        assert_eq!((r.w, r.h), (2, 3));
        // Clockwise: the old bottom-left comes to the top-left.
        assert_eq!(r.get(0, 0), img.get(0, 1));
        assert_eq!(r.get(1, 0), img.get(0, 0));
        let back = rotate(&rotate(&rotate(&r, 90.0), 90.0), 90.0);
        assert_eq!(back, img);
        assert_eq!(rotate(&img, -90.0), rotate(&img, 270.0));
        assert_eq!(rotate(&img, 360.0), img);
    }

    #[test]
    fn rotate_45_grows_and_transparent_corners() {
        let r = rotate(&solid(20, 20, [5, 5, 5, 255]), 45.0);
        assert!(r.w >= 28 && r.w <= 30, "{}", r.w);
        assert_eq!(r.get(0, 0)[3], 0);
        assert_eq!(r.get(r.w / 2, r.h / 2), [5, 5, 5, 255]);
    }

    #[test]
    fn flip_twice_identity() {
        let img = numbered(5, 3);
        let mut a = img.clone();
        flip_h(&mut a);
        assert_eq!(a.get(0, 0), img.get(4, 0));
        flip_h(&mut a);
        assert_eq!(a, img);
        let mut b = img.clone();
        flip_v(&mut b);
        assert_eq!(b.get(0, 0), img.get(0, 2));
        flip_v(&mut b);
        assert_eq!(b, img);
    }

    #[test]
    fn crop_shifts_layers() {
        let mut d = Doc::from_image(numbered(10, 10), "a");
        d.crop(Rect {
            x: 2,
            y: 3,
            w: 4,
            h: 5,
        });
        assert_eq!((d.w, d.h), (4, 5));
        assert_eq!((d.layers[0].x, d.layers[0].y), (-2, -3));
        assert!(d.selection.is_none());
    }

    #[test]
    fn canvas_size_anchor_centre() {
        let mut d = Doc::from_image(numbered(10, 10), "a");
        d.canvas_size(20, 14, (0.5, 0.5));
        assert_eq!((d.w, d.h), (20, 14));
        assert_eq!((d.layers[0].x, d.layers[0].y), (5, 2));
        d.canvas_size(10, 10, (0.0, 0.0));
        assert_eq!((d.layers[0].x, d.layers[0].y), (5, 2));
    }

    #[test]
    fn resize_picture_scales_offsets() {
        let mut d = Doc::from_image(solid(10, 10, [1, 1, 1, 255]), "a");
        let mut l = Layer::raster("b", solid(4, 2, [2, 2, 2, 255]));
        l.x = 4;
        l.y = 6;
        d.add_layer(l);
        d.resize_picture(20, 5);
        assert_eq!((d.w, d.h), (20, 5));
        let b = &d.layers[1];
        assert_eq!((b.x, b.y, b.image.w, b.image.h), (8, 3, 8, 1));
    }

    #[test]
    fn transform_layer_keeps_centre() {
        let mut d = Doc::from_image(Image::new(100, 100), "bg");
        let mut l = Layer::raster("x", solid(10, 4, [3, 3, 3, 255]));
        l.x = 40;
        l.y = 50;
        let i = d.add_layer(l);
        d.transform_layer(i, |img| rotate(img, 90.0));
        let l = &d.layers[i];
        assert_eq!((l.image.w, l.image.h), (4, 10));
        assert_eq!((l.x, l.y), (43, 47));
    }
}

#[cfg(test)]
mod thumb_tests {
    use super::*;

    #[test]
    fn thumb_keeps_colour_and_fits() {
        let mut img = Image::new(300, 100);
        for p in img.px.as_chunks_mut::<4>().0 {
            *p = [10, 200, 30, 255];
        }
        let t = thumb(&img, 64);
        assert_eq!((t.w, t.h), (64, 21));
        assert_eq!(t.get(10, 10), [10, 200, 30, 255]);
        let small = Image::new(20, 10);
        assert_eq!(thumb(&small, 64), small);
    }

    #[test]
    #[ignore]
    fn thumb_fast_on_big_layer() {
        let img = Image::new(4000, 4000);
        let t = std::time::Instant::now();
        thumb(&img, 64);
        assert!(t.elapsed().as_secs_f32() < 0.1, "took {:?}", t.elapsed());
    }
}

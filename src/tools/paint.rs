//! Brush and eraser strokes.

use crate::doc::{
    Layer, LayerKind,
    compose::over,
    image::{Image, Rect},
    mask::Mask,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushOpts {
    /// Diameter in picture pixels (1–500).
    pub size: f32,
    /// 0 soft … 1 hard edge.
    pub hardness: f32,
    /// 0–1; one stroke never builds up past it.
    pub opacity: f32,
    pub colour: [u8; 4],
}

impl Default for BrushOpts {
    fn default() -> BrushOpts {
        BrushOpts {
            size: 12.0,
            hardness: 0.8,
            opacity: 1.0,
            colour: [17, 17, 17, 255],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintMode {
    Brush,
    Eraser,
}

/// One stroke, from press to release. The layer is redrawn from how it was
/// when the stroke began, using the strongest coverage each pixel got, so
/// crossing over the stroke doesn't build up past the opacity.
pub struct Stroke {
    last: (f32, f32),
    /// Distance walked since the last dab.
    carry: f32,
    base: std::sync::Arc<Image>,
    cover: Vec<f32>,
    touched: Option<Rect>,
}

impl Stroke {
    /// Start at `p` (picture pixels) with one dab.
    pub fn begin(
        layer: &mut Layer,
        p: (f32, f32),
        o: &BrushOpts,
        m: PaintMode,
        sel: Option<&Mask>,
    ) -> Stroke {
        layer.kind = LayerKind::Raster;
        let mut s = Stroke {
            last: p,
            carry: 0.0,
            base: layer.image.clone(),
            cover: vec![0.0; layer.image.w as usize * layer.image.h as usize],
            touched: None,
        };
        s.dab(layer, p, o, m, sel);
        s
    }

    /// Carry on to `p`, with dabs along the way.
    pub fn to(
        &mut self,
        layer: &mut Layer,
        p: (f32, f32),
        o: &BrushOpts,
        m: PaintMode,
        sel: Option<&Mask>,
    ) {
        let spacing = (0.15 * o.size).max(0.5);
        let (dx, dy) = (p.0 - self.last.0, p.1 - self.last.1);
        let len = (dx * dx + dy * dy).sqrt();
        if len == 0.0 {
            return;
        }
        // Far-away points (a drag off the layer) only need dabs where the
        // line can reach the layer.
        let mut walked = spacing - self.carry;
        while walked <= len {
            let t = walked / len;
            let q = (self.last.0 + dx * t, self.last.1 + dy * t);
            if self.near_layer(layer, q, o.size) {
                self.dab(layer, q, o, m, sel);
            }
            walked += spacing;
        }
        self.carry = len - (walked - spacing);
        self.last = p;
    }

    /// The picture area this stroke changed.
    pub fn touched(&self) -> Option<Rect> {
        self.touched
    }

    fn near_layer(&self, layer: &Layer, q: (f32, f32), size: f32) -> bool {
        let r = size / 2.0 + 1.0;
        q.0 + r >= layer.x as f32
            && q.1 + r >= layer.y as f32
            && q.0 - r <= (layer.x + layer.image.w as i32) as f32
            && q.1 - r <= (layer.y + layer.image.h as i32) as f32
    }

    fn dab(
        &mut self,
        layer: &mut Layer,
        c: (f32, f32),
        o: &BrushOpts,
        m: PaintMode,
        sel: Option<&Mask>,
    ) {
        let r = (o.size / 2.0).max(0.5);
        let hard = o.hardness.clamp(0.0, 1.0) * r;
        let area = Rect {
            x: (c.0 - r).floor() as i32,
            y: (c.1 - r).floor() as i32,
            w: (2.0 * r).ceil() as u32 + 2,
            h: (2.0 * r).ceil() as u32 + 2,
        };
        let on_layer = Rect {
            x: layer.x,
            y: layer.y,
            w: layer.image.w,
            h: layer.image.h,
        };
        let Some(area) = area.intersect(on_layer) else {
            return;
        };
        let mut changed = false;
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                let d = ((x as f32 + 0.5 - c.0).powi(2) + (y as f32 + 0.5 - c.1).powi(2)).sqrt();
                let mut a = if d <= hard {
                    1.0
                } else if d >= r {
                    0.0
                } else {
                    let t = (d - hard) / (r - hard);
                    1.0 - t * t * (3.0 - 2.0 * t)
                };
                if let Some(s) = sel {
                    a *= if x >= 0 && y >= 0 && (x as u32) < s.w && (y as u32) < s.h {
                        s.get(x as u32, y as u32) as f32 / 255.0
                    } else {
                        0.0
                    };
                }
                if a <= 0.0 {
                    continue;
                }
                let (lx, ly) = ((x - layer.x) as u32, (y - layer.y) as u32);
                let i = (ly * layer.image.w + lx) as usize;
                if a <= self.cover[i] {
                    continue;
                }
                self.cover[i] = a;
                let k = a * o.opacity.clamp(0.0, 1.0);
                let b = self.base.get(lx, ly);
                let out = match m {
                    PaintMode::Brush => {
                        let mut col = o.colour;
                        col[3] = (col[3] as f32 * k).round() as u8;
                        over(b, col)
                    }
                    PaintMode::Eraser => {
                        [b[0], b[1], b[2], (b[3] as f32 * (1.0 - k)).round() as u8]
                    }
                };
                layer.pixels().set(lx, ly, out);
                changed = true;
            }
        }
        if changed {
            self.touched = Some(self.touched.map_or(area, |t| t.union(area)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Layer, image::Image, mask::Mask};

    fn opts(size: f32) -> BrushOpts {
        BrushOpts {
            size,
            hardness: 0.8,
            opacity: 1.0,
            colour: [200, 10, 10, 255],
        }
    }

    fn blank(w: u32, h: u32) -> Layer {
        Layer::raster("l", Image::new(w, h))
    }

    #[test]
    fn defaults() {
        let d = BrushOpts::default();
        assert_eq!((d.size, d.hardness, d.opacity), (12.0, 0.8, 1.0));
    }

    #[test]
    fn dab_hard_centre_soft_edge() {
        let mut l = blank(21, 21);
        let o = BrushOpts {
            hardness: 0.5,
            ..opts(20.0)
        };
        Stroke::begin(&mut l, (10.5, 10.5), &o, PaintMode::Brush, None);
        assert_eq!(l.image.get(10, 10), [200, 10, 10, 255]);
        let mid = l.image.get(18, 10)[3];
        assert!(mid > 0 && mid < 255, "{mid}");
        assert_eq!(l.image.get(0, 0)[3], 0);
    }

    #[test]
    fn stroke_spacing_continuous() {
        let mut l = blank(220, 20);
        let o = opts(4.0);
        let mut s = Stroke::begin(&mut l, (10.0, 10.0), &o, PaintMode::Brush, None);
        s.to(&mut l, (110.0, 10.0), &o, PaintMode::Brush, None);
        s.to(&mut l, (210.0, 10.0), &o, PaintMode::Brush, None);
        for x in 10..210 {
            assert!(l.image.get(x, 9)[3] > 200, "gap at {x}");
        }
    }

    #[test]
    fn opacity_caps_within_stroke() {
        let mut l = blank(60, 20);
        let o = BrushOpts {
            opacity: 0.5,
            ..opts(8.0)
        };
        let mut s = Stroke::begin(&mut l, (5.0, 10.0), &o, PaintMode::Brush, None);
        for p in [(55.0, 10.0), (5.0, 10.0), (55.0, 10.0)] {
            s.to(&mut l, p, &o, PaintMode::Brush, None);
        }
        let most = (0..60).map(|x| l.image.get(x, 10)[3]).max().unwrap();
        assert!((120..=130).contains(&most), "{most}");
    }

    #[test]
    fn eraser_reduces_alpha() {
        let mut img = Image::new(10, 10);
        img.px
            .chunks_mut(4)
            .for_each(|p| p.copy_from_slice(&[5, 6, 7, 255]));
        let mut l = Layer::raster("l", img);
        let o = BrushOpts {
            hardness: 1.0,
            ..opts(4.0)
        };
        Stroke::begin(&mut l, (5.0, 5.0), &o, PaintMode::Eraser, None);
        assert_eq!(l.image.get(4, 4)[3], 0);
        assert_eq!(l.image.get(4, 4)[..3], [5, 6, 7]);
        assert_eq!(l.image.get(0, 0)[3], 255);
    }

    #[test]
    fn selection_limits_paint() {
        let mut l = blank(10, 10);
        let mut m = Mask::new(10, 10);
        for y in 0..10 {
            for x in 0..5 {
                m.a[y * 10 + x] = 255;
            }
        }
        let o = BrushOpts {
            hardness: 1.0,
            ..opts(10.0)
        };
        Stroke::begin(&mut l, (5.0, 5.0), &o, PaintMode::Brush, Some(&m));
        assert_eq!(l.image.get(3, 5)[3], 255);
        assert_eq!(l.image.get(7, 5)[3], 0);
    }

    #[test]
    fn stroke_outside_layer_is_clipped() {
        let mut l = blank(100, 100);
        l.x = 20;
        l.y = 20;
        let o = opts(30.0);
        let mut s = Stroke::begin(&mut l, (-500.0, -500.0), &o, PaintMode::Brush, None);
        s.to(&mut l, (5000.0, 5000.0), &o, PaintMode::Brush, None);
        assert_eq!(l.image.w, 100);
        // The diagonal crosses the layer: some pixels painted, the corner far
        // from the line untouched.
        assert!(l.image.get(50, 50)[3] > 0);
        assert_eq!(l.image.get(99, 0)[3], 0);
    }

    #[test]
    fn touched_rect_covers_changes() {
        let mut l = blank(50, 50);
        l.x = 10;
        let o = opts(6.0);
        let mut s = Stroke::begin(&mut l, (20.0, 20.0), &o, PaintMode::Brush, None);
        s.to(&mut l, (30.0, 25.0), &o, PaintMode::Brush, None);
        let r = s.touched().unwrap();
        for y in 0..50u32 {
            for x in 0..50u32 {
                if l.image.get(x, y)[3] > 0 {
                    let (px, py) = (x as i32 + 10, y as i32);
                    assert!(
                        px >= r.x && px < r.right() && py >= r.y && py < r.bottom(),
                        "{px},{py} outside {r:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn painting_text_layer_bakes_it() {
        let mut l = blank(10, 10);
        l.kind = crate::doc::LayerKind::Text(crate::tools::text::TextSpec {
            text: "a".into(),
            family: "Inter".into(),
            size: 12.0,
            colour: [0, 0, 0, 255],
            bold: false,
            italic: false,
        });
        Stroke::begin(&mut l, (5.0, 5.0), &opts(4.0), PaintMode::Brush, None);
        assert_eq!(l.kind, crate::doc::LayerKind::Raster);
    }
}

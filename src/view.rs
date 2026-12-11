//! Where the picture sits in the window: zoom and pan.

use crate::ui::scene::FRAME;

pub const MIN_ZOOM: f32 = 0.02;
pub const MAX_ZOOM: f32 = 64.0;
/// Room kept for the tool and layer beads at the left and right edges, and
/// the picture bead at the top (logical px).
pub const BAND: f32 = 56.0;
pub const TOP_BAND: f32 = 40.0;
/// At least this much of the picture stays on screen when panning.
pub const KEEP: f32 = 48.0;

/// Picture px → screen: `screen = pic * zoom + pan`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub zoom: f32,
    pub pan: (f32, f32),
}

impl View {
    /// The largest view that puts the whole `pic` inside the open middle of
    /// the window's oval (clear of the bead bands), centred.
    pub fn fit(pic: (u32, u32), win: (f32, f32)) -> View {
        let (pw, ph) = (pic.0.max(1) as f32, pic.1.max(1) as f32);
        let (rx, ry) = (FRAME * win.0 / 2.0, FRAME * win.1 / 2.0);
        let a = pw / ph;
        // Half-size (s·a, s) of the widest rectangle of the picture's shape
        // that fits in the ellipse.
        let s = 1.0 / ((a / rx).powi(2) + (1.0 / ry).powi(2)).sqrt();
        let half_w = (s * a - BAND).max(8.0);
        let half_h = (s - TOP_BAND / 2.0).max(8.0);
        let zoom = (2.0 * half_w / pw)
            .min(2.0 * half_h / ph)
            .clamp(MIN_ZOOM, MAX_ZOOM);
        let (cx, cy) = (win.0 / 2.0, win.1 / 2.0 + TOP_BAND / 2.0);
        View {
            zoom,
            pan: (cx - pw * zoom / 2.0, cy - ph * zoom / 2.0),
        }
    }

    pub fn to_pic(&self, s: (f32, f32)) -> (f32, f32) {
        (
            (s.0 - self.pan.0) / self.zoom,
            (s.1 - self.pan.1) / self.zoom,
        )
    }

    pub fn to_screen(&self, p: (f32, f32)) -> (f32, f32) {
        (p.0 * self.zoom + self.pan.0, p.1 * self.zoom + self.pan.1)
    }

    /// Zoom by `factor`, keeping the picture point under `anchor` still.
    pub fn zoom_at(&mut self, factor: f32, anchor: (f32, f32)) {
        let under = self.to_pic(anchor);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        self.pan = (
            anchor.0 - under.0 * self.zoom,
            anchor.1 - under.1 * self.zoom,
        );
    }

    /// Move the picture by `d` screen px; it may go well past the window's
    /// edges (so any part can reach the open middle), but `KEEP` px of it
    /// always stay on screen.
    pub fn pan_by(&mut self, d: (f32, f32), pic: (u32, u32), win: (f32, f32)) {
        let (pw, ph) = (pic.0 as f32 * self.zoom, pic.1 as f32 * self.zoom);
        let clamp = |p: f32, size: f32, room: f32| {
            let lo = KEEP.min(size) - size;
            let hi = room - KEEP.min(size);
            p.clamp(lo.min(hi), hi.max(lo))
        };
        self.pan = (
            clamp(self.pan.0 + d.0, pw, win.0),
            clamp(self.pan.1 + d.1, ph, win.1),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::scene::FRAME;

    fn inside_oval(p: (f32, f32), win: (f32, f32)) -> bool {
        let (rx, ry) = (FRAME * win.0 / 2.0, FRAME * win.1 / 2.0);
        let (dx, dy) = (p.0 - win.0 / 2.0, p.1 - win.1 / 2.0);
        (dx / rx).powi(2) + (dy / ry).powi(2) <= 1.0001
    }

    #[test]
    fn fit_corners_inside_oval() {
        for win in [(960.0, 680.0), (400.0, 300.0), (500.0, 800.0)] {
            for pic in [(1000, 1000), (3000, 800), (600, 2400), (10, 10)] {
                let v = View::fit(pic, win);
                for c in [
                    (0.0, 0.0),
                    (pic.0 as f32, 0.0),
                    (0.0, pic.1 as f32),
                    (pic.0 as f32, pic.1 as f32),
                ] {
                    let s = v.to_screen(c);
                    assert!(
                        inside_oval(s, win),
                        "{pic:?} in {win:?}: corner {c:?} at {s:?}"
                    );
                }
                assert!(v.zoom > 0.0);
            }
        }
    }

    #[test]
    fn fit_is_centred_and_uses_space() {
        let win = (960.0, 680.0);
        let v = View::fit((800, 600), win);
        let a = v.to_screen((0.0, 0.0));
        let b = v.to_screen((800.0, 600.0));
        assert!(((a.0 + b.0) / 2.0 - win.0 / 2.0).abs() < 1.0);
        assert!(b.0 - a.0 > win.0 * 0.4, "too small: {}", b.0 - a.0);
    }

    #[test]
    fn round_trip_screen_pic() {
        let v = View {
            zoom: 2.5,
            pan: (13.0, -7.0),
        };
        let p = (40.0, 22.5);
        let back = v.to_pic(v.to_screen(p));
        assert!((back.0 - p.0).abs() < 1e-3 && (back.1 - p.1).abs() < 1e-3);
    }

    #[test]
    fn zoom_at_keeps_anchor() {
        let mut v = View {
            zoom: 1.0,
            pan: (100.0, 50.0),
        };
        let anchor = (300.0, 200.0);
        let under = v.to_pic(anchor);
        v.zoom_at(1.7, anchor);
        let s = v.to_screen(under);
        assert!((s.0 - anchor.0).abs() < 1e-2 && (s.1 - anchor.1).abs() < 1e-2);
    }

    #[test]
    fn zoom_clamped() {
        let mut v = View {
            zoom: 1.0,
            pan: (0.0, 0.0),
        };
        v.zoom_at(1e9, (0.0, 0.0));
        assert_eq!(v.zoom, MAX_ZOOM);
        v.zoom_at(1e-12, (0.0, 0.0));
        assert_eq!(v.zoom, MIN_ZOOM);
    }

    #[test]
    fn pan_lets_any_edge_reach_centre() {
        let (pic, win) = ((1200u32, 900u32), (960.0, 680.0));
        let centre = (win.0 / 2.0, win.1 / 2.0);
        for corner in [(0.0, 0.0), (1200.0, 0.0), (0.0, 900.0), (1200.0, 900.0)] {
            let mut v = View::fit(pic, win);
            let s = v.to_screen(corner);
            v.pan_by((centre.0 - s.0, centre.1 - s.1), pic, win);
            let s = v.to_screen(corner);
            assert!(
                (s.0 - centre.0).abs() < 0.5 && (s.1 - centre.1).abs() < 0.5,
                "{corner:?} → {s:?}"
            );
        }
    }

    #[test]
    fn pan_keeps_48px_visible() {
        let (pic, win) = ((100u32, 100u32), (800.0, 600.0));
        let mut v = View {
            zoom: 1.0,
            pan: (300.0, 200.0),
        };
        v.pan_by((10_000.0, 10_000.0), pic, win);
        assert!(v.pan.0 <= win.0 - KEEP + 0.01 && v.pan.1 <= win.1 - KEEP + 0.01);
        v.pan_by((-50_000.0, -50_000.0), pic, win);
        let (r, b) = v.to_screen((100.0, 100.0));
        assert!(r >= KEEP - 0.01 && b >= KEEP - 0.01);
    }
}

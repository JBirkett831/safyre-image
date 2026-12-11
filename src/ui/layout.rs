//! Where the beads and pills sit inside the drop: tools down the left inner
//! edge, layers down the right, the picture bead at the top middle. Nothing
//! goes in a corner (the drop clips them).

use crate::ui::scene::FRAME;

/// A tool or layer bead's radius (logical px).
pub const BEAD_R: f32 = 15.0;
/// Room between a bead's centre and the drop's edge, beyond its radius.
const MARGIN: f32 = 8.0;
/// Preferred distance between bead centres.
const SPACING: f32 = 2.0 * BEAD_R + 10.0;
/// How far round the side (from level) tools may go, in degrees.
const TOOL_SPAN: f32 = 65.0;
const LAYER_SPAN: f32 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Select,
    Wand,
    Lasso,
    Brush,
    Eraser,
    Text,
    Recolour,
    Transform,
}

pub const TOOLS: [Tool; 8] = [
    Tool::Select,
    Tool::Wand,
    Tool::Lasso,
    Tool::Brush,
    Tool::Eraser,
    Tool::Text,
    Tool::Recolour,
    Tool::Transform,
];

impl Tool {
    /// The name shown on hover.
    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Wand => "Magic wand",
            Tool::Lasso => "Lasso",
            Tool::Brush => "Brush",
            Tool::Eraser => "Eraser",
            Tool::Text => "Text",
            Tool::Recolour => "Recolor",
            Tool::Transform => "Transform",
        }
    }
}

/// The oval bead centres run along: inside the drop's frame by a bead.
fn track(win: (f32, f32)) -> (f32, f32, f32, f32) {
    let inset = BEAD_R + MARGIN;
    (
        win.0 / 2.0,
        win.1 / 2.0,
        (FRAME * win.0 / 2.0 - inset).max(1.0),
        (FRAME * win.1 / 2.0 - inset).max(1.0),
    )
}

/// A point on the track, `deg` above level, on the left (`side` -1) or
/// right (+1).
fn on_track(win: (f32, f32), side: f32, deg: f32) -> (f32, f32) {
    let (cx, cy, rx, ry) = track(win);
    let t = deg.to_radians();
    (cx + side * rx * t.cos(), cy - ry * t.sin())
}

/// `n` points spaced evenly by distance along one side, centred on level,
/// never past `span` degrees; top first.
fn column(win: (f32, f32), side: f32, n: usize, span: f32) -> Vec<(f32, f32)> {
    if n == 0 {
        return Vec::new();
    }
    // Arc length from level up to each angle, in tenth-degree steps.
    let steps = (span * 10.0) as usize;
    let mut len = vec![0.0f32; steps + 1];
    for i in 1..=steps {
        let (a, b) = (
            on_track(win, side, (i - 1) as f32 / 10.0),
            on_track(win, side, i as f32 / 10.0),
        );
        len[i] = len[i - 1] + ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
    }
    let half = len[steps];
    let gap = if n > 1 {
        SPACING.min(2.0 * half / (n - 1) as f32)
    } else {
        0.0
    };
    let angle_at = |d: f32| {
        let i = len.partition_point(|&l| l < d.abs()).min(steps);
        d.signum() * i as f32 / 10.0
    };
    (0..n)
        .map(|k| {
            let d = ((n - 1) as f32 / 2.0 - k as f32) * gap;
            on_track(win, side, angle_at(d))
        })
        .collect()
}

/// How many beads fit in a column of `span` degrees.
fn room(win: (f32, f32), span: f32) -> usize {
    let (top, mid) = (on_track(win, 1.0, span), on_track(win, 1.0, 0.0));
    // Roughly: the arc is longer than the chord; count by chord, safely.
    let chord = ((top.0 - mid.0).powi(2) + (top.1 - mid.1).powi(2)).sqrt();
    ((2.0 * chord / SPACING) as usize + 1).max(3)
}

/// Each tool's bead, top first, down the left inner edge.
pub fn tool_beads(win: (f32, f32)) -> Vec<(Tool, (f32, f32))> {
    TOOLS
        .iter()
        .copied()
        .zip(column(win, -1.0, TOOLS.len(), TOOL_SPAN))
        .collect()
}

/// The layer column: which layers show (index into the picture's layers,
/// topmost first), the "+" bead under them, and arrows when there are more
/// than fit.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerSlots {
    pub beads: Vec<(usize, (f32, f32))>,
    pub plus: (f32, f32),
    pub up: Option<(f32, f32)>,
    pub down: Option<(f32, f32)>,
}

/// Layer beads down the right inner edge for `n` layers, showing from the
/// `first`-from-top layer when they don't all fit.
pub fn layer_beads(win: (f32, f32), n: usize, first: usize) -> LayerSlots {
    let k = room(win, LAYER_SPAN);
    let (shown, first, up, down) = if n < k {
        (n, 0, false, false)
    } else {
        // Room for layers once the "+" and both arrows are in.
        let shown = k.saturating_sub(3).max(1);
        let first = first.min(n - shown);
        (shown, first, first > 0, first + shown < n)
    };
    let items = shown + 1 + up as usize + down as usize;
    let mut pts = column(win, 1.0, items, LAYER_SPAN).into_iter();
    let up = if up { pts.next() } else { None };
    let beads = (0..shown)
        .map(|k| (n - 1 - first - k, pts.next().unwrap_or_default()))
        .collect();
    let down = if down { pts.next() } else { None };
    LayerSlots {
        beads,
        plus: pts.next().unwrap_or_default(),
        up,
        down,
    }
}

/// The picture bead (New, Open, Save…): top middle.
pub fn picture_bead(win: (f32, f32)) -> (f32, f32) {
    let (cx, cy, _, ry) = track(win);
    (cx, cy - ry)
}

fn corners_inside(c: (f32, f32), size: (f32, f32), win: (f32, f32)) -> bool {
    let (rx, ry) = (FRAME * win.0 / 2.0, FRAME * win.1 / 2.0);
    [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
        .iter()
        .all(|(sx, sy)| {
            let (dx, dy) = (
                c.0 + sx * size.0 / 2.0 - win.0 / 2.0,
                c.1 + sy * size.1 / 2.0 - win.1 / 2.0,
            );
            (dx / rx).powi(2) + (dy / ry).powi(2) <= 1.0
        })
}

/// Centre for a pill of `size` opening from the bead at `anchor` toward
/// the middle, nudged inward until it's wholly inside the drop.
pub fn pill_at(anchor: (f32, f32), size: (f32, f32), win: (f32, f32)) -> (f32, f32) {
    let mid = (win.0 / 2.0, win.1 / 2.0);
    let side = if anchor.0 <= mid.0 { 1.0 } else { -1.0 };
    let mut c = (anchor.0 + side * (BEAD_R + 12.0 + size.0 / 2.0), anchor.1);
    for _ in 0..60 {
        if corners_inside(c, size, win) {
            return c;
        }
        c = (c.0 + (mid.0 - c.0) * 0.06, c.1 + (mid.1 - c.1) * 0.06);
    }
    mid
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::scene::FRAME;

    const WINS: [(f32, f32); 5] = [
        (400.0, 300.0),
        (800.0, 600.0),
        (1600.0, 1000.0),
        (500.0, 800.0),
        (300.0, 300.0),
    ];

    fn inside(p: (f32, f32), r: f32, win: (f32, f32)) -> bool {
        let (rx, ry) = (FRAME * win.0 / 2.0 - r, FRAME * win.1 / 2.0 - r);
        let (dx, dy) = (p.0 - win.0 / 2.0, p.1 - win.1 / 2.0);
        (dx / rx).powi(2) + (dy / ry).powi(2) <= 1.0
    }

    fn all(win: (f32, f32), n: usize) -> Vec<(f32, f32)> {
        let mut v: Vec<_> = tool_beads(win).into_iter().map(|(_, p)| p).collect();
        let l = layer_beads(win, n, 0);
        v.extend(l.beads.iter().map(|(_, p)| *p));
        v.push(l.plus);
        v.extend(l.up);
        v.extend(l.down);
        v.push(picture_bead(win));
        v
    }

    #[test]
    fn tool_names() {
        let names: Vec<_> = TOOLS.iter().map(|t| t.name()).collect();
        assert_eq!(
            names,
            [
                "Select",
                "Magic wand",
                "Lasso",
                "Brush",
                "Eraser",
                "Text",
                "Recolor",
                "Transform"
            ]
        );
    }

    #[test]
    fn beads_inside_oval_at_sizes() {
        for win in WINS {
            for p in all(win, 3) {
                assert!(inside(p, BEAD_R + 4.0, win), "{p:?} in {win:?}");
            }
        }
    }

    #[test]
    fn no_bead_in_corners() {
        for win in WINS {
            for p in all(win, 5) {
                let near_x = p.0 < 0.15 * win.0 || p.0 > 0.85 * win.0;
                let near_y = p.1 < 0.15 * win.1 || p.1 > 0.85 * win.1;
                assert!(!(near_x && near_y), "{p:?} in a corner of {win:?}");
            }
        }
    }

    #[test]
    fn beads_do_not_overlap() {
        for win in WINS {
            let v = all(win, 4);
            for (i, a) in v.iter().enumerate() {
                for b in &v[i + 1..] {
                    let d = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
                    assert!(d >= 2.0 * BEAD_R + 2.0, "{a:?} {b:?} in {win:?}");
                }
            }
        }
    }

    #[test]
    fn tools_left_layers_right() {
        let win = (800.0, 600.0);
        assert!(tool_beads(win).iter().all(|(_, p)| p.0 < win.0 / 2.0));
        let l = layer_beads(win, 3, 0);
        assert!(l.beads.iter().all(|(_, p)| p.0 > win.0 / 2.0));
        let t = picture_bead(win);
        assert!((t.0 - 400.0).abs() < 1.0 && t.1 < 150.0);
    }

    #[test]
    fn layer_order_top_highest() {
        let l = layer_beads((800.0, 600.0), 3, 0);
        let y = |i: usize| l.beads.iter().find(|(j, _)| *j == i).unwrap().1.1;
        assert!(y(2) < y(1) && y(1) < y(0));
        assert!(l.plus.1 > y(0));
        assert!(l.up.is_none() && l.down.is_none());
    }

    #[test]
    fn many_layers_scroll() {
        let win = (800.0, 600.0);
        let l = layer_beads(win, 40, 0);
        assert!(l.beads.len() < 40);
        assert_eq!(l.beads[0].0, 39, "topmost layer first");
        assert!(l.up.is_none() && l.down.is_some());
        let later = layer_beads(win, 40, 5);
        assert!(later.up.is_some());
        assert_eq!(later.beads[0].0, 34);
        let end = layer_beads(win, 40, 39);
        assert!(end.down.is_none());
        assert_eq!(end.beads.last().unwrap().0, 0);
    }

    #[test]
    fn pill_corners_inside_oval() {
        for win in WINS {
            for (_, b) in tool_beads(win) {
                for size in [(160.0, 40.0), (240.0, 120.0)] {
                    let c = pill_at(b, size, win);
                    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                        let p = (c.0 + sx * size.0 / 2.0, c.1 + sy * size.1 / 2.0);
                        assert!(
                            inside(p, 0.0, win),
                            "pill {c:?} {size:?} corner {p:?} in {win:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn pill_sits_beside_its_bead() {
        let win = (800.0, 600.0);
        let (_, b) = tool_beads(win)[3];
        let c = pill_at(b, (160.0, 40.0), win);
        assert!(c.0 > b.0, "tool pills open toward the middle");
        assert!((c.1 - b.1).abs() < 60.0);
    }
}

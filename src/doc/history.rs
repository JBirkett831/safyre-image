//! Undo and redo, within a memory budget.

use std::collections::VecDeque;

use super::{
    Doc, Layer,
    image::{Image, Rect},
};

/// One undoable change.
#[derive(Clone, Debug)]
pub enum Step {
    /// Pixels of one layer changed inside `rect` (layer pixels).
    Pixels {
        layer: usize,
        rect: Rect,
        before: Image,
        after: Image,
    },
    /// The layers themselves changed (added, removed, moved, merged,
    /// transformed) or the picture's size did.
    Layers {
        before: Vec<Layer>,
        before_current: usize,
        after: Vec<Layer>,
        after_current: usize,
        before_size: (u32, u32),
        after_size: (u32, u32),
    },
}

impl Step {
    fn bytes(&self) -> usize {
        match self {
            Step::Pixels { before, after, .. } => before.px.len() + after.px.len(),
            Step::Layers { before, after, .. } => {
                // Pixels shared by both sides (unchanged layers) are held by
                // the picture anyway: only the ones that differ cost memory.
                let own = |side: &[Layer], other: &[Layer]| -> usize {
                    side.iter()
                        .filter(|l| {
                            !other
                                .iter()
                                .any(|o| std::sync::Arc::ptr_eq(&o.image, &l.image))
                        })
                        .map(|l| l.image.px.len())
                        .sum()
                };
                own(before, after) + own(after, before) + (before.len() + after.len()) * 64
            }
        }
    }

    fn apply(&self, doc: &mut Doc, forward: bool) {
        match self {
            Step::Pixels {
                layer,
                rect,
                before,
                after,
            } => {
                if let Some(l) = doc.layers.get_mut(*layer) {
                    l.pixels()
                        .paste(if forward { after } else { before }, rect.x, rect.y);
                }
            }
            Step::Layers {
                before,
                before_current,
                after,
                after_current,
                before_size,
                after_size,
            } => {
                let (layers, current, size) = if forward {
                    (after, after_current, after_size)
                } else {
                    (before, before_current, before_size)
                };
                doc.layers = layers.clone();
                doc.current = (*current).min(doc.layers.len().saturating_sub(1));
                (doc.w, doc.h) = *size;
                doc.selection = None;
            }
        }
    }
}

/// Past and undone steps. Old steps are dropped only to stay within the
/// byte budget, so small edits keep a long history.
pub struct History {
    past: VecDeque<Step>,
    future: Vec<Step>,
    bytes: usize,
    budget: usize,
}

impl History {
    pub fn new(budget: usize) -> History {
        History {
            past: VecDeque::new(),
            future: Vec::new(),
            bytes: 0,
            budget,
        }
    }

    /// Memory the kept steps use.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn record(&mut self, s: Step) {
        for f in self.future.drain(..) {
            self.bytes -= f.bytes();
        }
        self.bytes += s.bytes();
        self.past.push_back(s);
        while self.bytes > self.budget {
            match self.past.pop_front() {
                Some(old) => self.bytes -= old.bytes(),
                None => break,
            }
        }
    }

    pub fn undo(&mut self, doc: &mut Doc) -> bool {
        let Some(s) = self.past.pop_back() else {
            return false;
        };
        s.apply(doc, false);
        self.future.push(s);
        true
    }

    pub fn redo(&mut self, doc: &mut Doc) -> bool {
        let Some(s) = self.future.pop() else {
            return false;
        };
        s.apply(doc, true);
        self.past.push_back(s);
        true
    }
}

impl Doc {
    /// A copy of layer `layer`'s pixels in `r` (layer pixels), to record
    /// before changing them.
    pub fn snapshot_rect(&self, layer: usize, r: Rect) -> Image {
        self.layers[layer].image.crop(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{
        Doc, Layer,
        image::{Image, Rect},
    };

    fn painted(d: &mut Doc, h: &mut History, x: u32, c: [u8; 4]) {
        let r = Rect {
            x: x as i32,
            y: 0,
            w: 1,
            h: 1,
        };
        let before = d.snapshot_rect(0, r);
        d.layers[0].pixels().set(x, 0, c);
        let after = d.snapshot_rect(0, r);
        h.record(Step::Pixels {
            layer: 0,
            rect: r,
            before,
            after,
        });
    }

    fn layers_step(d: &mut Doc, h: &mut History, f: impl FnOnce(&mut Doc)) {
        let (before, bc, bs) = (d.layers.clone(), d.current, (d.w, d.h));
        f(d);
        h.record(Step::Layers {
            before,
            before_current: bc,
            after: d.layers.clone(),
            after_current: d.current,
            before_size: bs,
            after_size: (d.w, d.h),
        });
    }

    #[test]
    fn undo_redo_pixels() {
        let mut d = Doc::new(4, 1);
        let mut h = History::new(1 << 20);
        painted(&mut d, &mut h, 1, [9, 9, 9, 255]);
        assert!(h.undo(&mut d));
        assert_eq!(d.layers[0].image.get(1, 0), [0, 0, 0, 0]);
        assert!(h.redo(&mut d));
        assert_eq!(d.layers[0].image.get(1, 0), [9, 9, 9, 255]);
    }

    #[test]
    fn undo_redo_layers() {
        let mut d = Doc::new(4, 4);
        let mut h = History::new(1 << 20);
        layers_step(&mut d, &mut h, |d| {
            d.add_layer(Layer::raster("two", Image::new(2, 2)));
            d.w = 8;
        });
        assert!(h.undo(&mut d));
        assert_eq!((d.layers.len(), d.current, d.w), (1, 0, 4));
        assert!(h.redo(&mut d));
        assert_eq!((d.layers.len(), d.current, d.w), (2, 1, 8));
    }

    #[test]
    fn new_edit_clears_redo() {
        let mut d = Doc::new(4, 1);
        let mut h = History::new(1 << 20);
        painted(&mut d, &mut h, 0, [1, 1, 1, 255]);
        h.undo(&mut d);
        painted(&mut d, &mut h, 2, [2, 2, 2, 255]);
        assert!(!h.redo(&mut d));
        assert_eq!(d.layers[0].image.get(0, 0), [0, 0, 0, 0]);
    }

    #[test]
    fn keeps_at_least_50_when_small() {
        let mut d = Doc::new(100, 1);
        let mut h = History::new(768 << 20);
        for x in 0..60 {
            painted(&mut d, &mut h, x, [x as u8, 0, 0, 255]);
        }
        let mut n = 0;
        while h.undo(&mut d) {
            n += 1;
        }
        assert!(n >= 50, "{n}");
        assert_eq!(d.layers[0].image.get(0, 0), [0, 0, 0, 0]);
    }

    #[test]
    fn budget_drops_oldest() {
        let mut d = Doc::new(100, 1);
        let mut h = History::new(40); // each step: 4 + 4 bytes
        for x in 0..10 {
            painted(&mut d, &mut h, x, [7, 7, 7, 255]);
        }
        assert!(h.bytes() <= 40);
        let mut n = 0;
        while h.undo(&mut d) {
            n += 1;
        }
        assert_eq!(n, 5);
        assert_eq!(
            d.layers[0].image.get(0, 0),
            [7, 7, 7, 255],
            "oldest step was dropped"
        );
        assert_eq!(d.layers[0].image.get(9, 0), [0, 0, 0, 0]);
    }

    #[test]
    fn step_bigger_than_budget_not_kept() {
        let mut d = Doc::new(100, 1);
        let mut h = History::new(4);
        painted(&mut d, &mut h, 0, [7, 7, 7, 255]);
        assert!(!h.undo(&mut d));
        assert_eq!(h.bytes(), 0);
    }

    #[test]
    fn undo_on_empty_is_false() {
        let mut d = Doc::new(1, 1);
        let mut h = History::new(100);
        assert!(!h.undo(&mut d));
        assert!(!h.redo(&mut d));
    }
}

#[cfg(test)]
mod sharing_tests {
    use super::*;
    use crate::doc::{Doc, Layer, image::Image};

    #[test]
    fn layers_step_counts_only_changed_layers() {
        let mut d = Doc::new(200, 200);
        for _ in 0..6 {
            d.add_layer(Layer::raster("big", Image::new(200, 200)));
        }
        let one = 200 * 200 * 4;
        let (before, bc, bs) = (d.layers.clone(), d.current, (d.w, d.h));
        d.layers[3].visible = false;
        let mut h = History::new(3 * one);
        h.record(Step::Layers {
            before,
            before_current: bc,
            after: d.layers.clone(),
            after_current: d.current,
            before_size: bs,
            after_size: (d.w, d.h),
        });
        assert!(h.bytes() < one, "a hide cost {} bytes", h.bytes());
        assert!(h.undo(&mut d));
        assert!(d.layers[3].visible);
    }
}

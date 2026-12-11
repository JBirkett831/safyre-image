//! The picture being edited: a stack of layers.

pub mod compose;
pub mod history;
pub mod image;
pub mod mask;
pub mod select;

#[cfg(test)]
mod tests;

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use crate::tools::text::TextSpec;
use image::Image;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// A fresh layer id (unique in this process).
pub fn new_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, PartialEq, Debug)]
pub enum LayerKind {
    Raster,
    /// Still editable text; `image` holds it drawn.
    Text(TextSpec),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Layer {
    /// Stays the same while the layer lives (copies get new ones).
    pub id: u64,
    pub name: String,
    /// Shared with undo steps and saves until changed (copy on write:
    /// change it through [`Layer::pixels`]).
    pub image: Arc<Image>,
    /// Top left in picture pixels (may be outside the picture).
    pub x: i32,
    pub y: i32,
    pub visible: bool,
    pub kind: LayerKind,
}

impl Layer {
    /// The pixels, to change (copied first if anything else holds them).
    pub fn pixels(&mut self) -> &mut Image {
        Arc::make_mut(&mut self.image)
    }

    pub fn raster(name: &str, image: Image) -> Layer {
        Layer {
            id: new_id(),
            name: name.to_string(),
            image: Arc::new(image),
            x: 0,
            y: 0,
            visible: true,
            kind: LayerKind::Raster,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Doc {
    pub w: u32,
    pub h: u32,
    /// Bottom first.
    pub layers: Vec<Layer>,
    pub current: usize,
    pub selection: Option<mask::Mask>,
}

impl Doc {
    /// A see-through picture with one empty layer.
    pub fn new(w: u32, h: u32) -> Doc {
        Doc {
            w,
            h,
            layers: vec![Layer::raster("Layer 1", Image::new(w, h))],
            current: 0,
            selection: None,
        }
    }

    /// A picture of `img`, as one layer called `name`.
    pub fn from_image(img: Image, name: &str) -> Doc {
        Doc {
            w: img.w,
            h: img.h,
            layers: vec![Layer::raster(name, img)],
            current: 0,
            selection: None,
        }
    }

    /// Put `l` just above the current layer; it becomes current.
    pub fn add_layer(&mut self, l: Layer) -> usize {
        let i = (self.current + 1).min(self.layers.len());
        self.layers.insert(i, l);
        self.current = i;
        i
    }

    /// Remove layer `i`; the last layer is emptied instead.
    pub fn remove_layer(&mut self, i: usize) {
        if i >= self.layers.len() {
            return;
        }
        if self.layers.len() == 1 {
            self.layers[0] = Layer::raster("Layer 1", Image::new(self.w, self.h));
            self.current = 0;
            return;
        }
        self.layers.remove(i);
        if self.current >= self.layers.len() || self.current > i {
            self.current = self.current.saturating_sub(1);
        }
    }

    /// Move layer `from` to position `to`; the current layer stays the same
    /// layer.
    pub fn move_layer(&mut self, from: usize, to: usize) {
        if from >= self.layers.len() || to >= self.layers.len() || from == to {
            return;
        }
        let cur = self.layers[self.current].id;
        let l = self.layers.remove(from);
        self.layers.insert(to, l);
        self.current = self.layers.iter().position(|l| l.id == cur).unwrap_or(0);
    }

    /// A copy of layer `i` just above it; the copy becomes current.
    pub fn duplicate(&mut self, i: usize) -> usize {
        let mut l = self.layers[i].clone();
        l.id = new_id();
        l.name = format!("{} copy", l.name);
        self.layers.insert(i + 1, l);
        self.current = i + 1;
        i + 1
    }

    /// Lay layer `i` into the one below; false for the bottom layer or when
    /// the one below is hidden (its pixels would be lost to sight). The
    /// merged layer covers both, and is plain pixels.
    pub fn merge_down(&mut self, i: usize) -> bool {
        if i == 0 || i >= self.layers.len() || !self.layers[i - 1].visible {
            return false;
        }
        let top = self.layers.remove(i);
        let below = &mut self.layers[i - 1];
        let a = image::Rect {
            x: below.x,
            y: below.y,
            w: below.image.w,
            h: below.image.h,
        };
        let b = image::Rect {
            x: top.x,
            y: top.y,
            w: top.image.w,
            h: top.image.h,
        };
        let r = if top.visible { a.union(b) } else { a };
        let mut img = Image::new(r.w, r.h);
        img.paste(&below.image, below.x - r.x, below.y - r.y);
        if top.visible {
            let mut t = top.clone();
            t.x -= r.x;
            t.y -= r.y;
            compose::draw_layer(&mut img, &t);
        }
        below.image = Arc::new(img);
        below.x = r.x;
        below.y = r.y;
        below.kind = LayerKind::Raster;
        self.current = i - 1;
        true
    }

    /// How big layer `i` merged into the one below would be.
    pub fn merged_size(&self, i: usize) -> Option<(u32, u32)> {
        if i == 0 || i >= self.layers.len() {
            return None;
        }
        let rect = |l: &Layer| image::Rect {
            x: l.x,
            y: l.y,
            w: l.image.w,
            h: l.image.h,
        };
        let (a, b) = (rect(&self.layers[i - 1]), rect(&self.layers[i]));
        let r = if self.layers[i].visible {
            a.union(b)
        } else {
            a
        };
        Some((r.w, r.h))
    }

    /// "Layer N" for the lowest N not already used.
    pub fn next_name(&self) -> String {
        (1..)
            .map(|n| format!("Layer {n}"))
            .find(|n| !self.layers.iter().any(|l| &l.name == n))
            .unwrap_or_default()
    }
}

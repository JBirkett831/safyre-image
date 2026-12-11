//! What can be done with the selection: delete it, copy it, cut it out to
//! its own layer.

use super::{
    Doc, Layer,
    image::{Image, Rect},
};

impl Doc {
    /// Where the selection meets the current layer, in picture pixels.
    fn selected_part(&self) -> Option<Rect> {
        let m = self.selection.as_ref()?;
        let l = self.layers.get(self.current)?;
        let layer = Rect {
            x: l.x,
            y: l.y,
            w: l.image.w,
            h: l.image.h,
        };
        m.bounds()?.intersect(layer)
    }

    /// Clear the selected part of the current layer (partly chosen pixels
    /// fade by how much they're chosen). The changed area, in picture
    /// pixels.
    pub fn delete_selection(&mut self) -> Option<Rect> {
        let r = self.selected_part()?;
        let m = self.selection.as_ref()?;
        let l = &mut self.layers[self.current];
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                let c = m.get(x as u32, y as u32) as u32;
                if c == 0 {
                    continue;
                }
                let (lx, ly) = ((x - l.x) as u32, (y - l.y) as u32);
                let mut p = l.image.get(lx, ly);
                p[3] = ((p[3] as u32 * (255 - c) + 127) / 255) as u8;
                l.pixels().set(lx, ly, p);
            }
        }
        Some(r)
    }

    /// The selected part of the current layer, cut to the selection's size.
    pub fn copy_selection(&self) -> Option<Image> {
        let r = self.selected_part()?;
        let m = self.selection.as_ref()?;
        let l = &self.layers[self.current];
        let mut out = Image::new(r.w, r.h);
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                let c = m.get(x as u32, y as u32) as u32;
                let mut p = l.image.get((x - l.x) as u32, (y - l.y) as u32);
                p[3] = ((p[3] as u32 * c + 127) / 255) as u8;
                out.set((x - r.x) as u32, (y - r.y) as u32, p);
            }
        }
        Some(out)
    }

    /// Move the selected part to a new layer just above ("<name> cut").
    pub fn cut_to_layer(&mut self) -> Option<usize> {
        self.selection_to_layer("cut", true)
    }

    /// Copy the selected part to a new layer just above ("<name> copy").
    pub fn copy_to_layer(&mut self) -> Option<usize> {
        self.selection_to_layer("copy", false)
    }

    fn selection_to_layer(&mut self, word: &str, cut: bool) -> Option<usize> {
        let r = self.selected_part()?;
        let img = self.copy_selection()?;
        if cut {
            self.delete_selection();
        }
        let mut l = Layer::raster(&format!("{} {word}", self.layers[self.current].name), img);
        l.x = r.x;
        l.y = r.y;
        Some(self.add_layer(l))
    }
}

#[cfg(test)]
#[path = "select_tests.rs"]
mod tests;

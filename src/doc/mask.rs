//! A selection: how much of each picture pixel is chosen (0–255).

use super::image::Rect;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Mask {
    pub w: u32,
    pub h: u32,
    pub a: Vec<u8>,
}

impl Mask {
    /// Nothing chosen.
    pub fn new(w: u32, h: u32) -> Mask {
        Mask {
            w,
            h,
            a: vec![0; w as usize * h as usize],
        }
    }

    pub fn get(&self, x: u32, y: u32) -> u8 {
        self.a[(y * self.w + x) as usize]
    }

    /// Chosen in either (the larger coverage wins).
    pub fn union(&mut self, o: &Mask) {
        for (a, b) in self.a.iter_mut().zip(&o.a) {
            *a = (*a).max(*b);
        }
    }

    /// The smallest rectangle holding every pixel with any coverage.
    pub fn bounds(&self) -> Option<Rect> {
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for y in 0..self.h {
            let row = &self.a[(y * self.w) as usize..((y + 1) * self.w) as usize];
            if let Some(first) = row.iter().position(|&a| a > 0) {
                let last = row.iter().rposition(|&a| a > 0).unwrap_or(first);
                x0 = x0.min(first as u32);
                x1 = x1.max(last as u32);
                y0 = y0.min(y);
                y1 = y;
            }
        }
        (x0 != u32::MAX).then(|| Rect {
            x: x0 as i32,
            y: y0 as i32,
            w: x1 - x0 + 1,
            h: y1 - y0 + 1,
        })
    }

    pub fn invert(&mut self) {
        for a in &mut self.a {
            *a = 255 - *a;
        }
    }

    /// Pixels at least half chosen.
    pub fn count(&self) -> usize {
        self.a.iter().filter(|&&a| a >= 128).count()
    }
}

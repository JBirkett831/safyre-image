//! A picture's pixels: RGBA, 8 bits each, straight (not premultiplied) alpha.

/// A rectangle in picture pixels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub fn right(self) -> i32 {
        self.x + self.w as i32
    }

    pub fn bottom(self) -> i32 {
        self.y + self.h as i32
    }

    pub fn intersect(self, o: Rect) -> Option<Rect> {
        let (x0, y0) = (self.x.max(o.x), self.y.max(o.y));
        let (x1, y1) = (self.right().min(o.right()), self.bottom().min(o.bottom()));
        (x1 > x0 && y1 > y0).then(|| Rect {
            x: x0,
            y: y0,
            w: (x1 - x0) as u32,
            h: (y1 - y0) as u32,
        })
    }

    pub fn union(self, o: Rect) -> Rect {
        let (x0, y0) = (self.x.min(o.x), self.y.min(o.y));
        let (x1, y1) = (self.right().max(o.right()), self.bottom().max(o.bottom()));
        Rect {
            x: x0,
            y: y0,
            w: (x1 - x0) as u32,
            h: (y1 - y0) as u32,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    /// `w * h * 4` bytes, rows top to bottom.
    pub px: Vec<u8>,
}

impl Image {
    /// All transparent.
    pub fn new(w: u32, h: u32) -> Image {
        Image {
            w,
            h,
            px: vec![0; w as usize * h as usize * 4],
        }
    }

    pub fn bounds(&self) -> Rect {
        Rect {
            x: 0,
            y: 0,
            w: self.w,
            h: self.h,
        }
    }

    fn at(&self, x: u32, y: u32) -> usize {
        (y as usize * self.w as usize + x as usize) * 4
    }

    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        let i = self.at(x, y);
        [self.px[i], self.px[i + 1], self.px[i + 2], self.px[i + 3]]
    }

    pub fn set(&mut self, x: u32, y: u32, c: [u8; 4]) {
        let i = self.at(x, y);
        self.px[i..i + 4].copy_from_slice(&c);
    }

    /// The part of the picture inside `r` (clipped to the picture; parts
    /// outside come out transparent).
    pub fn crop(&self, r: Rect) -> Image {
        let mut out = Image::new(r.w, r.h);
        out.paste(self, -r.x, -r.y);
        out
    }

    /// Copy `src` over this picture with its top left at `(x, y)`,
    /// replacing pixels (no blending); the parts outside are dropped.
    pub fn paste(&mut self, src: &Image, x: i32, y: i32) {
        let to = Rect {
            x,
            y,
            w: src.w,
            h: src.h,
        };
        let Some(r) = to.intersect(self.bounds()) else {
            return;
        };
        let n = r.w as usize * 4;
        for row in 0..r.h as i32 {
            let (dy, sy) = (r.y + row, r.y + row - y);
            let d = self.at(r.x as u32, dy as u32);
            let s = src.at((r.x - x) as u32, sy as u32);
            self.px[d..d + n].copy_from_slice(&src.px[s..s + n]);
        }
    }
}

//! What to draw this frame (besides the picture), and what each spot does
//! when clicked. Logical pixels, origin top left.

/// The window's oval is shrunk by this, leaving room for meniscus's ring.
pub const FRAME: f32 = 0.94;
pub const UI_SIZE: f32 = 11.5;

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A glass bead: centre and radius. `dark`: the chosen one.
    Bead {
        x: f32,
        y: f32,
        r: f32,
        selected: bool,
        alpha: f32,
    },
    /// A white rounded backing: centre and size.
    Pill {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        alpha: f32,
    },
    /// A filled circle of one colour (straight RGBA).
    Dot {
        x: f32,
        y: f32,
        r: f32,
        rgba: [u8; 4],
        alpha: f32,
    },
    /// A built-in icon, `size` px square, centred; `grey` its shade.
    Icon {
        x: f32,
        y: f32,
        size: f32,
        name: &'static str,
        grey: f32,
        alpha: f32,
    },
    /// A picture the app handed the renderer under `key`, centred and
    /// `w`×`h`; `round` cuts it to a circle of radius w/2.
    Image {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        key: String,
        round: bool,
        alpha: f32,
    },
    /// One line of text, centred on `x`, `y`.
    Label {
        x: f32,
        y: f32,
        text: String,
        size: f32,
        grey: f32,
        alpha: f32,
    },
}

/// A clickable area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Area {
    Circle { x: f32, y: f32, r: f32 },
    Rect { x: f32, y: f32, w: f32, h: f32 },
}

impl Area {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        match *self {
            Area::Circle { x, y, r } => (px - x).powi(2) + (py - y).powi(2) <= r * r,
            Area::Rect { x, y, w, h } => px >= x && px <= x + w && py >= y && py <= y + h,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Scene<T> {
    pub items: Vec<Item>,
    /// Topmost last.
    pub targets: Vec<(Area, T)>,
}

impl<T> Default for Scene<T> {
    fn default() -> Scene<T> {
        Scene {
            items: Vec::new(),
            targets: Vec::new(),
        }
    }
}

/// What's under `(x, y)`, topmost first.
pub fn hit<T: Copy>(scene: &Scene<T>, x: f32, y: f32) -> Option<T> {
    scene
        .targets
        .iter()
        .rev()
        .find(|(a, _)| a.contains(x, y))
        .map(|(_, t)| *t)
}

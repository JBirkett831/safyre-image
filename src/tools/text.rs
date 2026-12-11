//! Text layers.

use cosmic_text::{
    Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, Style, SwashCache, Weight,
};
use serde::{Deserialize, Serialize};

use crate::doc::{compose::over, image::Image};

/// What a text layer says and how.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TextSpec {
    pub text: String,
    pub family: String,
    /// Pixels.
    pub size: f32,
    pub colour: [u8; 4],
    pub bold: bool,
    pub italic: bool,
}

/// Clear space around drawn text.
const PAD: i32 = 2;

/// Every installed font, ready to draw text with.
pub struct Fonts {
    system: FontSystem,
    cache: SwashCache,
}

impl Fonts {
    /// The system's fonts (slow the first time: it reads them all).
    pub fn load() -> Fonts {
        Fonts {
            system: FontSystem::new(),
            cache: SwashCache::new(),
        }
    }

    /// Font family names, sorted (ignoring case), each once.
    pub fn families(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .system
            .db()
            .faces()
            .filter_map(|f| f.families.first().map(|(n, _)| n.clone()))
            .collect();
        v.sort_by_key(|s| s.to_lowercase());
        v.dedup();
        v
    }

    fn has(&self, family: &str) -> bool {
        self.system.db().faces().any(|f| {
            f.families
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case(family))
        })
    }

    /// `t` drawn on a clear picture just big enough for it (plus a little
    /// room). Lines break only at `\n`.
    pub fn render(&mut self, t: &TextSpec) -> Image {
        let size = t.size.clamp(1.0, 2000.0);
        let family = if self.has(&t.family) {
            Family::Name(&t.family)
        } else if self.has("Inter") {
            Family::Name("Inter")
        } else {
            Family::SansSerif
        };
        let attrs = Attrs::new()
            .family(family)
            .weight(if t.bold { Weight::BOLD } else { Weight::NORMAL })
            .style(if t.italic {
                Style::Italic
            } else {
                Style::Normal
            });
        let mut buf = Buffer::new(&mut self.system, Metrics::new(size, size * 1.25));
        buf.set_size(None, None);
        buf.set_text(&t.text, &attrs, Shaping::Advanced, None);
        let colour = Color::rgba(t.colour[0], t.colour[1], t.colour[2], t.colour[3]);
        // Once to find where ink lands, once to lay it down.
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        buf.draw(
            &mut self.system,
            &mut self.cache,
            colour,
            |x, y, w, h, c| {
                if c.a() > 0 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x + w as i32);
                    y1 = y1.max(y + h as i32);
                }
            },
        );
        if x0 > x1 {
            return Image::new(1, 1);
        }
        let (w, h) = ((x1 - x0 + 2 * PAD) as u32, (y1 - y0 + 2 * PAD) as u32);
        let mut img = Image::new(w, h);
        buf.draw(
            &mut self.system,
            &mut self.cache,
            colour,
            |x, y, gw, gh, c| {
                if c.a() == 0 {
                    return;
                }
                for yy in y..y + gh as i32 {
                    for xx in x..x + gw as i32 {
                        let (px, py) = (xx - x0 + PAD, yy - y0 + PAD);
                        if px >= 0 && py >= 0 && (px as u32) < w && (py as u32) < h {
                            let b = img.get(px as u32, py as u32);
                            img.set(px as u32, py as u32, over(b, [c.r(), c.g(), c.b(), c.a()]));
                        }
                    }
                }
            },
        );
        img
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(text: &str, size: f32) -> TextSpec {
        TextSpec {
            text: text.into(),
            family: "Inter".into(),
            size,
            colour: [200, 30, 60, 255],
            bold: false,
            italic: false,
        }
    }

    #[test]
    fn renders_nonempty_with_colour() {
        let mut f = Fonts::load();
        let img = f.render(&spec("Hello", 32.0));
        assert!(img.w > 40 && img.h > 20, "{}x{}", img.w, img.h);
        assert!(
            img.px
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| *p == [200, 30, 60, 255])
        );
    }

    #[test]
    fn bigger_size_bigger_image() {
        let mut f = Fonts::load();
        let a = f.render(&spec("Hi", 20.0));
        let b = f.render(&spec("Hi", 60.0));
        assert!(b.w > a.w * 2 && b.h > a.h * 2);
    }

    #[test]
    fn newline_makes_taller() {
        let mut f = Fonts::load();
        let one = f.render(&spec("Hi", 30.0));
        let two = f.render(&spec("Hi\nthere", 30.0));
        assert!(two.h as f32 > one.h as f32 * 1.6);
    }

    #[test]
    fn unknown_family_falls_back() {
        let mut f = Fonts::load();
        let mut s = spec("Hi", 30.0);
        s.family = "No Such Font 12345".into();
        assert!(
            f.render(&s)
                .px
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[3] == 255)
        );
    }

    #[test]
    fn empty_text_is_tiny_and_clear() {
        let mut f = Fonts::load();
        let img = f.render(&spec("", 30.0));
        assert!(img.w >= 1 && img.h >= 1);
        assert!(img.px.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
    }

    #[test]
    fn families_nonempty_sorted() {
        let f = Fonts::load();
        let fam = f.families();
        assert!(fam.iter().any(|n| n == "Inter"));
        let mut sorted = fam.clone();
        sorted.sort_by_key(|s| s.to_lowercase());
        sorted.dedup();
        assert_eq!(fam, sorted);
    }
}

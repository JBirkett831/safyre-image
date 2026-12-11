//! The editor's own icons (tools, picture bead, arrows), drawn from small
//! built-in SVGs into alpha masks, coloured when drawn.

use super::text::Raster;

const STROKE: &str = r##"fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round""##;

/// The SVG body for icon `name` (24×24 box).
fn body(name: &str) -> Option<&'static str> {
    Some(match name {
        "move" => {
            "<path d='M12 3v18M3 12h18M12 3l-3 3M12 3l3 3M12 21l-3-3M12 21l3-3M3 12l3-3M3 12l3 3M21 12l-3-3M21 12l-3 3'/>"
        }
        "select" => "<path d='M6 3l13 7.5-5.5 1.5L10.5 18z'/><path d='M13.5 12l4 6'/>",
        "wand" => {
            "<path d='M4 20L14 10'/><path d='M17 3l.9 2.1L20 6l-2.1.9L17 9l-.9-2.1L14 6l2.1-.9z'/><path d='M8 4v2M7 5h2M20 13v2M19 14h2'/>"
        }
        "lasso" => "<ellipse cx='12' cy='9' rx='8' ry='5'/><path d='M7 13c-1 2 0 4 2 4s2 3 0 4'/>",
        "brush" => "<path d='M14 4l6 6-8 8-6-6z'/><path d='M6 12c-3 1-3 5-3 8 3 0 7 0 8-3'/>",
        "eraser" => "<path d='M8 20l-4-4 10-10 6 6-8 8z'/><path d='M8 20h12M9 11l6 6'/>",
        "text" => "<path d='M5 5h14M12 5v15M9 20h6'/>",
        "recolour" => {
            "<path d='M12 3s6 7 6 11a6 6 0 0 1-12 0c0-4 6-11 6-11z'/><path d='M12 9v11'/>"
        }
        "transform" => {
            "<rect x='6' y='6' width='12' height='12'/><path d='M3 8V3h5M16 3h5v5M21 16v5h-5M8 21H3v-5'/>"
        }
        "picture" => {
            "<rect x='3' y='5' width='18' height='14' rx='2'/><path d='M3 16l5-5 4 4 3-3 6 6'/><circle cx='16' cy='9' r='1.5'/>"
        }
        "plus" => "<path d='M12 5v14M5 12h14'/>",
        "up" => "<path d='M6 15l6-6 6 6'/>",
        "down" => "<path d='M6 9l6 6 6-6'/>",
        "paste" => "<rect x='6' y='5' width='12' height='16' rx='2'/><path d='M9 5V3h6v2'/>",
        "open" => "<path d='M3 7h6l2 2h10v10H3z'/>",
        "close" => "<path d='M7 7l10 10M17 7L7 17'/>",
        _ => return None,
    })
}

/// Icon `name` at `size` px: white, with coverage in alpha.
pub fn load(name: &str, size: u32) -> Option<Raster> {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g {STROKE}>{}</g></svg>"#,
        body(name)?
    );
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let k = size as f32 / 24.0;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(k, k),
        &mut pixmap.as_mut(),
    );
    let mut rgba = pixmap.take();
    for p in rgba.as_chunks_mut::<4>().0 {
        *p = [255, 255, 255, p[3]];
    }
    Some(Raster {
        width: size,
        height: size,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws() {
        for n in [
            "move",
            "select",
            "wand",
            "lasso",
            "brush",
            "eraser",
            "text",
            "recolour",
            "transform",
            "picture",
            "plus",
            "up",
            "down",
            "paste",
            "open",
            "close",
        ] {
            let r = load(n, 32).unwrap_or_else(|| panic!("{n}"));
            assert!(
                r.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 128),
                "{n} is blank"
            );
        }
        assert!(load("nope", 32).is_none());
    }
}

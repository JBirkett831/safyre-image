//! Opening PNG, JPEG, WebP and GIF (first frame) as RGBA.

use std::{fmt, io::Cursor, path::Path};

use crate::doc::image::Image;

/// The largest side and area a picture may have.
pub const MAX_SIDE: u32 = 16384;
pub const MAX_PIXELS: u64 = 100_000_000;
/// The biggest picture file read (bigger files aren't opened at all).
pub const MAX_FILE: u64 = 1024 * 1024 * 1024;

#[derive(Debug)]
pub enum LoadError {
    TooBig,
    NotAPicture,
    Broken(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            LoadError::TooBig => "This picture is too big to open (largest is 16384 × 16384).",
            LoadError::NotAPicture => "That file isn't a picture Safyre Image can open.",
            LoadError::Broken(_) => "This picture couldn't be read.",
        })
    }
}

impl std::error::Error for LoadError {}

/// Whether a `w`×`h` picture is within the limits (and not empty).
pub fn fits(w: u32, h: u32) -> bool {
    w > 0 && h > 0 && w <= MAX_SIDE && h <= MAX_SIDE && w as u64 * h as u64 <= MAX_PIXELS
}

/// How big a picture being read may be.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub side: u32,
    pub pixels: u64,
}

/// Pictures brought in from outside.
pub const IMPORT: Limits = Limits {
    side: MAX_SIDE,
    pixels: MAX_PIXELS,
};

/// The app's own kept layers: never refused for being a little over the
/// import limits, so whatever was kept can be reopened.
pub const KEPT: Limits = Limits {
    side: 2 * MAX_SIDE,
    pixels: MAX_SIDE as u64 * MAX_SIDE as u64,
};

fn check(w: u32, h: u32, lim: Limits) -> Result<(), LoadError> {
    let ok = w <= lim.side && h <= lim.side && w as u64 * h as u64 <= lim.pixels;
    if w > 0 && h > 0 && ok {
        Ok(())
    } else if w == 0 || h == 0 {
        Err(LoadError::Broken("empty picture".into()))
    } else {
        Err(LoadError::TooBig)
    }
}

fn broken(e: impl fmt::Display) -> LoadError {
    LoadError::Broken(e.to_string())
}

/// Read the picture at `path` (its kind told by its first bytes).
pub fn open(path: &Path) -> Result<Image, LoadError> {
    open_with(path, IMPORT)
}

/// Read the picture at `path` within `lim`.
pub fn open_with(path: &Path, lim: Limits) -> Result<Image, LoadError> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(broken)?;
    // Look at the start first: a big file that isn't a picture (a video
    // copied by mistake) is never read in.
    let mut head = [0u8; 16];
    let n = f.read(&mut head).map_err(broken)?;
    if !is_picture(&head[..n]) {
        return Err(LoadError::NotAPicture);
    }
    let len = f.metadata().map_err(broken)?.len();
    if len > MAX_FILE {
        return Err(LoadError::TooBig);
    }
    let mut bytes = head[..n].to_vec();
    f.read_to_end(&mut bytes).map_err(broken)?;
    decode_with(&bytes, lim)
}

/// Whether `head` (a file's first bytes) starts a picture this can read.
fn is_picture(head: &[u8]) -> bool {
    head.starts_with(b"\x89PNG\r\n\x1a\n")
        || head.starts_with(&[0xFF, 0xD8, 0xFF])
        || (head.len() >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"WEBP")
        || head.starts_with(b"GIF87a")
        || head.starts_with(b"GIF89a")
}

/// Read a picture from its file bytes.
pub fn decode(bytes: &[u8]) -> Result<Image, LoadError> {
    decode_with(bytes, IMPORT)
}

pub fn decode_with(bytes: &[u8], lim: Limits) -> Result<Image, LoadError> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(bytes, lim)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        jpeg(bytes, lim)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        webp(bytes, lim)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        gif(bytes, lim)
    } else {
        Err(LoadError::NotAPicture)
    }
}

fn png(bytes: &[u8], lim: Limits) -> Result<Image, LoadError> {
    let mut d = png::Decoder::new(Cursor::new(bytes));
    d.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    {
        let info = d.read_header_info().map_err(broken)?;
        check(info.width, info.height, lim)?;
    }
    let mut r = d.read_info().map_err(broken)?;
    let mut buf = vec![0; r.output_buffer_size()];
    let frame = r.next_frame(&mut buf).map_err(broken)?;
    let (w, h) = (frame.width, frame.height);
    let data = &buf[..frame.buffer_size()];
    let mut px = Vec::with_capacity(w as usize * h as usize * 4);
    match frame.color_type {
        png::ColorType::Rgba => px.extend_from_slice(data),
        png::ColorType::Rgb => data
            .as_chunks::<3>()
            .0
            .iter()
            .for_each(|c| px.extend_from_slice(&[c[0], c[1], c[2], 255])),
        png::ColorType::GrayscaleAlpha => data
            .as_chunks::<2>()
            .0
            .iter()
            .for_each(|c| px.extend_from_slice(&[c[0], c[0], c[0], c[1]])),
        png::ColorType::Grayscale => data
            .iter()
            .for_each(|&g| px.extend_from_slice(&[g, g, g, 255])),
        png::ColorType::Indexed => return Err(broken("palette not expanded")),
    }
    Ok(Image { w, h, px })
}

fn jpeg(bytes: &[u8], lim: Limits) -> Result<Image, LoadError> {
    use zune_jpeg::zune_core::{colorspace::ColorSpace, options::DecoderOptions};
    let opts = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGBA)
        .set_max_width(lim.side as usize)
        .set_max_height(lim.side as usize);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(bytes, opts);
    d.decode_headers().map_err(|e| match e {
        zune_jpeg::errors::DecodeErrors::LargeDimensions(_) => LoadError::TooBig,
        e => broken(format!("{e:?}")),
    })?;
    let (w, h) = d.dimensions().ok_or_else(|| broken("no size"))?;
    check(w as u32, h as u32, lim)?;
    let px = d.decode().map_err(|e| broken(format!("{e:?}")))?;
    if px.len() != w * h * 4 {
        return Err(broken("short JPEG"));
    }
    Ok(Image {
        w: w as u32,
        h: h as u32,
        px,
    })
}

fn webp(bytes: &[u8], lim: Limits) -> Result<Image, LoadError> {
    let mut d = image_webp::WebPDecoder::new(Cursor::new(bytes)).map_err(broken)?;
    let (w, h) = d.dimensions();
    check(w, h, lim)?;
    let mut buf = vec![0; d.output_buffer_size().ok_or_else(|| broken("size"))?];
    d.read_image(&mut buf).map_err(broken)?;
    let px = if d.has_alpha() {
        buf
    } else {
        buf.as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect()
    };
    Ok(Image { w, h, px })
}

fn gif(bytes: &[u8], lim: Limits) -> Result<Image, LoadError> {
    let mut o = gif::DecodeOptions::new();
    o.set_color_output(gif::ColorOutput::RGBA);
    let mut d = o.read_info(Cursor::new(bytes)).map_err(broken)?;
    let (w, h) = (d.width() as u32, d.height() as u32);
    check(w, h, lim)?;
    let mut img = Image::new(w, h);
    let f = d
        .read_next_frame()
        .map_err(broken)?
        .ok_or_else(|| broken("no frames"))?;
    let part = Image {
        w: f.width as u32,
        h: f.height as u32,
        px: f.buffer.to_vec(),
    };
    if part.px.len() != part.w as usize * part.h as usize * 4 {
        return Err(broken("short GIF frame"));
    }
    img.paste(&part, f.left as i32, f.top as i32);
    Ok(img)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fx(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    #[test]
    fn decodes_each_format_to_rgba() {
        let i = open(&fx("rgba.png")).unwrap();
        assert_eq!((i.w, i.h), (3, 2));
        assert_eq!(i.get(0, 0), [255, 0, 0, 255]);
        assert_eq!(i.get(1, 0), [10, 20, 30, 128]);
        let g = open(&fx("gray.png")).unwrap();
        assert_eq!((g.w, g.h), (4, 3));
        assert_eq!(g.get(3, 2), [77, 77, 77, 255]);
        let p = open(&fx("indexed.png")).unwrap();
        assert_eq!((p.w, p.h), (5, 2));
        assert_eq!(p.get(1, 0), [250, 10, 10, 255]);
        assert_eq!(p.get(0, 0), [0, 0, 0, 255]);
        let j = open(&fx("photo.jpg")).unwrap();
        assert_eq!((j.w, j.h), (16, 8));
        let c = j.get(5, 5);
        assert!(
            (c[0] as i32 - 200).abs() < 6 && (c[1] as i32 - 100).abs() < 6 && c[3] == 255,
            "{c:?}"
        );
        let w = open(&fx("a.webp")).unwrap();
        assert_eq!((w.w, w.h), (6, 4));
        assert_eq!(w.get(2, 2), [0, 128, 255, 200]);
    }

    #[test]
    fn gif_takes_first_frame() {
        let g = open(&fx("anim.gif")).unwrap();
        assert_eq!((g.w, g.h), (7, 5));
        assert_eq!(g.get(3, 3), [255, 0, 0, 255]);
    }

    #[test]
    fn sniffs_not_extension() {
        let i = open(&fx("really-png.jpg")).unwrap();
        assert_eq!(i.get(0, 0), [255, 0, 0, 255]);
    }

    #[test]
    fn refuses_too_big_before_allocating() {
        assert!(matches!(
            open(&fx("huge-header.png")),
            Err(LoadError::TooBig)
        ));
        assert_eq!(
            LoadError::TooBig.to_string(),
            "This picture is too big to open (largest is 16384 × 16384)."
        );
    }

    #[test]
    fn text_file_is_not_a_picture() {
        let e = open(&fx("notes.txt")).unwrap_err();
        assert!(matches!(e, LoadError::NotAPicture));
        assert_eq!(
            e.to_string(),
            "That file isn't a picture Safyre Image can open."
        );
        assert!(matches!(
            decode(b"\x89PNG\r\n\x1a\nbroken"),
            Err(LoadError::Broken(_))
        ));
        assert_eq!(
            LoadError::Broken("x".into()).to_string(),
            "This picture couldn't be read."
        );
    }

    #[test]
    fn size_limits() {
        assert!(fits(16384, 6103));
        assert!(!fits(16385, 1));
        assert!(!fits(10_001, 10_000));
        assert!(!fits(0, 5));
    }
}

#[cfg(test)]
mod big_file_tests {
    use super::*;

    #[test]
    fn huge_non_picture_is_refused_without_reading_it() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("video.mkv");
        let f = std::fs::File::create(&p).unwrap();
        f.set_len(600 * 1024 * 1024).unwrap();
        let t = std::time::Instant::now();
        assert!(matches!(open(&p), Err(LoadError::NotAPicture)));
        assert!(
            t.elapsed().as_millis() < 50,
            "read it all: {:?}",
            t.elapsed()
        );
    }

    #[test]
    fn picture_file_over_the_cap_is_too_big() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("huge.png");
        std::fs::write(&p, b"\x89PNG\r\n\x1a\n").unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&p)
            .unwrap()
            .set_len(MAX_FILE + 1)
            .unwrap();
        assert!(matches!(open(&p), Err(LoadError::TooBig)));
    }
}

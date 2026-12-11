//! Writing pictures: PNG (keeps see-through parts) and JPEG (on white).

use std::{io::Write, path::Path};

use crate::doc::{compose::over, image::Image};

/// `img` as a PNG file (see-through parts kept).
pub fn png(img: &Image) -> Vec<u8> {
    encode_png(img, png::Compression::Default)
}

/// Quicker to write, a little bigger: for the app's own kept layers.
pub fn png_fast(img: &Image) -> Vec<u8> {
    encode_png(img, png::Compression::Fast)
}

fn encode_png(img: &Image, level: png::Compression) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, img.w, img.h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.set_compression(level);
        let mut w = e.write_header().expect("PNG header into memory");
        w.write_image_data(&img.px).expect("PNG data into memory");
    }
    out
}

/// `img` as a JPEG file at `quality` (1–100), laid on white first.
pub fn jpeg(img: &Image, quality: u8) -> Vec<u8> {
    let rgb: Vec<u8> = img
        .px
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|c| {
            let o = over([255, 255, 255, 255], [c[0], c[1], c[2], c[3]]);
            [o[0], o[1], o[2]]
        })
        .collect();
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, quality.clamp(1, 100))
        .encode(
            &rgb,
            img.w as u16,
            img.h as u16,
            jpeg_encoder::ColorType::Rgb,
        )
        .expect("JPEG into memory");
    out
}

/// Write `bytes` to `path` so that `path` is either the old file or the
/// whole new one, never half: a temp file beside it, synced, renamed over.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let r = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::image::Image;

    #[test]
    fn png_round_trip_keeps_alpha() {
        let mut i = Image::new(3, 2);
        i.set(1, 1, [9, 8, 7, 66]);
        let back = crate::io::load::decode(&png(&i)).unwrap();
        assert_eq!(back, i);
    }

    #[test]
    fn jpeg_flattens_on_white() {
        let mut i = Image::new(16, 16);
        for y in 0..16 {
            i.set(0, y, [0, 0, 0, 255]);
        }
        let back = crate::io::load::decode(&jpeg(&i, 90)).unwrap();
        let c = back.get(12, 8);
        assert!(
            c[0] > 245 && c[1] > 245 && c[2] > 245 && c[3] == 255,
            "{c:?}"
        );
    }

    #[test]
    fn write_atomic_replaces_whole() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.png");
        std::fs::write(&p, b"old old old old").unwrap();
        write_atomic(&p, b"new").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"new");
        let left: Vec<_> = std::fs::read_dir(d.path()).unwrap().collect();
        assert_eq!(left.len(), 1);
    }
}

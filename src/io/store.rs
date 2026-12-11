//! Kept pictures: every picture's layers, saved by the app so the owner
//! never handles project files. One folder per picture:
//! `pictures/<id>/manifest.json`, `layer-<n>.png`, `thumb.png`.

use std::{
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{
    doc::{Doc, Layer, LayerKind, compose::flatten},
    io::{load, save},
    tools::{text::TextSpec, transform::resize},
};

/// Shown when the picture came from nowhere (pasted or new).
const UNTITLED: &str = "Untitled";
/// How many kept pictures the start screen shows.
pub const RECENT: usize = 24;
const THUMB: u32 = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Id(pub String);

impl Id {
    /// Only names this store makes (hex and dashes), so an id can never
    /// point outside the pictures folder.
    fn valid(&self) -> bool {
        !self.0.is_empty() && self.0.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub id: Id,
    pub name: String,
    pub changed: SystemTime,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    version: u32,
    name: String,
    w: u32,
    h: u32,
    current: usize,
    origin: Option<PathBuf>,
    /// Seconds since 1970.
    changed: f64,
    layers: Vec<LayerEntry>,
}

#[derive(Serialize, Deserialize)]
struct LayerEntry {
    name: String,
    x: i32,
    y: i32,
    visible: bool,
    file: String,
    text: Option<TextSpec>,
}

#[derive(Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: PathBuf) -> Store {
        Store { root }
    }

    /// `$XDG_DATA_HOME/safyre-image` (else `~/.local/share/safyre-image`).
    pub fn default_root() -> PathBuf {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
            })
            .join("safyre-image")
    }

    fn pictures(&self) -> PathBuf {
        self.root.join("pictures")
    }

    fn dir(&self, id: &Id, suffix: &str) -> PathBuf {
        self.pictures().join(format!("{}{suffix}", id.0))
    }

    /// A new picture's id (nothing is written until it's saved).
    pub fn create(&self, _origin: Option<&Path>) -> Id {
        use std::hash::{BuildHasher, Hasher};
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(now.as_nanos());
        h.write_u32(std::process::id());
        Id(format!("{:x}-{:016x}", now.as_millis(), h.finish()))
    }

    /// Keep `doc` as picture `id`: written beside, then swapped in, so a
    /// crash leaves either the old picture or the new one, never half.
    pub fn save(&self, id: &Id, doc: &Doc, origin: Option<&Path>) -> io::Result<()> {
        if !id.valid() {
            return Err(io::Error::other("bad picture id"));
        }
        let (main, tmp, old) = (self.dir(id, ""), self.dir(id, ".tmp"), self.dir(id, ".old"));
        if tmp.exists() {
            std::fs::remove_dir_all(&tmp)?;
        }
        std::fs::create_dir_all(&tmp)?;
        let mut layers = Vec::new();
        for (n, l) in doc.layers.iter().enumerate() {
            let file = format!("layer-{n}.png");
            write_synced(&tmp.join(&file), &save::png(&l.image))?;
            layers.push(LayerEntry {
                name: l.name.clone(),
                x: l.x,
                y: l.y,
                visible: l.visible,
                file,
                text: match &l.kind {
                    LayerKind::Text(t) => Some(t.clone()),
                    LayerKind::Raster => None,
                },
            });
        }
        let flat = flatten(doc);
        let k = THUMB as f32 / doc.w.max(doc.h).max(1) as f32;
        let thumb = if k < 1.0 {
            resize(
                &flat,
                (doc.w as f32 * k).round() as u32,
                (doc.h as f32 * k).round() as u32,
            )
        } else {
            flat
        };
        write_synced(&tmp.join("thumb.png"), &save::png(&thumb))?;
        let m = Manifest {
            version: 1,
            name: origin
                .and_then(|o| o.file_stem())
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| UNTITLED.to_string()),
            w: doc.w,
            h: doc.h,
            current: doc.current,
            origin: origin.map(Path::to_path_buf),
            changed: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs_f64(),
            layers,
        };
        write_synced(
            &tmp.join("manifest.json"),
            serde_json::to_string_pretty(&m)?.as_bytes(),
        )?;
        if main.exists() {
            if old.exists() {
                std::fs::remove_dir_all(&old)?;
            }
            std::fs::rename(&main, &old)?;
        }
        std::fs::rename(&tmp, &main)?;
        if old.exists() {
            std::fs::remove_dir_all(&old)?;
        }
        Ok(())
    }

    /// The folder holding the last complete save of `id`.
    fn complete(&self, id: &Id) -> Option<PathBuf> {
        if !id.valid() {
            return None;
        }
        [self.dir(id, ""), self.dir(id, ".old")]
            .into_iter()
            .find(|d| d.join("manifest.json").is_file())
    }

    fn manifest(dir: &Path) -> io::Result<Manifest> {
        let text = std::fs::read_to_string(dir.join("manifest.json"))?;
        serde_json::from_str(&text).map_err(io::Error::other)
    }

    /// Picture `id` and the file it first came from.
    pub fn load(&self, id: &Id) -> io::Result<(Doc, Option<PathBuf>)> {
        let dir = self
            .complete(id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such picture"))?;
        let m = Self::manifest(&dir)?;
        let mut layers = Vec::new();
        for e in m.layers {
            if e.file.contains('/') {
                return Err(io::Error::other("bad layer file"));
            }
            let image =
                load::open_with(&dir.join(&e.file), load::KEPT).map_err(io::Error::other)?;
            let mut l = Layer::raster(&e.name, image);
            l.x = e.x;
            l.y = e.y;
            l.visible = e.visible;
            if let Some(t) = e.text {
                l.kind = LayerKind::Text(t);
            }
            layers.push(l);
        }
        if layers.is_empty() {
            return Err(io::Error::other("no layers"));
        }
        let current = m.current.min(layers.len() - 1);
        Ok((
            Doc {
                w: m.w,
                h: m.h,
                layers,
                current,
                selection: None,
            },
            m.origin,
        ))
    }

    /// Kept pictures, last changed first; at most [`RECENT`]. Broken ones
    /// are left out (and left alone).
    pub fn recent(&self) -> Vec<Recent> {
        let Ok(rd) = std::fs::read_dir(self.pictures()) else {
            return Vec::new();
        };
        let mut seen = std::collections::HashSet::new();
        let mut out: Vec<Recent> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let id = Id(name.trim_end_matches(".old").to_string());
                if name.ends_with(".tmp") || !seen.insert(id.0.clone()) {
                    return None;
                }
                let m = Self::manifest(&self.complete(&id)?).ok()?;
                Some(Recent {
                    id,
                    name: m.name,
                    changed: UNIX_EPOCH + std::time::Duration::from_secs_f64(m.changed.max(0.0)),
                })
            })
            .collect();
        out.sort_by_key(|r| std::cmp::Reverse(r.changed));
        out.truncate(RECENT);
        out
    }

    /// Throw picture `id` away for good.
    pub fn forget(&self, id: &Id) {
        if !id.valid() {
            return;
        }
        for s in ["", ".old", ".tmp"] {
            let _ = std::fs::remove_dir_all(self.dir(id, s));
        }
    }

    /// A small flattened preview of `id`.
    pub fn thumb(&self, id: &Id) -> Option<crate::doc::image::Image> {
        load::open(&self.complete(id)?.join("thumb.png")).ok()
    }
}

fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Doc, Layer, LayerKind, image::Image};
    use crate::tools::text::TextSpec;

    fn doc() -> Doc {
        let mut img = Image::new(5, 4);
        img.set(1, 1, [1, 2, 3, 200]);
        let mut d = Doc::from_image(img, "Character");
        let mut eyes = Layer::raster("Eyes", Image::new(2, 1));
        eyes.pixels().set(0, 0, [40, 160, 150, 255]);
        eyes.x = 2;
        eyes.y = -1;
        eyes.visible = false;
        d.add_layer(eyes);
        let mut t = Layer::raster("Title", Image::new(3, 3));
        t.kind = LayerKind::Text(TextSpec {
            text: "Hi".into(),
            family: "Inter".into(),
            size: 20.0,
            colour: [0, 0, 0, 255],
            bold: true,
            italic: false,
        });
        d.add_layer(t);
        d.current = 1;
        d
    }

    #[test]
    fn save_load_round_trip_layers_and_text() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::new(dir.path().to_path_buf());
        let origin = std::path::PathBuf::from("/home/x/Pictures/cat.png");
        let id = s.create(Some(&origin));
        let d = doc();
        s.save(&id, &d, Some(&origin)).unwrap();
        let (back, o) = s.load(&id).unwrap();
        assert_eq!(o.as_deref(), Some(origin.as_path()));
        assert_eq!((back.w, back.h, back.current), (5, 4, 1));
        assert_eq!(back.layers.len(), 3);
        for (a, b) in back.layers.iter().zip(&d.layers) {
            assert_eq!(
                (&a.name, a.x, a.y, a.visible, &a.image, &a.kind),
                (&b.name, b.x, b.y, b.visible, &b.image, &b.kind)
            );
        }
        assert!(s.thumb(&id).is_some());
    }

    #[test]
    fn recent_newest_first_max_24() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::new(dir.path().to_path_buf());
        let mut ids = Vec::new();
        for _ in 0..26 {
            let id = s.create(None);
            s.save(&id, &Doc::new(2, 2), None).unwrap();
            ids.push(id);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let r = s.recent();
        assert_eq!(r.len(), 24);
        assert_eq!(r[0].id, ids[25]);
        assert_eq!(r[23].id, ids[2]);
        assert_eq!(r[0].name, "Untitled");
        // Nothing is thrown away: older ones still load.
        assert!(s.load(&ids[0]).is_ok());
    }

    #[test]
    fn name_comes_from_origin() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::new(dir.path().to_path_buf());
        let id = s.create(Some(std::path::Path::new("/a/b/My Cat.jpeg")));
        s.save(
            &id,
            &Doc::new(2, 2),
            Some(std::path::Path::new("/a/b/My Cat.jpeg")),
        )
        .unwrap();
        assert_eq!(s.recent()[0].name, "My Cat");
    }

    #[test]
    fn forget_removes() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::new(dir.path().to_path_buf());
        let id = s.create(None);
        s.save(&id, &Doc::new(2, 2), None).unwrap();
        s.forget(&id);
        assert!(s.recent().is_empty());
        assert!(s.load(&id).is_err());
    }

    #[test]
    fn interrupted_save_keeps_previous() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::new(dir.path().to_path_buf());
        let id = s.create(None);
        let d = doc();
        s.save(&id, &d, None).unwrap();
        // A save that died half way leaves its unfinished folder behind…
        let tmp = dir.path().join("pictures").join(format!("{}.tmp", id.0));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("manifest.json"), b"{ half").unwrap();
        let (back, _) = s.load(&id).unwrap();
        assert_eq!(back.layers.len(), 3);
        // …and one that died between the two renames leaves only the old.
        let main = dir.path().join("pictures").join(&id.0);
        let old = dir.path().join("pictures").join(format!("{}.old", id.0));
        std::fs::rename(&main, &old).unwrap();
        let (back, _) = s.load(&id).unwrap();
        assert_eq!(back.layers.len(), 3);
        assert_eq!(s.recent().len(), 1);
        s.save(&id, &Doc::new(3, 3), None).unwrap();
        assert!(!tmp.exists() && !old.exists());
        assert_eq!(s.load(&id).unwrap().0.w, 3);
    }

    #[test]
    fn broken_manifest_skipped_in_recent() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::new(dir.path().to_path_buf());
        let good = s.create(None);
        s.save(&good, &Doc::new(2, 2), None).unwrap();
        let bad = dir.path().join("pictures").join("bad");
        std::fs::create_dir_all(&bad).unwrap();
        std::fs::write(bad.join("manifest.json"), b"not json").unwrap();
        let r = s.recent();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, good);
    }

    #[test]
    fn ids_are_unique_and_safe() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::new(dir.path().to_path_buf());
        let a = s.create(None);
        let b = s.create(None);
        assert_ne!(a, b);
        assert!(a.0.chars().all(|c| c.is_ascii_hexdigit() || c == '-'));
        assert!(s.load(&Id("../../etc".into())).is_err());
    }
}

#[cfg(test)]
mod limit_tests {
    use super::*;
    use crate::doc::{Doc, image::Image};

    #[test]
    fn kept_layer_bigger_than_import_limit_reopens() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::new(dir.path().to_path_buf());
        let id = s.create(None);
        let d = Doc::from_image(Image::new(16400, 2), "wide");
        s.save(&id, &d, None).unwrap();
        assert_eq!(s.load(&id).unwrap().0.layers[0].image.w, 16400);
    }
}

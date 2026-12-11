//! Pictures on the clipboard, through wl-paste and wl-copy.

use std::{
    fmt,
    io::{self, Write},
    process::{Command, Stdio},
};

use crate::{
    doc::image::Image,
    io::{
        load::{self, LoadError},
        portal::uri_path,
        save,
    },
};

/// Runs the clipboard tools (a fake one in tests).
pub trait Runner {
    /// Run `prog args`; whether it worked, and what it printed.
    fn output(&self, prog: &str, args: &[&str]) -> io::Result<(bool, Vec<u8>)>;
    /// Run `prog args` with `data` on its input.
    fn input(&self, prog: &str, args: &[&str], data: &[u8]) -> io::Result<bool>;
}

pub struct SystemRunner;

impl Runner for SystemRunner {
    fn output(&self, prog: &str, args: &[&str]) -> io::Result<(bool, Vec<u8>)> {
        let o = Command::new(prog)
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()?;
        Ok((o.status.success(), o.stdout))
    }

    fn input(&self, prog: &str, args: &[&str], data: &[u8]) -> io::Result<bool> {
        let mut child = Command::new(prog)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        if let Some(mut i) = child.stdin.take() {
            i.write_all(data)?;
        }
        Ok(child.wait()?.success())
    }
}

#[derive(Debug)]
pub enum PasteError {
    NoPicture,
    TooBig,
    Broken,
}

impl fmt::Display for PasteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PasteError::NoPicture => f.write_str("The clipboard has no picture"),
            PasteError::TooBig => LoadError::TooBig.fmt(f),
            PasteError::Broken => f.write_str("The picture on the clipboard couldn't be read."),
        }
    }
}

impl From<LoadError> for PasteError {
    fn from(e: LoadError) -> PasteError {
        match e {
            LoadError::TooBig => PasteError::TooBig,
            LoadError::NotAPicture => PasteError::NoPicture,
            LoadError::Broken(_) => PasteError::Broken,
        }
    }
}

/// Picture kinds to ask for, best first.
const PREFERRED: [&str; 4] = ["image/png", "image/webp", "image/jpeg", "image/gif"];

/// The picture on the clipboard: an image itself, or a copied picture file
/// on this computer. Never fetches anything from the network.
pub fn paste_image(r: &dyn Runner) -> Result<Image, PasteError> {
    let (ok, list) = r
        .output("wl-paste", &["--list-types"])
        .map_err(|_| PasteError::NoPicture)?;
    if !ok {
        return Err(PasteError::NoPicture);
    }
    let list = String::from_utf8_lossy(&list);
    let types: Vec<&str> = list.lines().map(str::trim).collect();
    let pick = PREFERRED
        .iter()
        .find(|t| types.contains(t))
        .copied()
        .or_else(|| types.iter().find(|t| t.starts_with("image/")).copied());
    if let Some(t) = pick {
        let (ok, bytes) = r
            .output("wl-paste", &["--type", t])
            .map_err(|_| PasteError::NoPicture)?;
        if !ok || bytes.is_empty() {
            return Err(PasteError::NoPicture);
        }
        return Ok(load::decode(&bytes)?);
    }
    if types.contains(&"text/uri-list") {
        let (ok, bytes) = r
            .output("wl-paste", &["--type", "text/uri-list"])
            .map_err(|_| PasteError::NoPicture)?;
        let text = String::from_utf8_lossy(&bytes);
        let first = text
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#'));
        if ok && let Some(path) = first.and_then(uri_path) {
            return Ok(load::open(&path)?);
        }
    }
    Err(PasteError::NoPicture)
}

/// Put `img` on the clipboard as a PNG.
pub fn copy_image(r: &dyn Runner, img: &Image) -> io::Result<()> {
    if r.input("wl-copy", &["--type", "image/png"], &save::png(img))? {
        Ok(())
    } else {
        Err(io::Error::other("wl-copy failed"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::image::Image;
    use std::{cell::RefCell, collections::HashMap};

    #[derive(Default)]
    struct Fake {
        out: HashMap<String, (bool, Vec<u8>)>,
        sent: RefCell<Vec<(String, Vec<u8>)>>,
    }

    impl Fake {
        fn with(mut self, cmd: &str, ok: bool, bytes: &[u8]) -> Fake {
            self.out.insert(cmd.into(), (ok, bytes.to_vec()));
            self
        }
    }

    impl Runner for Fake {
        fn output(&self, prog: &str, args: &[&str]) -> std::io::Result<(bool, Vec<u8>)> {
            let key = format!("{prog} {}", args.join(" "));
            Ok(self.out.get(&key).cloned().unwrap_or((false, Vec::new())))
        }
        fn input(&self, prog: &str, args: &[&str], data: &[u8]) -> std::io::Result<bool> {
            self.sent
                .borrow_mut()
                .push((format!("{prog} {}", args.join(" ")), data.to_vec()));
            Ok(true)
        }
    }

    fn png_of(c: [u8; 4]) -> Vec<u8> {
        let mut i = Image::new(2, 1);
        i.set(0, 0, c);
        crate::io::save::png(&i)
    }

    #[test]
    fn paste_prefers_png() {
        let f = Fake::default()
            .with(
                "wl-paste --list-types",
                true,
                b"text/html\nimage/jpeg\nimage/png\n",
            )
            .with("wl-paste --type image/png", true, &png_of([1, 2, 3, 255]))
            .with("wl-paste --type image/jpeg", true, b"not used");
        assert_eq!(paste_image(&f).unwrap().get(0, 0), [1, 2, 3, 255]);
    }

    #[test]
    fn paste_falls_back_to_jpeg() {
        let jpg = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/photo.jpg"
        ))
        .unwrap();
        let f = Fake::default()
            .with("wl-paste --list-types", true, b"image/jpeg\n")
            .with("wl-paste --type image/jpeg", true, &jpg);
        assert_eq!(paste_image(&f).unwrap().w, 16);
    }

    #[test]
    fn paste_any_image_type() {
        let f = Fake::default()
            .with("wl-paste --list-types", true, b"image/x-weird\n")
            .with(
                "wl-paste --type image/x-weird",
                true,
                &png_of([5, 5, 5, 255]),
            );
        assert_eq!(paste_image(&f).unwrap().get(0, 0), [5, 5, 5, 255]);
    }

    #[test]
    fn paste_uri_list_local_file() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/rgba.png");
        let uri = format!("# copied\nfile://{}\n", path.replace(' ', "%20"));
        let f = Fake::default()
            .with(
                "wl-paste --list-types",
                true,
                b"text/uri-list\ntext/plain\n",
            )
            .with("wl-paste --type text/uri-list", true, uri.as_bytes());
        assert_eq!(paste_image(&f).unwrap().get(0, 0), [255, 0, 0, 255]);
    }

    #[test]
    fn paste_remote_uri_refused() {
        let f = Fake::default()
            .with("wl-paste --list-types", true, b"text/uri-list\n")
            .with(
                "wl-paste --type text/uri-list",
                true,
                b"https://example.com/cat.png\n",
            );
        assert!(matches!(paste_image(&f), Err(PasteError::NoPicture)));
    }

    #[test]
    fn paste_without_image_is_a_note() {
        let text = Fake::default()
            .with("wl-paste --list-types", true, b"text/plain\nUTF8_STRING\n")
            .with("wl-paste --type text/plain", true, b"hello");
        let e = paste_image(&text).unwrap_err();
        assert!(matches!(e, PasteError::NoPicture));
        assert_eq!(e.to_string(), "The clipboard has no picture");
        let nothing = Fake::default();
        assert!(matches!(paste_image(&nothing), Err(PasteError::NoPicture)));
        let broken = Fake::default()
            .with("wl-paste --list-types", true, b"image/png\n")
            .with("wl-paste --type image/png", true, b"\x89PNG\r\n\x1a\nnope");
        assert!(matches!(paste_image(&broken), Err(PasteError::Broken)));
    }

    #[test]
    fn copy_sends_png() {
        let f = Fake::default();
        let mut i = Image::new(1, 1);
        i.set(0, 0, [9, 9, 9, 99]);
        copy_image(&f, &i).unwrap();
        let sent = f.sent.borrow();
        assert_eq!(sent[0].0, "wl-copy --type image/png");
        assert_eq!(crate::io::load::decode(&sent[0].1).unwrap(), i);
    }
}

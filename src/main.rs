//! `safyre-image [FILE]`: open Safyre Image, with FILE if given.
//! `--new [WxH]` starts a new picture, `--paste` one from the clipboard,
//! `--kept ID` a kept picture (used when opening another picture in its
//! own drop).

use std::path::PathBuf;

use safyre_image::app::{Start, run};

const USAGE: &str = "usage: safyre-image [FILE | --new [WxH] | --paste | --kept ID]";

fn main() {
    let mut start = Start::Nothing;
    let mut demo = None;
    let mut args = std::env::args_os().skip(1).peekable();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return;
            }
            Some("--version") => {
                println!("safyre-image {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            Some("--new") => {
                let size = args.peek().and_then(|a| a.to_str()).and_then(parse_size);
                if size.is_some() {
                    args.next();
                }
                start = Start::New(size);
            }
            Some("--paste") => start = Start::Paste,
            Some("--kept") => match args.next().and_then(|a| a.into_string().ok()) {
                Some(id) => start = Start::Kept(id),
                None => fail("--kept needs an id"),
            },
            // Debug builds only: run editor steps at start (for checks).
            Some("--demo") if cfg!(debug_assertions) => {
                demo = args.next().and_then(|a| a.into_string().ok())
            }
            Some(s) if s.starts_with("--") => fail(&format!("unknown option {s}")),
            _ => start = Start::File(PathBuf::from(arg)),
        }
    }
    if let Err(e) = run(start, demo) {
        eprintln!("safyre-image: {e:#}");
        std::process::exit(1);
    }
}

/// `1200x800` → (1200, 800), within the largest picture allowed.
fn parse_size(s: &str) -> Option<(u32, u32)> {
    let (w, h) = s.split_once(['x', 'X'])?;
    let (w, h) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    (w > 0 && h > 0 && safyre_image::io::load::fits(w, h)).then_some((w, h))
}

fn fail(why: &str) -> ! {
    eprintln!("safyre-image: {why}\n{USAGE}");
    std::process::exit(2);
}

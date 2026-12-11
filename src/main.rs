//! `safyre-image [FILE]`: open Safyre Image, with FILE if given.
//! `--new` starts a new picture, `--paste` one from the clipboard,
//! `--kept ID` a kept picture (used when opening another picture in its
//! own drop).

use std::path::PathBuf;

use safyre_image::app::{Start, run};

const USAGE: &str = "usage: safyre-image [FILE | --new | --paste | --kept ID]";

fn main() {
    let mut start = Start::Nothing;
    let mut demo = None;
    let mut args = std::env::args_os().skip(1);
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
            Some("--new") => start = Start::New,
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

fn fail(why: &str) -> ! {
    eprintln!("safyre-image: {why}\n{USAGE}");
    std::process::exit(2);
}

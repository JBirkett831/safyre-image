//! `safyre-image [FILE]`: open Safyre Image, with FILE if given.

use std::path::PathBuf;

const USAGE: &str = "usage: safyre-image [FILE]";

fn main() {
    let mut start = None;
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return;
            }
            Some("--version") => {
                println!("safyre-image {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            Some(s) if s.starts_with("--") => {
                eprintln!("safyre-image: unknown option {s}\n{USAGE}");
                std::process::exit(2);
            }
            _ => start = Some(PathBuf::from(arg)),
        }
    }
    if let Err(e) = safyre_image::app::run(start) {
        eprintln!("safyre-image: {e:#}");
        std::process::exit(1);
    }
}

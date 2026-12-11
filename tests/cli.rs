use std::process::Command;

#[test]
fn main_version() {
    let out = Command::new(env!("CARGO_BIN_EXE_safyre-image"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "safyre-image 0.1.0"
    );
}

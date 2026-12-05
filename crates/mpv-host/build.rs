//! Tells the linker where to find libmpv.
//!
//! libmpv2-sys links `-lmpv` but doesn't add a search path. On macOS, mpv
//! usually comes from Homebrew, whose prefix differs between Apple silicon
//! (/opt/homebrew) and Intel (/usr/local). `MPV_LIB_DIR` overrides both.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=MPV_LIB_DIR");

    if let Ok(dir) = std::env::var("MPV_LIB_DIR") {
        println!("cargo:rustc-link-search=native={dir}");
        return;
    }

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let from_brew = Command::new("brew")
            .args(["--prefix", "mpv"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()).join("lib"));
        let candidates = from_brew
            .into_iter()
            .chain(["/opt/homebrew/lib", "/usr/local/lib"].map(PathBuf::from));
        for dir in candidates {
            if dir.join("libmpv.dylib").exists() {
                println!("cargo:rustc-link-search=native={}", dir.display());
                return;
            }
        }
        println!("cargo:warning=libmpv not found. Run `brew install mpv` or set MPV_LIB_DIR.");
    }
}

//! Tells the linker where to find libmpv.
//!
//! libmpv2-sys links `-lmpv` but doesn't add a search path. On macOS, mpv
//! comes from Homebrew on Apple silicon (/opt/homebrew) and from MacPorts
//! on Intel (/opt/local), since Homebrew no longer builds Intel packages.
//! An older Intel Homebrew install (/usr/local) also works. `MPV_LIB_DIR`
//! overrides all of these.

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
            .chain(["/opt/homebrew/lib", "/opt/local/lib", "/usr/local/lib"].map(PathBuf::from));
        for dir in candidates {
            if dir.join("libmpv.dylib").exists() || dir.join("libmpv.2.dylib").exists() {
                println!("cargo:rustc-link-search=native={}", dir.display());
                return;
            }
        }
        println!(
            "cargo:warning=libmpv not found. Run ./scripts/setup-macos.sh, or set MPV_LIB_DIR to the folder with libmpv.dylib."
        );
    }
}

use std::path::{Path, PathBuf};

/// Files from `scripts/fetch-conpty.ps1` that must sit next to the executable.
const CONPTY_FILES: [&str; 2] = ["conpty.dll", "OpenConsole.exe"];

fn main() {
    copy_conpty();
    tauri_build::build()
}

/// Copy Microsoft's ConPTY next to the built binary so portable-pty loads it
/// instead of the slower copy built into Windows. Missing files are not an
/// error: the app still works with the inbox ConPTY.
fn copy_conpty() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let vendor = manifest.join("../../vendor/conpty");
    // Watching the directory re-runs this script when files are added or
    // removed, without re-running on every build while it is missing.
    println!("cargo:rerun-if-changed={}", vendor.display());
    let Some(profile_dir) = profile_dir() else {
        println!("cargo:warning=could not locate the target directory; ConPTY not copied");
        return;
    };
    if !CONPTY_FILES.iter().all(|f| vendor.join(f).is_file()) {
        // Remove stale copies so the build really uses the inbox ConPTY.
        for f in CONPTY_FILES {
            let _ = std::fs::remove_file(profile_dir.join(f));
        }
        println!(
            "cargo:warning=vendor/conpty missing; using the slower inbox ConPTY. Run scripts/fetch-conpty.ps1"
        );
        return;
    }
    for f in CONPTY_FILES {
        if let Err(e) = std::fs::copy(vendor.join(f), profile_dir.join(f)) {
            // Usually a running Terminl holding the file open. The pair may
            // now be mismatched: close the app and rebuild.
            println!("cargo:warning=failed to copy {f} ({e}); close Terminl and rebuild");
        }
    }
}

/// target/<profile> from OUT_DIR = target/<profile>/build/<pkg>-<hash>/out.
fn profile_dir() -> Option<PathBuf> {
    let out = PathBuf::from(std::env::var("OUT_DIR").ok()?);
    out.ancestors().nth(3).map(Path::to_path_buf)
}

//! Embed the application icon and Windows version resource in `G920Studio.exe`.
//!
//! The icon source is `assets/app-icon.svg`; `tools/make_icon.py` renders it to
//! `assets/app.ico`.  `llvm-rc` ships with the LLVM toolchain this project
//! already requires (`clang-cl`, `llvm-lib`), so no extra build dependency is
//! needed.  The CLI (`xstctl`) is left as a plain console executable.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn find_rc() -> Option<PathBuf> {
    if let Ok(explicit) = env::var("LLVM_RC") {
        let path = PathBuf::from(explicit);
        if path.exists() {
            return Some(path);
        }
    }
    if let Ok(paths) = env::var("PATH") {
        for dir in env::split_paths(&paths) {
            for name in ["llvm-rc.exe", "rc.exe"] {
                let candidate = dir.join(name);
                if candidate.exists() {
                    return Some(candidate);
                }
            }
        }
    }
    for candidate in [
        r"C:\Program Files\LLVM\bin\llvm-rc.exe",
        r"C:\Program Files (x86)\LLVM\bin\llvm-rc.exe",
    ] {
        let path = PathBuf::from(candidate);
        if path.exists() {
            return Some(path);
        }
    }
    None
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let icon = manifest_dir.join("assets").join("app.ico");
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/app-icon.svg");
    println!("cargo:rerun-if-changed=build.rs");

    if !icon.exists() {
        panic!(
            "missing {} — run `python tools/make_icon.py` first (needs Edge/Chrome + Pillow)",
            icon.display()
        );
    }

    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let mut parts = version.split('.').map(|p| p.parse::<u16>().unwrap_or(0));
    let (maj, min, pat) = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    let icon_rc = icon.to_string_lossy().replace('\\', "/");
    let rc = format!(
        "\
1 ICON \"{icon_rc}\"
1 VERSIONINFO
FILEVERSION {maj},{min},{pat},0
PRODUCTVERSION {maj},{min},{pat},0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
  BLOCK \"StringFileInfo\"
  BEGIN
    BLOCK \"040904B0\"
    BEGIN
      VALUE \"CompanyName\", \"XINSHUNTIAN\\0\"
      VALUE \"FileDescription\", \"G920 Studio\\0\"
      VALUE \"FileVersion\", \"{version}\\0\"
      VALUE \"InternalName\", \"G920Studio\\0\"
      VALUE \"LegalCopyright\", \"MIT License\\0\"
      VALUE \"OriginalFilename\", \"G920Studio.exe\\0\"
      VALUE \"ProductName\", \"G920 Studio\\0\"
      VALUE \"ProductVersion\", \"{version}\\0\"
    END
  END
  BLOCK \"VarFileInfo\"
  BEGIN
    VALUE \"Translation\", 0x409, 1200
  END
END
"
    );
    let rc_path = out_dir.join("g920-app.rc");
    let res_path = out_dir.join("g920-app.res");
    fs::write(&rc_path, rc).expect("write generated rc");

    let rc_tool = find_rc().unwrap_or_else(|| {
        panic!(
            "no llvm-rc.exe / rc.exe found; install LLVM (already required for clang-cl/llvm-lib) \
             or set LLVM_RC to its path"
        )
    });
    let status = Command::new(&rc_tool)
        .current_dir(&manifest_dir)
        // Cargo's build-script environment can have a TMP/TEMP that is not
        // writable by llvm-rc; keep its scratch files inside OUT_DIR.
        .env("TMP", &out_dir)
        .env("TEMP", &out_dir)
        .arg("/FO")
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .unwrap_or_else(|e| panic!("failed to run {}: {e}", rc_tool.display()));
    if !status.success() {
        panic!("{} failed with {status}", rc_tool.display());
    }
    // Only the GUI binary gets the icon/version resource.
    println!(
        "cargo:rustc-link-arg-bin=g920-studio={}",
        res_path.display()
    );
}

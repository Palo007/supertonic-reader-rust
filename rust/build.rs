//! Puts the icon and the version into the program, for the Explorer and the shortcuts.
//! windres comes with the GNU tools. Without it the program works, only its icon is plain.
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../window/icon.ico");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let (rc, obj) = (out.join("app.rc"), out.join("app.o"));
    let v = env::var("CARGO_PKG_VERSION").unwrap();
    let icon = fs::canonicalize("../window/icon.ico").unwrap().display().to_string().replace(r"\\?\", "").replace('\\', "/");
    let text = format!("1 ICON \"{icon}\"\n1 VERSIONINFO\nFILEVERSION {n},0\nPRODUCTVERSION {n},0\nBEGIN\nBLOCK \"StringFileInfo\"\nBEGIN\nBLOCK \"040904B0\"\nBEGIN\nVALUE \"FileDescription\", \"Supertonic\"\nVALUE \"ProductName\", \"Supertonic\"\nVALUE \"FileVersion\", \"{v}\"\nVALUE \"ProductVersion\", \"{v}\"\nEND\nEND\nBLOCK \"VarFileInfo\"\nBEGIN\nVALUE \"Translation\", 0x409, 1200\nEND\nEND\n", n = v.replace('.', ","));
    fs::write(&rc, text).unwrap();
    match Command::new("windres").arg(&rc).args(["-O", "coff", "-o"]).arg(&obj).status() {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", obj.display()),
        r => println!("cargo:warning=no icon in the program, windres: {r:?}"),
    }
}

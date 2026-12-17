use std::{env, path::PathBuf, process::Command};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for (source, name, size) in [
        ("assets/menubar.png", "menubar.png", "36"),
        ("assets/icon.png", "header.png", "96"),
        ("assets/icon.png", "dock.png", "256"),
    ] {
        println!("cargo:rerun-if-changed={source}");
        let status = Command::new("sips")
            .args(["-Z", size, source, "--out"])
            .arg(out.join(name))
            .status()
            .expect("could not run sips");
        assert!(status.success(), "could not resize {source}");
    }
}

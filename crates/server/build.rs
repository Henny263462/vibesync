use std::path::{Path, PathBuf};
use std::process::Command;

fn files(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).expect("the web folder is there").flatten() {
        let path = entry.path();
        if path.is_dir() { files(&path, out) } else { out.push(path) }
    }
}

fn keys(out: &Path, root: &Path) -> PathBuf {
    let target = out.join("wasm");
    let mut cargo = Command::new(std::env::var("CARGO").expect("cargo sets this"));
    cargo.args(["build", "--release", "--locked", "-p", "vibesync-web", "--target", "wasm32-unknown-unknown", "--target-dir"]).arg(&target);
    cargo.current_dir(root).env_remove("CARGO_ENCODED_RUSTFLAGS").env_remove("RUSTFLAGS");
    cargo.env("CARGO_ENCODED_RUSTFLAGS", "--cfg\u{1f}getrandom_backend=\"custom\"");
    assert!(cargo.status().expect("cargo runs").success(), "the keys for the web page were not built");
    target.join("wasm32-unknown-unknown/release/vibesync_web.wasm")
}

fn tag(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf2_9ce4_8422_2325, |sum, byte| (sum ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3))
}

fn main() {
    let home = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets this"));
    let (root, web) = (home.join("../.."), home.join("web"));
    for part in ["web", "../web/src", "../web/Cargo.toml", "../keys/src", "../talk/src"] {
        println!("cargo::rerun-if-changed={}", home.join(part).display());
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets this"));
    let mut all = Vec::new();
    files(&web, &mut all);
    all.sort();
    let mut list: Vec<(String, PathBuf)> =
        all.into_iter().map(|path| (path.strip_prefix(&web).expect("inside").to_string_lossy().replace('\\', "/"), path)).collect();
    list.push(("keys.wasm".into(), keys(&out, &root)));
    let line = |(name, path): &(String, PathBuf)| {
        let data = std::fs::read(path).expect("readable");
        format!("({name:?}, include_bytes!({:?}), {:?}),\n", path.to_string_lossy(), format!("\"{:x}\"", tag(&data)))
    };
    let lines: String = list.iter().map(line).collect();
    std::fs::write(out.join("files.rs"), format!("static FILES: &[(&str, &[u8], &str)] = &[\n{lines}];\n")).expect("writable");
}

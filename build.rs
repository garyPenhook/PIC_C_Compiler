//! Embeds `devices/<part>.toml` in the compiler, so an installed `cpic` needs no files beside it.

use std::fmt::Write as _;
use std::path::Path;

fn main() {
    let root = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let dir = format!("{root}/devices");
    println!("cargo:rerun-if-changed=devices");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("the devices folder")
        .map(|e| e.expect("a devices entry").file_name().into_string().expect("a UTF-8 file name"))
        .filter(|n| n.ends_with(".toml") && !n.ends_with(".expect.toml"))
        .collect();
    names.sort();
    let mut out = String::from("pub const DEVICES: &[(&str, &str)] = &[\n");
    for n in &names {
        println!("cargo:rerun-if-changed=devices/{n}");
        let part = n.trim_end_matches(".toml");
        writeln!(out, "    ({part:?}, include_str!({:?})),", format!("{dir}/{n}")).unwrap();
    }
    out.push_str("];\n");
    let dest = Path::new(&std::env::var("OUT_DIR").unwrap()).join("devices.rs");
    std::fs::write(dest, out).unwrap();
}

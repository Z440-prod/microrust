use std::{env, fs, path::PathBuf};

fn main() {
    let board = match (
        cfg!(feature = "pico"),
        cfg!(feature = "pico2"),
        cfg!(feature = "pico2w"),
    ) {
        (true, false, false) => "pico",
        (false, true, false) | (false, false, true) => "pico2",
        _ => panic!("select exactly one board: pico, pico2 or pico2w"),
    };
    let target = if board == "pico" {
        "thumbv6m-none-eabi"
    } else {
        "thumbv8m.main-none-eabihf"
    };
    assert_eq!(
        env::var("TARGET").unwrap(),
        target,
        "wrong Rust target for this board"
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::copy(format!("{board}.x"), out.join("memory.x")).unwrap();
    println!("cargo:rerun-if-changed={board}.x");
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rustc-link-arg-bins=--nmagic");
    println!("cargo:rustc-link-arg-bins=-Tlink.x");
    if board == "pico" {
        println!("cargo:rustc-link-arg-bins=-Tlink-rp.x");
    }
}

use std::{env, process::Command};
fn main() {
    let asset = "../../packaging/starflux.svg";
    println!("cargo:rerun-if-changed={asset}");
    let output = Command::new("rsvg-convert")
        .args(["-w", "32", asset])
        .output()
        .expect("rsvg-convert (librsvg)");
    assert!(output.status.success());
    std::fs::write(
        std::path::Path::new(&env::var_os("OUT_DIR").unwrap()).join("logo.png"),
        output.stdout,
    )
    .unwrap();
}

//! Иконка ipscan.exe: та же, что у окна (crates/app/assets), через windres из MinGW.
//! Другая программа — в `WINDRES`. В сборках не для Windows ничего не делает.

const ASSETS: &str = "../app/assets";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ASSETS}/app.rc");
    println!("cargo:rerun-if-changed={ASSETS}/icon.ico");
    println!("cargo:rerun-if-env-changed=WINDRES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out =
        std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("app-icon.o");
    let windres = std::env::var("WINDRES").unwrap_or_else(|_| "x86_64-w64-mingw32-windres".into());
    let ok = std::process::Command::new(&windres)
        .args(["-I", ASSETS, "-i"])
        .arg(format!("{ASSETS}/app.rc"))
        .args(["-O", "coff", "-o"])
        .arg(&out)
        .status()
        .is_ok_and(|s| s.success());
    assert!(
        ok,
        "не собралась иконка exe: нужен {windres} (пакет mingw-w64)"
    );
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

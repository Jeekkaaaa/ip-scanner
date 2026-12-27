fn main() {
    // Переводы — без контекста компонента: одна строка переводится одинаково везде.
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations("lang")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    println!("cargo:rerun-if-changed=lang");
    slint_build::compile_with_config("ui/app-window.slint", config).expect("ошибка в .slint");
    windows_icon();
}

/// Иконка exe (Проводник, панель задач): assets/app.rc через windres из MinGW — сборка
/// для Windows идёт с Linux на x86_64-pc-windows-gnu. Другая программа — в `WINDRES`.
fn windows_icon() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-env-changed=WINDRES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out =
        std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("app-icon.o");
    let windres = std::env::var("WINDRES").unwrap_or_else(|_| "x86_64-w64-mingw32-windres".into());
    let ok = std::process::Command::new(&windres)
        .args(["-i", "assets/app.rc", "-O", "coff", "-o"])
        .arg(&out)
        .status()
        .is_ok_and(|s| s.success());
    assert!(
        ok,
        "не собралась иконка exe: нужен {windres} (пакет mingw-w64)"
    );
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

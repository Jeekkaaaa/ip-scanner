// В релизе на Windows — без консольного окна.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! Обзор сети: устройства вокруг компьютера, производители, порты и карта.

mod controller;
mod demo;
mod i18n;
mod map_export;
mod map_layout;
mod map_view;
mod rows;
mod secrets;
mod settings;
mod side;
mod state;
#[cfg(windows)]
mod win_drag;
#[cfg(windows)]
mod win_open;
mod window_place;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .thread_name("scan")
        .build()
        .expect("не удалось запустить рантайм tokio");

    pick_renderer()?;
    let ui = AppWindow::new()?;
    let _ctl = controller::install(&ui, rt.handle().clone(), demo::from_args());
    window_place::restore(&ui);
    let result = ui.run();
    window_place::flush();
    rt.shutdown_background();
    result
}

/// Программный рендерер по умолчанию. FemtoVG (OpenGL) на части видеокарт
/// Windows путал символы в кэше («Ligh:» вместо «Light») и рисовал окна со
/// скруглённой обрезкой белыми; программный выглядит одинаково везде, а для
/// таблиц и карты его хватает. `SLINT_BACKEND=winit-femtovg` вернёт OpenGL.
fn pick_renderer() -> Result<(), slint::PlatformError> {
    if std::env::var_os("SLINT_BACKEND").is_some() {
        return Ok(());
    }
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .select()
}

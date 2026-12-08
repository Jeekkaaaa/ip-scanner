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

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .thread_name("scan")
        .build()
        .expect("не удалось запустить рантайм tokio");

    let ui = AppWindow::new()?;
    let _ctl = controller::install(&ui, rt.handle().clone(), demo::from_args());
    let result = ui.run();
    rt.shutdown_background();
    result
}

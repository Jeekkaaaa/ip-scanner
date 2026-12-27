//! Обновления окна: при запуске — не чаще раза в сутки, если не выключено в
//! настройках; по кнопке «Проверить сейчас» — всегда. Новая версия ставится
//! только по кнопке: скачать, сверить с подписью, заменить exe, перезапустить.
//! Сеть при этом не сканируется — это один запрос к GitHub.

use super::*;
use crate::Upd;
use scanner_core::update::{self as up, Program, Release};
use scanner_probes::update as net;
use std::path::PathBuf;
use tokio::sync::oneshot;

type CheckResult = Result<Option<Release>, String>;
pub(super) type CheckRx = oneshot::Receiver<CheckResult>;
pub(super) type InstallRx = oneshot::Receiver<Result<Option<Vec<u8>>, String>>;

pub(super) fn wire(ui: &AppWindow, ctl: &Rc<Ctl>) {
    let u = ui.global::<Upd>();
    macro_rules! on {
        ($setter:ident, |$c:ident $(, $arg:ident)*| $body:expr) => {{
            let w = Rc::downgrade(ctl);
            u.$setter(move |$($arg),*| {
                if let Some($c) = w.upgrade() {
                    $body
                }
            });
        }};
    }
    on!(on_check, |c| c.check_update(true));
    on!(on_install, |c| c.install_update());
    on!(on_install_file, |c| c.install_from_file());
    on!(on_open_page, |c| c.open_release_page());
    on!(on_open_support, |c| c.open_support_page());
    on!(on_set_auto, |c, on| c.set_update_auto(on));
}

/// Забрать готовый ответ из канала, не дожидаясь.
fn ready<T>(slot: &RefCell<Option<oneshot::Receiver<T>>>) -> Option<T> {
    let mut slot = slot.borrow_mut();
    match slot.as_mut()?.try_recv() {
        Ok(v) => {
            *slot = None;
            Some(v)
        }
        Err(oneshot::error::TryRecvError::Empty) => None,
        Err(_) => {
            *slot = None;
            None
        }
    }
}

impl Ctl {
    pub(super) fn init_updates(&self) {
        net::remove_leftovers();
        let (off, at) = {
            let s = self.settings.borrow();
            (s.updates_off, s.update_checked_at)
        };
        if let Some(ui) = self.ui() {
            let u = ui.global::<Upd>();
            u.set_current(env!("CARGO_PKG_VERSION").into());
            u.set_auto(!off);
            u.set_can_file(net::asset_for(Program::Window).is_some());
            if at > 0 {
                let hours = ((unix_now() - at) / 3600).max(0);
                u.set_status_key("ago".into());
                u.set_status_arg(hours.to_string().into());
            }
        }
        if !off && !self.is_demo() && unix_now() - at >= up::CHECK_EVERY_SECS {
            self.check_update(false);
        }
    }

    pub(super) fn check_update(&self, by_hand: bool) {
        if self.upd_rx.borrow().is_some() {
            return;
        }
        let (tx, rx) = oneshot::channel();
        self.rt.spawn(async move {
            let _ = tx.send(net::latest().await);
        });
        *self.upd_rx.borrow_mut() = Some(rx);
        self.upd_by_hand.set(by_hand);
        if let Some(ui) = self.ui() {
            ui.global::<Upd>().set_checking(true);
        }
    }

    fn set_status(&self, key: &str, arg: &str, failed: bool) {
        if let Some(ui) = self.ui() {
            let u = ui.global::<Upd>();
            u.set_status_key(key.into());
            u.set_status_arg(arg.into());
            u.set_failed(failed);
        }
    }

    pub(super) fn take_update(&self) {
        if let Some(r) = ready(&self.upd_rx) {
            self.got_release(r);
        }
        if let Some(r) = ready(&self.upd_install_rx) {
            self.got_file(r);
        }
    }

    fn got_release(&self, r: CheckResult) {
        let Some(ui) = self.ui() else { return };
        let u = ui.global::<Upd>();
        u.set_checking(false);
        let by_hand = self.upd_by_hand.get();
        match r {
            Ok(release) => {
                {
                    let mut s = self.settings.borrow_mut();
                    s.update_checked_at = unix_now();
                    s.save();
                }
                let newer = release.filter(|r| up::is_newer(&r.version, env!("CARGO_PKG_VERSION")));
                match &newer {
                    Some(r) => {
                        u.set_latest(r.version.clone().into());
                        u.set_notes(notes_text(&r.notes).into());
                        let can = net::asset_for(Program::Window)
                            .is_some_and(|name| r.asset(name).is_some());
                        u.set_can_install(can);
                        self.set_status("", "", false);
                    }
                    None => {
                        u.set_latest("".into());
                        self.set_status("fresh", "", false);
                    }
                }
                *self.upd_release.borrow_mut() = newer;
            }
            Err(e) => {
                // Сама по себе (при запуске) проверка молчит: нет сети — не повод для тоста.
                self.set_status("error", &crate::i18n::error(&e), true);
                if by_hand {
                    self.toast("error", &e, true);
                }
            }
        }
    }

    fn install_update(&self) {
        let release = self.upd_release.borrow().clone();
        let (Some(release), Some(name)) = (release, net::asset_for(Program::Window)) else {
            return;
        };
        if self.upd_install_rx.borrow().is_some() {
            return;
        }
        let (tx, rx) = oneshot::channel();
        self.rt.spawn(async move {
            let _ = tx.send(net::fetch_verified(&release, name).await.map(Some));
        });
        *self.upd_install_rx.borrow_mut() = Some(rx);
        if let Some(ui) = self.ui() {
            ui.global::<Upd>().set_installing(true);
        }
        self.set_status("", "", false);
    }

    /// Новая версия из скачанного файла, без интернета. Окно «Открыть» и чтение файла —
    /// в своём потоке, чтобы это окно не замирало.
    fn install_from_file(&self) {
        let Some(name) = net::asset_for(Program::Window) else {
            return;
        };
        if self.upd_install_rx.borrow().is_some() {
            return;
        }
        let title = crate::i18n::t("Файл программы новой версии");
        let (tx, rx) = oneshot::channel();
        std::thread::spawn(move || {
            let read = |p: PathBuf| net::from_file(&p, name, env!("CARGO_PKG_VERSION"));
            let _ = tx.send(pick_exe(title).map(read).transpose());
        });
        *self.upd_install_rx.borrow_mut() = Some(rx);
        if let Some(ui) = self.ui() {
            ui.global::<Upd>().set_installing(true);
        }
        self.set_status("", "", false);
    }

    fn got_file(&self, r: Result<Option<Vec<u8>>, String>) {
        if let Some(ui) = self.ui() {
            ui.global::<Upd>().set_installing(false);
        }
        // Файл не выбрали — всё остаётся как было.
        let Some(r) = r.transpose() else { return };
        let started = r
            .and_then(|bytes| net::replace_self(&bytes))
            .and_then(|exe| {
                std::process::Command::new(&exe)
                    .spawn()
                    .map_err(|e| format!("новая версия на месте, но не запустилась: {e}"))
            });
        match started {
            // Новая копия уже открывается — эта закрывается.
            Ok(_) => {
                let _ = slint::quit_event_loop();
            }
            Err(e) => {
                self.set_status("install", &crate::i18n::error(&e), true);
                self.toast("error", &e, true);
            }
        }
    }

    fn open_release_page(&self) {
        let page = self
            .upd_release
            .borrow()
            .as_ref()
            .map(|r| r.page.clone())
            .unwrap_or_else(|| up::RELEASES_PAGE.to_string());
        if let Err(e) = scanner_actions::web(&page) {
            self.toast("error", &e.to_string(), true);
        }
    }

    fn open_support_page(&self) {
        if let Err(e) = scanner_actions::web(up::SUPPORT_PAGE) {
            self.toast("error", &e.to_string(), true);
        }
    }

    fn set_update_auto(&self, on: bool) {
        if let Some(ui) = self.ui() {
            ui.global::<Upd>().set_auto(on);
        }
        let mut s = self.settings.borrow_mut();
        s.updates_off = !on;
        s.save();
    }
}

#[cfg(windows)]
fn pick_exe(title: &str) -> Option<PathBuf> {
    crate::win_open::pick(title, "*.exe")
}

/// Готовое окно выпускается только для Windows: в других системах кнопки нет.
#[cfg(not(windows))]
fn pick_exe(_title: &str) -> Option<PathBuf> {
    None
}

/// Заметки выпуска без заголовка `## v…` и без разметки списков: в окне это
/// простой текст.
fn notes_text(md: &str) -> String {
    md.lines()
        .filter(|l| !l.starts_with("## "))
        .map(|l| match l.strip_prefix("### ") {
            Some(h) => h.to_string(),
            None => match l.strip_prefix("- ") {
                Some(item) => format!("· {item}"),
                None => l.to_string(),
            },
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn notes_plain() {
        let md = "## v0.2.0 — 05.12.2026\n\n### Добавлено\n\n- Обновления по кнопке.\n";
        assert_eq!(
            super::notes_text(md),
            "Добавлено\n\n· Обновления по кнопке."
        );
    }
}

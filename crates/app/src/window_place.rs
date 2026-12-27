//! Место окна на экране: где стояло и какого размера было — там и откроется в следующий
//! раз, в том числе после обновления. Хранится в `ip-scanner-window.json` рядом с настройками.

use std::cell::RefCell;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use slint::ComponentHandle;
use slint::winit_030::winit;

use crate::AppWindow;

/// Меньше окно не запоминаем: такого размера у него не бывает, значит запись испорчена.
const MIN: u32 = 300;
/// Сколько окна должно остаться на экране, чтобы его можно было ухватить.
const GRIP: i32 = 120;

/// Обычное (не развёрнутое) место окна в точках экрана и «развёрнуто ли».
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
struct Place {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    max: bool,
}

thread_local! {
    static LAST: RefCell<Option<Place>> = const { RefCell::new(None) };
    static SAVED: RefCell<Option<Place>> = const { RefCell::new(None) };
    static TIMER: slint::Timer = slint::Timer::default();
}

fn load() -> Option<Place> {
    let p: Place = crate::settings::load_window()?;
    (p.w >= MIN && p.h >= MIN).then_some(p)
}

/// Поставить окно на прежнее место — до показа, чтобы оно не прыгало.
pub fn restore(ui: &AppWindow) {
    let Some(p) = load() else { return };
    let w = ui.window();
    w.set_size(slint::PhysicalSize::new(p.w, p.h));
    w.set_position(slint::PhysicalPosition::new(p.x, p.y));
    if p.max {
        w.set_maximized(true);
    }
    LAST.with(|l| *l.borrow_mut() = Some(p));
    SAVED.with(|l| *l.borrow_mut() = Some(p));
}

/// Новое место после переноса или растягивания. Развёрнутое окно помнит обычное место;
/// у свёрнутого места нет.
fn moved(
    old: Option<Place>,
    pos: (i32, i32),
    size: (u32, u32),
    max: bool,
    min: bool,
) -> Option<Place> {
    if min || size.0 < MIN || size.1 < MIN {
        return old;
    }
    if max {
        return Some(Place {
            max: true,
            ..old.unwrap_or(Place {
                x: pos.0,
                y: pos.1,
                w: size.0,
                h: size.1,
                max,
            })
        });
    }
    Some(Place {
        x: pos.0,
        y: pos.1,
        w: size.0,
        h: size.1,
        max: false,
    })
}

fn sample(ui: &AppWindow) {
    let w = ui.window();
    let (pos, size) = (w.position(), w.size());
    LAST.with(|l| {
        let mut l = l.borrow_mut();
        *l = moved(
            *l,
            (pos.x, pos.y),
            (size.width, size.height),
            w.is_maximized(),
            w.is_minimized(),
        );
    });
}

/// Окно двигают или растягивают: место читаем чуть позже, когда оно устоится (в момент
/// разворачивания Windows сообщает о переносе раньше, чем окно считается развёрнутым).
pub fn changed(ui: &AppWindow) {
    let weak = ui.as_weak();
    TIMER.with(|t| {
        t.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(400),
            move || {
                if let Some(ui) = weak.upgrade() {
                    sample(&ui);
                    flush();
                }
            },
        );
    });
}

/// Записать место, если оно изменилось. Зовётся и при выходе из программы.
pub fn flush() {
    let Some(p) = LAST.with(|l| *l.borrow()) else {
        return;
    };
    if SAVED.with(|s| *s.borrow()) == Some(p) {
        return;
    }
    if crate::settings::save_window(&p) {
        SAVED.with(|s| *s.borrow_mut() = Some(p));
    }
}

/// Виден ли прямоугольник окна хоть на одном экране настолько, чтобы его ухватить.
fn reachable(win: (i32, i32, u32, u32), screens: &[(i32, i32, u32, u32)]) -> bool {
    let (x, y, w, _) = win;
    screens.iter().any(|&(sx, sy, sw, sh)| {
        let across = (x + w as i32).min(sx + sw as i32) - x.max(sx);
        // Полоса заголовка — верх окна: она и должна быть на экране.
        across >= GRIP && y >= sy - 8 && y <= sy + sh as i32 - 40
    })
}

/// Экран, где стояло окно, отключили или переставили — вернуть окно на основной.
pub fn keep_on_screen(w: &winit::window::Window) {
    if w.is_maximized() {
        return;
    }
    let Ok(pos) = w.outer_position() else { return };
    let size = w.outer_size();
    let screens: Vec<_> = w
        .available_monitors()
        .map(|m| {
            (
                m.position().x,
                m.position().y,
                m.size().width,
                m.size().height,
            )
        })
        .collect();
    if screens.is_empty() || reachable((pos.x, pos.y, size.width, size.height), &screens) {
        return;
    }
    let Some(m) = w
        .primary_monitor()
        .or_else(|| w.available_monitors().next())
    else {
        return;
    };
    let (mp, ms) = (m.position(), m.size());
    let (width, height) = (size.width.min(ms.width), size.height.min(ms.height));
    if (width, height) != (size.width, size.height) {
        let _ = w.request_inner_size(winit::dpi::PhysicalSize::new(width, height));
    }
    w.set_outer_position(winit::dpi::PhysicalPosition::new(
        mp.x + (ms.width - width) as i32 / 2,
        mp.y + (ms.height - height) as i32 / 2,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximized_keeps_normal_place() {
        let normal = moved(None, (100, 80), (1360, 880), false, false);
        assert_eq!(
            normal,
            Some(Place {
                x: 100,
                y: 80,
                w: 1360,
                h: 880,
                max: false
            })
        );
        let max = moved(normal, (-8, -8), (1936, 1056), true, false);
        assert_eq!(
            max,
            Some(Place {
                x: 100,
                y: 80,
                w: 1360,
                h: 880,
                max: true
            })
        );
        // Свёрнутое окно Windows «уносит» в -32000: место не меняется.
        assert_eq!(moved(max, (-32000, -32000), (160, 28), false, true), max);
        assert_eq!(
            moved(max, (40, 40), (1200, 700), false, false),
            Some(Place {
                x: 40,
                y: 40,
                w: 1200,
                h: 700,
                max: false
            })
        );
    }

    #[test]
    fn window_off_screen_is_not_reachable() {
        let one = [(0, 0, 1920, 1080)];
        assert!(reachable((100, 80, 1360, 880), &one));
        assert!(reachable((-600, 20, 1360, 880), &one));
        // Стояло на втором экране справа, а его отключили.
        assert!(!reachable((2100, 80, 1360, 880), &one));
        assert!(reachable(
            (2100, 80, 1360, 880),
            &[(0, 0, 1920, 1080), (1920, 0, 1920, 1080)]
        ));
        // Заголовок ниже экрана — не ухватить.
        assert!(!reachable((100, 1070, 1360, 880), &one));
    }
}

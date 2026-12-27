//! Перенос и растягивание окна без рамки в Windows — напрямую, мимо winit.
//!
//! `drag_window` в winit 0.30 ставит флажок «окно тянут» и снимает его только по
//! WM_EXITSIZEMOVE. Если Windows перенос не начала — кнопку уже отпустили или окно
//! развёрнуто, — флажок остаётся, и до перезапуска окно не тянется ни за полосу, ни за края.

use slint::winit_030::winit;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, VK_LBUTTON, VK_RBUTTON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, GetWindowPlacement, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT,
    HTCAPTION, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, PostMessageW, SM_SWAPBUTTON,
    SW_SHOWNORMAL, SetWindowPlacement, WINDOWPLACEMENT, WM_NCLBUTTONDOWN,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{ResizeDirection, Window};

/// Начать перенос (`edge` = None) или растягивание за край. Развёрнутое окно сначала
/// возвращается к обычному размеру и встаёт под курсор, как у окон с рамкой Windows.
pub fn start(w: &Window, edge: Option<ResizeDirection>) {
    let Ok(handle) = w.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(h) = handle.as_raw() else {
        return;
    };
    let hit = match edge {
        None => HTCAPTION,
        Some(ResizeDirection::East) => HTRIGHT,
        Some(ResizeDirection::North) => HTTOP,
        Some(ResizeDirection::NorthEast) => HTTOPRIGHT,
        Some(ResizeDirection::NorthWest) => HTTOPLEFT,
        Some(ResizeDirection::South) => HTBOTTOM,
        Some(ResizeDirection::SouthEast) => HTBOTTOMRIGHT,
        Some(ResizeDirection::SouthWest) => HTBOTTOMLEFT,
        Some(ResizeDirection::West) => HTLEFT,
    };
    let hwnd = h.hwnd.get() as HWND;
    // SAFETY: вызовы Win32 без указателей, кроме своей POINT; окно живо, пока жив `w`.
    unsafe {
        // Кнопку уже отпустили — Windows перенос не начнёт, сообщение слать незачем.
        let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        if GetAsyncKeyState(button as i32) >= 0 {
            return;
        }
        let mut p = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut p) == 0 {
            return;
        }
        if edge.is_none() && w.is_maximized() {
            restore_under_cursor(w, hwnd, p);
        }
        ReleaseCapture();
        let lparam = (((p.y as u16 as u32) << 16) | (p.x as u16 as u32)) as isize;
        PostMessageW(hwnd, WM_NCLBUTTONDOWN, hit as usize, lparam);
    }
}

/// Развёрнутое окно — к обычному размеру сразу под курсор, одним шагом и без системной
/// анимации: иначе окно сначала «съезжало» на старое место, а потом прыгало к курсору.
///
/// # Safety
/// `hwnd` — живое окно этого потока.
unsafe fn restore_under_cursor(w: &Window, hwnd: HWND, p: POINT) {
    let (old, at) = (w.outer_size(), w.outer_position().unwrap_or_default());
    // Курсор остаётся на той же доле ширины полосы заголовка.
    let part = f64::from(p.x - at.x) / f64::from(old.width.max(1));
    let mut wp: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
    wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
    if unsafe { GetWindowPlacement(hwnd, &mut wp) } == 0 {
        w.set_maximized(false);
        return;
    }
    let r = wp.rcNormalPosition;
    let (width, height) = (r.right - r.left, r.bottom - r.top);
    let (left, top) = (p.x - (f64::from(width) * part) as i32, at.y.max(0));
    wp.rcNormalPosition = RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    };
    wp.showCmd = SW_SHOWNORMAL as u32;
    let set_transitions_off = |off: i32| unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED as u32,
            (&raw const off).cast(),
            std::mem::size_of::<i32>() as u32,
        );
    };
    set_transitions_off(1);
    unsafe { SetWindowPlacement(hwnd, &wp) };
    set_transitions_off(0);
}

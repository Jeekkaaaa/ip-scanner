//! Окно Windows «Открыть»: выбрать один файл.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
    OPENFILENAMEW,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// `mask` — вид файлов, например `*.exe`. Закрыли без выбора — `None`. Ждёт ответа
/// человека, поэтому зовётся из своего потока.
pub fn pick(title: &str, mask: &str) -> Option<PathBuf> {
    let title = wide(title);
    // Пары «подпись, маска» через ноль, в конце — ещё один ноль.
    let filter = wide(&format!("{mask}\0{mask}\0"));
    let mut path = vec![0u16; 32 * 1024];
    let mut ask = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: размер структуры задан, строки и буфер заканчиваются нулём и живут до
    // конца вызова, длина буфера указана верно.
    if unsafe { GetOpenFileNameW(&mut ask) } == 0 {
        return None;
    }
    let len = path.iter().position(|c| *c == 0)?;
    Some(OsString::from_wide(&path[..len]).into())
}

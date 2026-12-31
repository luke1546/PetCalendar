//! Text on the clipboard.
use crate::text::wide;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;

/// Another program may hold the clipboard for a moment.
fn open(owner: HWND) -> bool {
    (0..10).any(|n| {
        if n > 0 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        unsafe { OpenClipboard(Some(owner)) }.is_ok()
    })
}

pub fn set(owner: HWND, text: &str) -> bool {
    if !open(owner) {
        return false;
    }
    let units = wide(&text.replace("\r\n", "\n").replace('\n', "\r\n"));
    unsafe {
        let _ = EmptyClipboard();
        let done = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2).is_ok_and(|memory| {
            let to = GlobalLock(memory).cast::<u16>();
            if !to.is_null() {
                std::ptr::copy_nonoverlapping(units.as_ptr(), to, units.len());
                let _ = GlobalUnlock(memory);
                if SetClipboardData(CF_UNICODETEXT.0.into(), Some(HANDLE(memory.0))).is_ok() {
                    return true;
                }
            }
            let _ = GlobalFree(Some(memory));
            false
        });
        let _ = CloseClipboard();
        done
    }
}

pub fn get(owner: HWND) -> Option<String> {
    if !open(owner) {
        return None;
    }
    unsafe {
        let text = GetClipboardData(CF_UNICODETEXT.0.into()).ok().and_then(|handle| {
            let memory = HGLOBAL(handle.0);
            let from = GlobalLock(memory).cast::<u16>();
            if from.is_null() {
                return None;
            }
            let units = std::slice::from_raw_parts(from, GlobalSize(memory) / 2);
            let end = units.iter().position(|c| *c == 0).unwrap_or(units.len());
            let text = String::from_utf16_lossy(&units[..end]).replace("\r\n", "\n");
            let _ = GlobalUnlock(memory);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}

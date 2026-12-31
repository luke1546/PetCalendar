//! Small see-through windows: the pets themselves, their names, the bubbles, the bed and the toy.
use crate::canvas::Rect;
use crate::panel::{self, Proc};
use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// A picture with see-through parts that Windows can show. Pixels are `0xaarrggbb`, premultiplied.
pub struct Picture {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    pub w: i32,
    pub h: i32,
}

impl Picture {
    pub fn new(w: i32, h: i32) -> Picture {
        let (w, h) = (w.max(1), h.max(1));
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).expect("a small bitmap");
            let old = SelectObject(dc, bitmap.into());
            Picture { dc, bitmap, old, bits: bits.cast(), w, h }
        }
    }
    pub fn pixels(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) }
    }
    pub fn from_pixmap(image: &tiny_skia::Pixmap) -> Picture {
        let mut picture = Picture::new(image.width() as i32, image.height() as i32);
        for (to, c) in picture.pixels().iter_mut().zip(image.pixels()) {
            *to = u32::from_be_bytes([c.alpha(), c.red(), c.green(), c.blue()]);
        }
        picture
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// One such window. It never takes the keyboard.
pub struct Layer {
    pub hwnd: HWND,
    pub at: Rect,
    pub shown: bool,
}

const STILL: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(SWP_NOSIZE.0 | SWP_NOACTIVATE.0 | SWP_NOOWNERZORDER.0 | SWP_NOSENDCHANGING.0);

impl Layer {
    pub fn new(class: PCWSTR, title: &str, through: bool, proc: Proc) -> Layer {
        let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        if through {
            ex |= WS_EX_TRANSPARENT;
        }
        let hwnd = panel::window(class, title, ex, WINDOW_STYLE::default(), None, proc);
        Layer { hwnd, at: Rect::default(), shown: false }
    }

    pub fn title(&self, title: &str) {
        let title = crate::text::wide(title);
        let _ = unsafe { SetWindowTextW(self.hwnd, PCWSTR(title.as_ptr())) };
    }

    /// Shows a picture at a place.
    pub fn draw(&mut self, x: i32, y: i32, picture: &Picture) {
        self.at = Rect::new(x, y, picture.w, picture.h);
        let (at, size, origin) = (POINT { x, y }, SIZE { cx: picture.w, cy: picture.h }, POINT::default());
        let blend =
            BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
        unsafe {
            let _ = GdiFlush();
            let from = (Some(picture.dc), Some(&raw const origin));
            let _ = UpdateLayeredWindow(self.hwnd, None, Some(&at), Some(&size), from.0, from.1, COLORREF(0), Some(&blend), ULW_ALPHA);
        }
        self.show();
    }
    pub fn move_to(&mut self, x: i32, y: i32) {
        if (x, y) != (self.at.x, self.at.y) {
            (self.at.x, self.at.y) = (x, y);
            let at = POINT { x, y };
            // Costs less than half of what SetWindowPos does, which matters sixty times a second.
            let flags = UPDATE_LAYERED_WINDOW_FLAGS(0);
            let moved = unsafe { UpdateLayeredWindow(self.hwnd, None, Some(&at), None, None, None, COLORREF(0), None, flags) };
            if moved.is_err() {
                let _ = unsafe { SetWindowPos(self.hwnd, None, x, y, 0, 0, STILL | SWP_NOZORDER) };
            }
        }
    }
    pub fn show(&mut self) {
        if !std::mem::replace(&mut self.shown, true) {
            let _ = unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
        }
    }
    pub fn hide(&mut self) {
        if std::mem::replace(&mut self.shown, false) {
            let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
    }
    /// Puts it above every other window. Doing this from the bottom up builds a stack.
    pub fn raise(&self) {
        if self.shown {
            let _ = unsafe { SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, STILL | SWP_NOMOVE) };
        }
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }

    #[test]
    fn moving_keeps_the_size() {
        let mut layer = Layer::new(windows::core::w!("PetCalendarLayerTest"), "", true, proc);
        layer.move_to(40, 50);
        layer.draw(100, 120, &Picture::new(30, 20));
        assert_eq!(panel::window_rect(layer.hwnd), Rect::new(100, 120, 30, 20));
        layer.move_to(140, 90);
        assert_eq!(panel::window_rect(layer.hwnd), Rect::new(140, 90, 30, 20));
        layer.hide();
        layer.move_to(10, 15);
        layer.show();
        assert_eq!(panel::window_rect(layer.hwnd), Rect::new(10, 15, 30, 20));
    }
}

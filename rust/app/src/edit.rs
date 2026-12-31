//! Text boxes. They are Windows' own edit controls, so Korean input, selection, the clipboard and
//! screen readers work as everywhere else. The window draws the frame around them.
use crate::canvas::{Align, Canvas, Color, Rect};
use crate::text::{self, wide, Font};
use crate::theme::{INK, PLACEHOLDER};
use std::cell::{Cell, RefCell};
use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{EM_GETLINECOUNT, EM_GETSEL, EM_LIMITTEXT, EM_REPLACESEL, EM_SETMARGINS, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

/// What the control's own window procedure needs; the control owns it.
struct Info {
    back: Cell<Color>,
    brush: Cell<HBRUSH>,
    /// The window shows its own menu and scroll bar for this box.
    own_menu: Cell<bool>,
    placeholder: String,
    /// What a screen reader calls it.
    name: RefCell<String>,
    font: Cell<Option<Font>>,
    multiline: bool,
    composing: Cell<bool>,
}

pub struct Edit {
    pub hwnd: HWND,
    pub multiline: bool,
    placeholder: String,
    font: Cell<Option<Font>>,
    placed: RefCell<(Rect, Rect, Vec<Rect>)>,
    shown: Cell<bool>,
}

impl Edit {
    pub fn new(parent: HWND, multiline: bool, limit: usize, back: Color, placeholder: &str) -> Edit {
        let kind = if multiline { ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN } else { ES_AUTOHSCROLL };
        let style = WS_CHILD | WS_CLIPSIBLINGS | WINDOW_STYLE(kind as u32);
        let info = Box::new(Info {
            back: Cell::new(back),
            brush: Cell::new(unsafe { CreateSolidBrush(back.gdi()) }),
            own_menu: Cell::new(false),
            placeholder: placeholder.into(),
            name: RefCell::new(placeholder.into()),
            font: Cell::new(None),
            multiline,
            composing: Cell::new(false),
        });
        unsafe {
            let module = GetModuleHandleW(None).unwrap();
            let ex = WINDOW_EX_STYLE::default();
            let hwnd = CreateWindowExW(ex, text::EDIT_CLASS, None, style, 0, 0, 1, 1, Some(parent), None, Some(module.into()), None)
                .expect("an edit control");
            SendMessageW(hwnd, EM_LIMITTEXT, Some(WPARAM(limit)), None);
            let info = Box::into_raw(info);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, info as isize);
            let _ = SetWindowSubclass(hwnd, Some(edit_proc), 1, info as usize);
            Edit {
                hwnd,
                multiline,
                placeholder: placeholder.into(),
                font: Cell::new(None),
                placed: RefCell::default(),
                shown: Cell::new(false),
            }
        }
    }

    pub fn name(&self, name: &str) {
        if let Some(info) = info(self.hwnd) {
            info.name.replace(name.into());
        }
    }

    pub fn set_back(&self, back: Color) {
        if let Some(info) = info(self.hwnd) {
            info.back.set(back);
            let old = info.brush.replace(unsafe { CreateSolidBrush(back.gdi()) });
            unsafe {
                let _ = DeleteObject(old.into());
                let _ = InvalidateRect(Some(self.hwnd), None, true);
            }
        }
    }

    /// Leaves the right-click menu and the scroll bar to the window: it gets WM_CONTEXTMENU, and
    /// EN_VSCROLL whenever something may have scrolled.
    pub fn own_menu(&self) {
        if let Some(info) = info(self.hwnd) {
            info.own_menu.set(true);
        }
    }

    pub fn send(&self, message: u32, w: usize, l: isize) -> isize {
        unsafe { SendMessageW(self.hwnd, message, Some(WPARAM(w)), Some(LPARAM(l))).0 }
    }

    /// The selection, in UTF-16 units.
    pub fn selection(&self) -> (usize, usize) {
        let (mut from, mut to) = (0u32, 0u32);
        self.send(EM_GETSEL, &raw mut from as usize, &raw mut to as isize);
        (from as usize, to as usize)
    }

    /// Takes digits only.
    pub fn digits(&self) {
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
            SetWindowLongPtrW(self.hwnd, GWL_STYLE, style | ES_NUMBER as isize);
        }
    }

    pub fn text(&self) -> String {
        let length = unsafe { GetWindowTextLengthW(self.hwnd) };
        let mut buffer = vec![0u16; length as usize + 1];
        let got = unsafe { GetWindowTextW(self.hwnd, &mut buffer) };
        String::from_utf16_lossy(&buffer[..got as usize]).replace("\r\n", "\n")
    }

    pub fn set_text(&self, value: &str) {
        let value = wide(&value.replace('\r', "").replace('\n', "\r\n"));
        let _ = unsafe { SetWindowTextW(self.hwnd, PCWSTR(value.as_ptr())) };
    }

    pub fn focused(&self) -> bool {
        unsafe { GetFocus() == self.hwnd }
    }

    pub fn focus(&self, select: bool) {
        unsafe {
            let _ = SetFocus(Some(self.hwnd));
            if select {
                SendMessageW(self.hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            }
        }
    }

    /// Moves the control to `r`, showing only what lies in `clip` and outside `covers`.
    pub fn place(&self, r: Rect, clip: Rect, covers: &[Rect], font: Font) {
        let same_font = self.font.get().is_some_and(|f| f.handle == font.handle);
        let seen = r.cut(clip);
        // A focused box scrolled out of sight keeps the keyboard, so it stays shown with nothing visible.
        if seen.empty() && !self.focused() {
            return self.hide();
        }
        let holes: Vec<Rect> = covers.iter().map(|c| c.cut(seen)).filter(|c| !c.empty()).collect();
        unsafe {
            if !same_font {
                self.font.set(Some(font));
                if let Some(info) = info(self.hwnd) {
                    info.font.set(Some(font));
                }
                SendMessageW(self.hwnd, WM_SETFONT, Some(WPARAM(font.handle.0 as usize)), Some(LPARAM(1)));
                SendMessageW(self.hwnd, EM_SETMARGINS, Some(WPARAM(3)), Some(LPARAM(0)));
            }
            let place = (r, seen, holes);
            if *self.placed.borrow() != place {
                let local = |c: Rect| CreateRectRgn(c.x - r.x, c.y - r.y, c.right() - r.x, c.bottom() - r.y);
                let region = (seen != r || !place.2.is_empty()).then(|| {
                    let region = local(seen);
                    for hole in &place.2 {
                        let hole = local(*hole);
                        CombineRgn(Some(region), Some(region), Some(hole), RGN_DIFF);
                        let _ = DeleteObject(hole.into());
                    }
                    region
                });
                SetWindowRgn(self.hwnd, region, true);
                let _ = SetWindowPos(self.hwnd, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE);
                self.placed.replace(place);
            }
            if !self.shown.replace(true) {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }

    pub fn hide(&self) {
        if self.shown.replace(false) {
            let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
    }

    /// Draws the contents the way the control would: used while it is hidden behind something.
    pub fn paint(&self, g: &Canvas, r: Rect, font: Font) {
        let text = self.text();
        let (text, color) = if text.is_empty() { (self.placeholder.clone(), PLACEHOLDER) } else { (text, INK) };
        g.push(r, 0);
        if self.multiline {
            for (i, line) in text::wrap(&text, font, r.w).iter().enumerate() {
                g.text(line, font, Rect::new(r.x, r.y + i as i32 * font.height, r.w, font.height), color, Align::Left);
            }
        } else {
            g.text(&text, font, Rect::new(r.x, r.y, r.w.max(text::width(&text, font)), font.height), color, Align::Left);
        }
        g.pop();
    }
}

impl Drop for Edit {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

fn info(hwnd: HWND) -> Option<&'static Info> {
    unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Info).as_ref() }
}

/// Answers WM_CTLCOLOREDIT for one of our controls.
pub fn colors(hwnd: HWND, dc: HDC) -> Option<LRESULT> {
    let info = info(hwnd)?;
    unsafe {
        SetTextColor(dc, INK.gdi());
        SetBkColor(dc, info.back.get().gdi());
    }
    Some(LRESULT(info.brush.get().0 as isize))
}

extern "system" fn edit_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, _: usize, data: usize) -> LRESULT {
    let info = unsafe { &*(data as *const Info) };
    unsafe {
        match msg {
            WM_IME_STARTCOMPOSITION => {
                info.composing.set(true);
                let _ = InvalidateRect(Some(hwnd), None, true);
            }
            WM_IME_ENDCOMPOSITION => info.composing.set(false),
            // Asked by a screen reader. Naming makes it ask again, when the name is gone from here.
            WM_GETOBJECT => {
                let name = info.name.take();
                if !name.is_empty() {
                    crate::access::name_edit(hwnd, &name);
                }
            }
            WM_CONTEXTMENU if info.own_menu.get() => {
                return SendMessageW(GetParent(hwnd).unwrap_or_default(), msg, Some(WPARAM(hwnd.0 as usize)), Some(l));
            }
            // Enter, Tab and Esc in a one-line box belong to the window; the box would only beep.
            WM_CHAR if !info.multiline && matches!(w.0, 9 | 13 | 27) => return LRESULT(0),
            // Ctrl+Backspace deletes the word before the caret.
            WM_CHAR if w.0 == 0x7f => {
                delete_word(hwnd);
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let height = info.font.get().map_or(1, |f| f.height);
                let mut r = RECT::default();
                let _ = GetClientRect(hwnd, &mut r);
                let lines = SendMessageW(hwnd, EM_GETLINECOUNT, None, None).0 as i32;
                if !info.multiline || lines * height <= r.bottom {
                    let parent = GetParent(hwnd).unwrap_or_default();
                    return SendMessageW(parent, msg, Some(w), Some(l));
                }
            }
            WM_NCDESTROY => {
                let result = DefSubclassProc(hwnd, msg, w, l);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _ = DeleteObject(info.brush.get().into());
                drop(Box::from_raw(data as *mut Info));
                return result;
            }
            _ => {}
        }
        let result = DefSubclassProc(hwnd, msg, w, l);
        let empty = || GetWindowTextLengthW(hwnd) == 0 && !info.composing.get();
        if msg == WM_PAINT && empty() && !info.placeholder.is_empty() {
            if let Some(font) = info.font.get() {
                let dc = GetDC(Some(hwnd));
                let old = SelectObject(dc, font.handle.into());
                SetTextColor(dc, PLACEHOLDER.gdi());
                SetBkMode(dc, TRANSPARENT);
                let units: Vec<u16> = info.placeholder.encode_utf16().collect();
                let _ = TextOutW(dc, 0, 0, &units);
                SelectObject(dc, old);
                ReleaseDC(Some(hwnd), dc);
            }
        }
        // The first and the last letter switch the placeholder.
        if matches!(msg, WM_CHAR | WM_SETTEXT | WM_CLEAR | WM_CUT | WM_PASTE | WM_UNDO) || (msg == WM_KEYDOWN && w.0 == 0x2e) {
            let _ = InvalidateRect(Some(hwnd), None, true);
        }
        let moves = matches!(msg, WM_KEYDOWN | WM_CHAR | WM_MOUSEWHEEL | WM_MOUSEMOVE | WM_SIZE | WM_SETFONT | WM_SETTEXT | WM_PASTE);
        if moves && info.own_menu.get() && (msg != WM_MOUSEMOVE || w.0 & 1 != 0) {
            let what = WPARAM((EN_VSCROLL as usize) << 16);
            SendMessageW(GetParent(hwnd).unwrap_or_default(), WM_COMMAND, Some(what), Some(LPARAM(hwnd.0 as isize)));
        }
        result
    }
}

fn delete_word(hwnd: HWND) {
    unsafe {
        let (mut from, mut to) = (0u32, 0u32);
        let at = |v: &mut u32| v as *mut u32 as usize;
        SendMessageW(hwnd, EM_GETSEL, Some(WPARAM(at(&mut from))), Some(LPARAM(at(&mut to) as isize)));
        if from == to {
            let mut buffer = vec![0u16; GetWindowTextLengthW(hwnd) as usize + 1];
            GetWindowTextW(hwnd, &mut buffer);
            let blank = |c: u16| matches!(c, 9 | 10 | 13 | 32);
            let mut i = from as usize;
            while i > 0 && blank(buffer[i - 1]) {
                i -= 1;
            }
            while i > 0 && !blank(buffer[i - 1]) {
                i -= 1;
            }
            SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(i)), Some(LPARAM(to as isize)));
        }
        let nothing = [0u16];
        SendMessageW(hwnd, EM_REPLACESEL, Some(WPARAM(1)), Some(LPARAM(nothing.as_ptr() as isize)));
    }
}

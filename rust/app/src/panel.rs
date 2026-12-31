//! What the smaller windows (widget, alarms, notes) share: a frameless window with a picture, what the
//! pointer is on, and tooltips.
use crate::canvas::{Canvas, Color, Rect};
use crate::text::{self, wide, Font};
use crate::theme::{px, FRAME, PAPER};
use crate::ui::{Action, Hit, Painter, Pointer};
use petcalendar_core::model::Settings;
use petcalendar_core::{AppError, Result};
use std::cell::{Cell, RefCell};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub type Proc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// Makes a hidden window of ours, registering its class the first time.
pub fn window(class: PCWSTR, title: &str, ex: WINDOW_EX_STYLE, style: WINDOW_STYLE, owner: Option<HWND>, proc: Proc) -> HWND {
    unsafe {
        let module: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let about = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            hInstance: module,
            hIcon: LoadIconW(Some(module), PCWSTR(1 as _)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        // Fails harmlessly when it is known already.
        RegisterClassExW(&about);
        let title = wide(title);
        CreateWindowExW(ex, class, PCWSTR(title.as_ptr()), style | WS_POPUP, 0, 0, 1, 1, owner, None, Some(module), None)
            .unwrap_or_default()
    }
}

pub fn cursor() -> (i32, i32) {
    let mut at = POINT::default();
    let _ = unsafe { GetCursorPos(&mut at) };
    (at.x, at.y)
}

fn rect(r: RECT) -> Rect {
    Rect::ltrb(r.left, r.top, r.right, r.bottom)
}

pub fn window_rect(hwnd: HWND) -> Rect {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(hwnd, &mut r) };
    rect(r)
}

/// The usable part of the monitor a rectangle is on; None when it is on none.
pub fn area_of(r: Rect) -> Option<Rect> {
    let monitor = unsafe { MonitorFromRect(&r.win(), MONITOR_DEFAULTTONULL) };
    (!monitor.is_invalid()).then(|| monitor_area(monitor))
}
pub fn monitor_area(monitor: HMONITOR) -> Rect {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(monitor, &mut info) };
    rect(info.rcWork)
}
pub fn primary_area() -> Rect {
    monitor_area(unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) })
}

pub fn message_box(text: &str, title: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let (text, title) = (wide(text), wide(title));
    let owner = crate::host::window();
    let owner = unsafe { IsWindowVisible(owner) }.as_bool().then_some(owner);
    unsafe { MessageBoxW(owner, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), style | MB_SETFOREGROUND) }
}

/// Sizes in points, as 4.x gives them for these windows, with the text size setting added.
pub fn pt(s: f32, points: f32, weight: i32, sample: &str) -> Font {
    crate::theme::font(s, (points - 1.0) * 4.0 / 3.0, weight, sample)
}

pub fn save_png(path: &str, w: i32, h: i32, pixels: &[u32], premultiplied: bool) -> Result<()> {
    let mut image = tiny_skia::Pixmap::new(w.max(1) as u32, h.max(1) as u32).expect("a picture has a size");
    for (out, c) in image.pixels_mut().iter_mut().zip(pixels) {
        let alpha = if premultiplied { (c >> 24) as u8 } else { 255 };
        let part = |shift: u32| ((c >> shift) as u8).min(alpha);
        *out = tiny_skia::PremultipliedColorU8::from_rgba(part(16), part(8), part(0), alpha).expect("parts within alpha");
    }
    image.save_png(path).map_err(|e| AppError::new(500, e.to_string()))
}

pub struct Panel {
    pub hwnd: HWND,
    pub canvas: Canvas,
    pub s: f32,
    pub pointer: Pointer,
    pub hits: Vec<Hit>,
    tracking: bool,
}

impl Panel {
    pub fn new(class: PCWSTR, title: &str, ex: WINDOW_EX_STYLE, proc: Proc) -> Panel {
        let hwnd = window(class, title, ex, WS_CLIPCHILDREN, None, proc);
        let mut panel = Panel { hwnd, canvas: Canvas::new(1, 1), s: 1.0, pointer: Pointer::default(), hits: Vec::new(), tracking: false };
        panel.sync_scale();
        panel
    }

    pub fn sync_scale(&mut self) {
        self.s = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as f32 / 96.0;
    }

    pub fn rect(&self) -> Rect {
        window_rect(self.hwnd)
    }
    pub fn size(&self) -> Rect {
        let r = self.rect();
        Rect::new(0, 0, r.w, r.h)
    }
    pub fn place(&self, r: Rect) {
        let _ = unsafe { SetWindowPos(self.hwnd, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE) };
    }
    pub fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) }.as_bool()
    }
    pub fn invalidate(&self) {
        let _ = unsafe { InvalidateRect(Some(self.hwnd), None, false) };
    }

    /// Rounds the corners of the window.
    pub fn shape(&self, radius: f32) {
        let r = self.size();
        let d = px(radius * 2.0, self.s);
        unsafe { SetWindowRgn(self.hwnd, Some(CreateRoundRectRgn(0, 0, r.w + 1, r.h + 1, d, d)), true) };
    }

    /// The paper and frame of these windows.
    pub fn paper(p: &Painter, r: Rect, radius: f32) {
        let s = p.s;
        let inner = r.f().grown(-s);
        p.g.rect(r, FRAME);
        p.g.fill(inner, (radius - 1.0) * s, PAPER);
    }

    /// Draws everything anew into the picture. Text boxes are put in place.
    pub fn draw(&mut self, settings: &Settings, paint: impl FnOnce(&mut Painter, Rect)) {
        let size = self.size();
        self.sync_scale();
        self.canvas.resize(size.w, size.h);
        self.canvas.begin(size);
        let mut p = Painter::new(&self.canvas, self.s, settings, self.pointer.clone());
        paint(&mut p, size);
        let (hits, edits, covers) = (p.hits, p.edits, p.covers);
        for e in &edits {
            e.edit.place(e.rect, e.clip, &covers, e.font);
        }
        self.hits = hits;
    }

    /// Answers WM_PAINT.
    pub fn paint(&mut self, settings: &Settings, paint: impl FnOnce(&mut Painter, Rect)) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(self.hwnd, &mut ps);
            self.draw(settings, paint);
            self.canvas.copy_to(dc, self.size());
            let _ = EndPaint(self.hwnd, &ps);
        }
    }

    pub fn capture(&self, path: &str) -> Result<()> {
        let (w, h) = self.canvas.size();
        save_png(path, w, h, self.canvas.pixels(), false)
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<&Action> {
        self.hits.iter().rev().find(|h| h.rect.has(x, y)).map(|h| &h.action)
    }

    /// True when the pointer came to something else.
    pub fn moved(&mut self, x: i32, y: i32) -> bool {
        if !std::mem::replace(&mut self.tracking, true) {
            let mut track =
                TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
            let _ = unsafe { TrackMouseEvent(&mut track) };
        }
        self.hover(self.hit(x, y).cloned())
    }
    fn hover(&mut self, on: Option<Action>) -> bool {
        let changed = self.pointer.hover != on;
        if changed {
            self.pointer.hover = on;
            self.invalidate();
        }
        changed
    }
    pub fn left(&mut self) {
        self.tracking = false;
        self.hover(None);
        hide_tip();
    }
    pub fn press(&mut self, x: i32, y: i32) -> Option<Action> {
        hide_tip();
        self.pointer.press = self.hit(x, y).cloned();
        self.pointer.focus = None;
        self.pointer.cues = false;
        self.invalidate();
        self.pointer.press.clone()
    }
    /// What was clicked: pressed and released on the same thing.
    pub fn release(&mut self, x: i32, y: i32) -> Option<Action> {
        let pressed = self.pointer.press.take()?;
        self.invalidate();
        (self.hit(x, y) == Some(&pressed)).then_some(pressed)
    }
    /// Moves the keyboard to the next or previous thing.
    pub fn tab(&mut self, by: i32) {
        let mut order: Vec<Action> = Vec::new();
        for h in &self.hits {
            if !order.contains(&h.action) {
                order.push(h.action.clone());
            }
        }
        if order.is_empty() {
            return;
        }
        let now = self.pointer.focus.as_ref().and_then(|a| order.iter().position(|o| o == a));
        let next = now.map_or(if by > 0 { 0 } else { order.len() as i32 - 1 }, |i| (i as i32 + by).rem_euclid(order.len() as i32));
        self.pointer.focus = Some(order.swap_remove(next as usize));
        self.pointer.cues = true;
        self.invalidate();
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

pub fn point(l: LPARAM) -> (i32, i32) {
    (i32::from(l.0 as i16), i32::from((l.0 >> 16) as i16))
}

/// The edge or corner of a window that a point resizes.
pub fn resize_edge(size: Rect, x: i32, y: i32, edge: i32) -> Option<u32> {
    let (l, r, t, b) = (x < edge, x >= size.w - edge, y < edge, y >= size.h - edge);
    Some(match (l, r, t, b) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        (true, ..) => HTLEFT,
        (_, true, ..) => HTRIGHT,
        _ => return None,
    })
}

// ---- Tooltips ----
thread_local! {
    static TIP: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static WAITING: RefCell<Option<crate::timer::Timer>> = const { RefCell::new(None) };
}

fn tool(text: &mut [u16]) -> TTTOOLINFOW {
    TTTOOLINFOW {
        cbSize: size_of::<TTTOOLINFOW>() as u32,
        uFlags: TTF_TRACK | TTF_ABSOLUTE,
        hwnd: crate::host::window(),
        uId: 1,
        lpszText: PWSTR(text.as_mut_ptr()),
        ..Default::default()
    }
}

/// Explains the thing under the pointer after it has rested there.
pub fn tip(words: Option<String>) {
    hide_tip();
    if let Some(words) = words.filter(|w| !w.is_empty()) {
        WAITING.set(Some(crate::timer::Timer::once(600, move || show_tip(&words))));
    }
}

/// Says something at the pointer for a moment.
pub fn flash(words: &str) {
    hide_tip();
    show_tip(words);
    WAITING.set(Some(crate::timer::Timer::once(1800, hide_tip)));
}

fn show_tip(words: &str) {
    let mut text = wide(words);
    unsafe {
        if TIP.get().is_invalid() {
            let ex = WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            let style = WS_POPUP | WINDOW_STYLE(TTS_NOPREFIX | TTS_ALWAYSTIP);
            let made = CreateWindowExW(ex, w!("tooltips_class32"), None, style, 0, 0, 0, 0, None, None, None, None);
            TIP.set(made.unwrap_or_default());
            let about = tool(&mut text);
            SendMessageW(TIP.get(), TTM_ADDTOOLW, None, Some(LPARAM(&raw const about as isize)));
            SendMessageW(TIP.get(), TTM_SETMAXTIPWIDTH, None, Some(LPARAM(420)));
        }
        let about = tool(&mut text);
        let info = Some(LPARAM(&raw const about as isize));
        let (x, y) = cursor();
        SendMessageW(TIP.get(), TTM_UPDATETIPTEXTW, None, info);
        let at = (x + 12) as u16 as isize | ((y + 20) as u16 as isize) << 16;
        SendMessageW(TIP.get(), TTM_TRACKPOSITION, None, Some(LPARAM(at)));
        SendMessageW(TIP.get(), TTM_TRACKACTIVATE, Some(WPARAM(1)), info);
    }
}

pub fn hide_tip() {
    WAITING.set(None);
    if !TIP.get().is_invalid() {
        let about = tool(&mut [0]);
        unsafe { SendMessageW(TIP.get(), TTM_TRACKACTIVATE, Some(WPARAM(0)), Some(LPARAM(&raw const about as isize))) };
    }
}

// ---- Buttons of these windows ----
#[derive(Clone, Copy, PartialEq)]
pub enum Face<'a> {
    Words(&'a str),
    /// With a plus sign before it, on orange.
    Main(&'a str),
    Icon(&'static str),
}

pub fn small_button(p: &mut Painter, action: Action, face: Face, r: Rect) {
    let s = p.s;
    let (hover, pressed) = (p.hover(&action), p.pressed(&action));
    let main = matches!(face, Face::Main(_));
    let shadow = if main && !pressed { 2.0 * s } else { 0.0 };
    let mut a = r.f().grown(-s);
    (a.w, a.h) = (a.w - shadow - 1.0, a.h - shadow - 1.0);
    if pressed {
        a = a.moved(s, s);
    }
    let ink = crate::theme::INK;
    if main {
        p.g.fill(a.moved(shadow, shadow), 8.0 * s, ink);
        let fill = if pressed {
            0xf46740
        } else if hover {
            0xff865f
        } else {
            0xff7146
        };
        p.g.boxed(a, 8.0 * s, Color(fill), ink, s);
    } else if hover || pressed {
        p.g.fill(a, a.h / 2.0, Color(if pressed { 0xf1e2c8 } else { 0xf9ecd6 }));
    }
    match face {
        Face::Icon(name) => {
            let side = 15.0 * s;
            let at = crate::canvas::Area::new(a.x + (a.w - side) / 2.0, a.y + (a.h - side) / 2.0, side, side);
            p.g.icon(name, at, ink, 1.8);
        }
        Face::Words(words) => p.g.text(words, pt(s, 10.0, 400, words), r, ink, crate::canvas::Align::Center),
        Face::Main(words) => {
            let f = pt(s, 10.0, 400, words);
            let (plus, room) = (9.0 * s, px(15.0, s));
            let x = a.x + (a.w - text::width(words, f) as f32 - room as f32) / 2.0;
            p.g.icon("plus", crate::canvas::Area::new(x, a.y + (a.h - plus) / 2.0, plus, plus), ink, 3.0);
            let at = Rect::new(x as i32 + room, r.y, r.w, r.h - shadow as i32);
            p.g.text(words, f, at, ink, crate::canvas::Align::Left);
        }
    }
    p.ring(&action, a.grown(-3.0 * s), 6.0 * s);
    p.hit(action, r);
}

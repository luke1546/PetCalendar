//! The main window: creation, messages, its frameless border and the message loop.
use crate::app::{After, App, Saved, TIMER_CLOCK, WM_SAVED};
use crate::automation;
use crate::canvas::Rect;
use crate::edit;
use crate::shell;
use crate::theme::px;
use petcalendar_core::Result;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::Ime::{ImmAssociateContext, HIMC};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// A request from the automation input; the parameter owns the JSON value.
pub const WM_REQUEST: u32 = WM_APP + 2;
/// The size changed while the app was busy.
const WM_SYNC: u32 = WM_APP + 3;
/// Something to do with the app; the parameter owns the boxed function.
const WM_CALL: u32 = WM_APP + 4;
/// Something to do while the app is free to be used by others.
const WM_FREE: u32 = WM_APP + 5;

static MAIN: AtomicIsize = AtomicIsize::new(0);

type Call = Box<dyn FnOnce(&mut App)>;
type Free = Box<dyn FnOnce()>;

/// The main window, also from other threads.
pub fn window() -> HWND {
    HWND(MAIN.load(Ordering::Relaxed) as _)
}

fn post<T>(message: u32, value: T) {
    let raw = Box::into_raw(Box::new(value));
    if unsafe { PostMessageW(Some(window()), message, WPARAM(0), LPARAM(raw as isize)) }.is_err() {
        drop(unsafe { Box::from_raw(raw) });
    }
}

/// Does something with the app soon. For the other windows, which run on the same thread.
pub fn send(work: impl FnOnce(&mut App) + 'static) {
    post::<Call>(WM_CALL, Box::new(work));
}
/// The same, from another thread.
pub fn send_across(work: impl FnOnce(&mut App) + Send + 'static) {
    post::<Call>(WM_CALL, Box::new(work));
}
/// Runs something on the window's thread soon, with nothing borrowed.
pub fn run_soon(work: impl FnOnce() + 'static) {
    post::<Free>(WM_FREE, Box::new(work));
}
pub fn run_across(work: impl FnOnce() + Send + 'static) {
    post::<Free>(WM_FREE, Box::new(work));
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// Saves that ended and the app has not heard of yet, in their order.
    static SAVED: RefCell<VecDeque<Saved>> = const { RefCell::new(VecDeque::new()) };
    /// The text box that had the keyboard when the window was left.
    static LEFT_IN: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
}

/// Runs `work` on the app, then whatever it asked to be done afterwards. None when it is busy or gone.
pub fn with<T>(work: impl FnOnce(&mut App) -> T) -> Option<T> {
    let (result, hwnd, after) = APP.with(|cell| {
        let mut app = cell.try_borrow_mut().ok()?;
        let app = app.as_mut()?;
        let result = work(app);
        Some((result, app.hwnd, std::mem::take(&mut app.after)))
    })?;
    for after in after {
        match after {
            After::Show(how) => drop(unsafe { ShowWindow(hwnd, how) }),
            After::Draw => drop(unsafe { UpdateWindow(hwnd) }),
            After::Run(work) => work(),
        }
    }
    Some(result)
}

/// The app is there, but may be in use.
fn running() -> bool {
    APP.with(|a| a.try_borrow().map_or(true, |a| a.is_some()))
}

/// Tells the app which saves ended. While it is busy they wait: without this the change would never be
/// shown, and the app would take itself to be saving for good.
fn finish_saves(hwnd: HWND) {
    while SAVED.with_borrow(|s| !s.is_empty()) {
        let told = with(|app| {
            if let Some(saved) = SAVED.with_borrow_mut(VecDeque::pop_front) {
                app.saved(saved);
            }
        });
        if told.is_none() {
            if running() {
                let _ = unsafe { PostMessageW(Some(hwnd), WM_SAVED, WPARAM(0), LPARAM(0)) };
            }
            return;
        }
    }
}

/// Saves what is left and closes.
pub fn quit(hwnd: HWND) {
    let app = APP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut a| a.take()));
    if let Some(mut app) = app {
        shell::stop();
        app.stop();
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
            drop(app);
            let _ = DestroyWindow(hwnd);
        }
    }
}

/// Brings the window to the front, whichever program is in use.
pub fn show() {
    let hwnd = window();
    unsafe {
        let _ = ShowWindow(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
        let front = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let own = GetCurrentThreadId();
        let joined = front != 0 && front != own && AttachThreadInput(front, own, true).as_bool();
        let _ = SetForegroundWindow(hwnd);
        if joined {
            let _ = AttachThreadInput(front, own, false);
        }
        let _ = UpdateWindow(hwnd);
    }
    with(|app| app.shown());
}

fn point(l: LPARAM) -> (i32, i32) {
    (i32::from(l.0 as i16), i32::from((l.0 >> 16) as i16))
}

fn client(hwnd: HWND) -> Rect {
    let mut r = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut r) };
    Rect::new(0, 0, r.right, r.bottom)
}

pub fn work_area(hwnd: HWND) -> (Rect, Rect) {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) };
    let rect = |r: RECT| Rect::ltrb(r.left, r.top, r.right, r.bottom);
    (rect(info.rcWork), rect(info.rcMonitor))
}

/// Takes on the window's current size: rounded corners, layout, maximized state.
fn sync_size(hwnd: HWND) {
    let r = client(hwnd);
    if r.empty() || unsafe { IsIconic(hwnd) }.as_bool() {
        return;
    }
    let maximized = unsafe { IsZoomed(hwnd) }.as_bool();
    let radius = with(|app| {
        app.view.maximized = maximized;
        app.resize(r.w, r.h);
        px(36.0, app.scale())
    });
    if let Some(radius) = radius {
        unsafe {
            let region = (!maximized).then(|| CreateRoundRectRgn(0, 0, r.w + 1, r.h + 1, radius, radius));
            SetWindowRgn(hwnd, region, true);
        }
    } else {
        let _ = unsafe { PostMessageW(Some(hwnd), WM_SYNC, WPARAM(0), LPARAM(0)) };
    }
}

/// Which edge or corner a point resizes. Corners reach further along each side.
fn resize_hit(size: Rect, x: i32, y: i32, s: f32) -> Option<u32> {
    let (edge, corner) = (px(10.0, s), px(22.0, s));
    let near = |reach: i32| (x < reach, x >= size.w - reach, y < reach, y >= size.h - reach);
    let ((left, right, top, bottom), (l, r, t, b)) = (near(edge), near(corner));
    match () {
        _ if (top && l) || (left && t) => Some(HTTOPLEFT),
        _ if (top && r) || (right && t) => Some(HTTOPRIGHT),
        _ if (bottom && l) || (left && b) => Some(HTBOTTOMLEFT),
        _ if (bottom && r) || (right && b) => Some(HTBOTTOMRIGHT),
        _ if top => Some(HTTOP),
        _ if bottom => Some(HTBOTTOM),
        _ if left => Some(HTLEFT),
        _ if right => Some(HTRIGHT),
        _ => None,
    }
}

fn paint(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let r = Rect::ltrb(ps.rcPaint.left, ps.rcPaint.top, ps.rcPaint.right, ps.rcPaint.bottom);
        with(|app| {
            app.paint(r);
            app.canvas.copy_to(dc, r);
        });
        let _ = EndPaint(hwnd, &ps);
    }
}

extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let zero = LRESULT(0);
    let default = || unsafe { DefWindowProcW(hwnd, msg, w, l) };
    let (x, y) = point(l);
    match msg {
        // The frame is drawn inside the client area; the sizing style only gives snapping and resizing.
        WM_NCCALCSIZE | WM_NCPAINT => zero,
        WM_NCACTIVATE => LRESULT(1),
        WM_ERASEBKGND => LRESULT(1),
        WM_GETOBJECT => crate::access::object(hwnd, w, l).unwrap_or_else(default),
        WM_PAINT => {
            paint(hwnd);
            zero
        }
        WM_SIZE | WM_SYNC => {
            sync_size(hwnd);
            zero
        }
        WM_DPICHANGED => {
            with(|app| app.set_dpi((w.0 & 0xffff) as u32));
            let r = unsafe { *(l.0 as *const RECT) };
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = unsafe { SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags) };
            sync_size(hwnd);
            zero
        }
        WM_GETMINMAXINFO => {
            let (work, monitor) = work_area(hwnd);
            let s = with(|app| app.scale()).unwrap_or(1.0);
            let info = unsafe { &mut *(l.0 as *mut MINMAXINFO) };
            info.ptMaxPosition = POINT { x: work.x - monitor.x, y: work.y - monitor.y };
            info.ptMaxSize = POINT { x: work.w, y: work.h };
            info.ptMinTrackSize = POINT { x: px(800.0, s).min(work.w), y: px(600.0, s).min(work.h) };
            zero
        }
        WM_NCHITTEST => {
            let mut at = POINT { x, y };
            let _ = unsafe { ScreenToClient(hwnd, &mut at) };
            let size = client(hwnd);
            let hit = with(|app| {
                if !app.view.maximized {
                    if let Some(edge) = resize_hit(size, at.x, at.y, app.scale()) {
                        return edge;
                    }
                }
                let free = app.dialogs.is_empty() && app.hit(at.x, at.y).is_none() && app.view.drags(at.x, at.y);
                if free {
                    HTCAPTION
                } else {
                    HTCLIENT
                }
            });
            LRESULT(hit.unwrap_or(HTCLIENT) as isize)
        }
        WM_SETCURSOR if (l.0 & 0xffff) as u32 == HTCLIENT && HWND(w.0 as _) == hwnd => {
            let mut at = POINT::default();
            let _ = unsafe { GetCursorPos(&mut at) };
            let _ = unsafe { ScreenToClient(hwnd, &mut at) };
            let cursor = with(|app| app.cursor(at.x, at.y)).unwrap_or(IDC_ARROW);
            unsafe { SetCursor(LoadCursorW(None, cursor).ok()) };
            LRESULT(1)
        }
        WM_CTLCOLOREDIT => edit::colors(HWND(l.0 as _), HDC(w.0 as _)).unwrap_or_else(default),
        WM_COMMAND => {
            let edit = HWND(l.0 as _);
            let code = (w.0 >> 16) as u32;
            let done = match code {
                EN_CHANGE => with(|app| app.text_changed(edit)),
                EN_SETFOCUS | EN_KILLFOCUS => {
                    // The frame around the box shows the focus.
                    let mut r = RECT::default();
                    unsafe {
                        let _ = GetWindowRect(edit, &mut r);
                        let corners = [POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom }].map(|mut c| {
                            let _ = ScreenToClient(hwnd, &mut c);
                            c
                        });
                        let r = Rect::ltrb(corners[0].x, corners[0].y, corners[1].x, corners[1].y).grown(48);
                        let _ = InvalidateRect(Some(hwnd), Some(&r.win()), false);
                    }
                    if code == EN_SETFOCUS {
                        with(|app| app.text_focused())
                    } else {
                        Some(())
                    }
                }
                _ => Some(()),
            };
            if done.is_none() {
                let _ = unsafe { PostMessageW(Some(hwnd), msg, w, l) };
            }
            zero
        }
        WM_MOUSEMOVE => {
            let mut track =
                TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = unsafe { TrackMouseEvent(&mut track) };
            // While the mouse is captured Windows does not ask for a cursor.
            let cursor = with(|app| {
                app.moved(x, y);
                app.drag_cursor()
            });
            if let Some(cursor) = cursor.flatten() {
                unsafe { SetCursor(LoadCursorW(None, cursor).ok()) };
            }
            zero
        }
        WM_MOUSELEAVE => {
            with(|app| app.left());
            zero
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            // What is pressed must be what is on screen.
            let _ = unsafe { UpdateWindow(hwnd) };
            if with(|app| app.pressed(x, y)) == Some(true) {
                unsafe { SetCapture(hwnd) };
            }
            zero
        }
        WM_LBUTTONUP => {
            with(|app| app.released(x, y));
            let _ = unsafe { ReleaseCapture() };
            zero
        }
        WM_CAPTURECHANGED => {
            with(|app| app.cancel_drag());
            zero
        }
        WM_RBUTTONUP => {
            with(|app| app.menu(x, y));
            zero
        }
        WM_MOUSEWHEEL => {
            let mut at = POINT { x, y };
            let _ = unsafe { ScreenToClient(hwnd, &mut at) };
            with(|app| app.wheel(at.x, at.y, i32::from((w.0 >> 16) as i16)));
            zero
        }
        WM_CHAR => {
            if let Some(c) = char::from_u32(w.0 as u32) {
                with(|app| app.typed(c));
            }
            zero
        }
        WM_TIMER => {
            with(|app| app.ticked(w.0));
            zero
        }
        WM_SAVED => {
            if l.0 != 0 {
                let saved = unsafe { Box::from_raw(l.0 as *mut Saved) };
                SAVED.with_borrow_mut(|s| s.push_back(*saved));
            }
            finish_saves(hwnd);
            zero
        }
        WM_CALL => {
            let mut work = Some(unsafe { Box::from_raw(l.0 as *mut Call) });
            with(|app| work.take().map(|w| w(app)));
            if let Some(work) = work.filter(|_| running()) {
                // Busy: once more in a moment.
                post::<Call>(WM_CALL, *work);
            }
            zero
        }
        WM_FREE => {
            let work = unsafe { Box::from_raw(l.0 as *mut Free) };
            (*work)();
            zero
        }
        WM_SHOWWINDOW => {
            if w.0 == 0 {
                with(|app| app.hidden());
            } else {
                sync_size(hwnd);
            }
            default()
        }
        WM_REQUEST => {
            let request = unsafe { Box::from_raw(l.0 as *mut serde_json::Value) };
            automation::answer(hwnd, &request);
            zero
        }
        WM_ACTIVATE => {
            if (w.0 & 0xffff) as u32 == WA_INACTIVE {
                LEFT_IN.set(unsafe { GetFocus() });
                return zero;
            }
            let edit = LEFT_IN.replace(HWND::default());
            // Not when something drawn has the keyboard, or is being given it right now.
            let free = with(|app| !app.has_focus()) == Some(true);
            let back = unsafe { free && edit != hwnd && IsChild(hwnd, edit).as_bool() && IsWindowVisible(edit).as_bool() };
            let _ = unsafe { SetFocus(Some(if back { edit } else { hwnd })) };
            zero
        }
        WM_CLOSE => {
            with(|app| app.hide());
            zero
        }
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION => {
            if w.0 != 0 {
                quit(hwnd);
            }
            zero
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            zero
        }
        _ => shell::message(hwnd, msg, w, l).unwrap_or_else(default),
    }
}

/// Gives the app a key before the control it is meant for. True when it was used up.
pub fn preprocess(m: &MSG) -> bool {
    let ours = m.hwnd == window() || unsafe { IsChild(window(), m.hwnd) }.as_bool();
    if !ours || !matches!(m.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
        return false;
    }
    let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(i32::from(key.0)) } < 0;
    let (ctrl, shift, alt) = (down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU));
    with(|app| app.key(m.hwnd, VIRTUAL_KEY(m.wParam.0 as u16), ctrl, shift, alt)) == Some(true)
}

pub fn run(dir: &Path, scale: Option<f32>, automated: bool) -> Result<()> {
    let started = std::time::Instant::now();
    unsafe {
        let module: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(window_proc),
            hInstance: module,
            hIcon: LoadIconW(Some(module), PCWSTR(1 as _)).unwrap_or_default(),
            lpszClassName: w!("PetCalendarWindow"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let style = WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CLIPCHILDREN;
        let title = crate::text::wide(crate::identity::NAME);
        let title = PCWSTR(title.as_ptr());
        let hwnd = CreateWindowExW(WS_EX_APPWINDOW, class.lpszClassName, title, style, 0, 0, 800, 600, None, None, Some(module), None)
            .map_err(|e| petcalendar_core::AppError::new(500, e.message()))?;
        MAIN.store(hwnd.0 as isize, Ordering::Relaxed);
        let policy = DWMNCRP_DISABLED;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY, (&raw const policy).cast(), size_of_val(&policy) as u32);
        // Letters are shortcuts here even while the keyboard is in Hangul mode; text boxes keep their IME.
        ImmAssociateContext(hwnd, HIMC::default());
        let fresh = !dir.join("calendar.json").exists() && !dir.join("pets.json").exists();
        let app = App::new(hwnd, dir, GetDpiForWindow(hwnd), scale)?;
        let (s, state) = (app.scale(), app.saved_state());
        APP.with(|cell| cell.replace(Some(app)));
        let (work, _) = work_area(hwnd);
        let (w, h) = (px(1440.0, s).min(work.w - 40), px(1000.0, s).min(work.h - 40));
        let (x, y) = (work.x + (work.w - w) / 2, work.y + (work.h - h) / 2);
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_FRAMECHANGED);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
        SetTimer(Some(hwnd), TIMER_CLOCK, 1000, None);
        shell::start(hwnd, dir, state, automated, fresh);
        if automated {
            automation::start(hwnd, started);
        }
        with(|app| app.ready());
        crate::timer::after(0, || {
            with(|app| app.shown());
        });
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if !preprocess(&m) {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
    Ok(())
}

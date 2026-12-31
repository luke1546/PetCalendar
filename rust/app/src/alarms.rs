//! The window that shows reminders while no pet can tell them.
use crate::canvas::{Align, Area, Color, Rect};
use crate::menu::Menu;
use crate::panel::{self, point, pt, small_button, Face, Panel};
use crate::shell;
use crate::theme::*;
use crate::ui::Action;
use petcalendar_core::alarms::Alarm;
use serde_json::{json, Value};
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const ROW: f32 = 86.0;

struct Popup {
    panel: Panel,
    /// Newest first.
    alarms: Vec<Alarm>,
    scroll: Scroll,
}

thread_local! {
    static POPUP: RefCell<Option<Popup>> = const { RefCell::new(None) };
}

fn with<T>(work: impl FnOnce(&mut Popup) -> T) -> Option<T> {
    POPUP.with(|p| p.try_borrow_mut().ok()?.as_mut().map(work))
}

impl Popup {
    /// In the corner of the screen that is in use.
    fn place(&mut self) {
        let front = unsafe { GetForegroundWindow() };
        let area = panel::monitor_area(unsafe { MonitorFromWindow(front, MONITOR_DEFAULTTOPRIMARY) });
        // The scale is that of the screen it goes to.
        self.panel.place(Rect::new(area.right() - 100, area.bottom() - 100, 50, 50));
        self.panel.sync_scale();
        self.size(area);
    }
    fn size(&mut self, area: Rect) {
        let s = self.panel.s;
        let rows = self.alarms.len().clamp(1, 4) as f32;
        let (w, h, gap) = (px(360.0, s), px(62.0 + rows * ROW, s), px(16.0, s));
        self.panel.place(Rect::new(area.right() - w - gap, area.bottom() - h - gap, w, h));
        self.panel.shape(14.0);
    }

    fn paint(&mut self) {
        let (size, s) = (self.panel.size(), self.panel.s);
        let p = |v: f32| px(v, s);
        let list = Rect::ltrb(p(12.0), p(50.0), size.w - p(12.0), size.h - p(12.0));
        self.scroll.place(list, self.alarms.len() as i32 * p(ROW));
        let (scroll, alarms) = (self.scroll, &self.alarms);
        self.panel.paint(&shell::state().settings, |g, size| {
            Panel::paper(g, size, 14.0);
            let title = format!("알림 {}개 · 우클릭해 미루기", alarms.len());
            g.g.label(&title, pt(s, 11.0, 700, &title), Rect::new(p(16.0), p(10.0), size.w - p(62.0), p(32.0)), INK, Align::Left);
            small_button(g, Action::Item("close"), Face::Icon("close"), Rect::new(size.w - p(42.0), p(10.0), p(30.0), p(30.0)));
            g.push(list, -scroll.offset);
            let w = list.w - if scroll.needed() { p(18.0) } else { 0 };
            for (i, a) in alarms.iter().enumerate() {
                let row = Rect::new(list.x, list.y + i as i32 * p(ROW), w, p(ROW));
                let r = Rect::new(row.x + p(2.0), row.y + p(3.0), row.w - p(6.0), row.h - p(7.0));
                let action = Action::Row(i);
                g.boxed(r, 10.0, if g.hover(&action) { Color(0xfff8e9) } else { CARD }, LINE);
                g.g.fill(Area::new(r.x as f32 + 2.0 * s, r.y as f32 + 10.0 * s, 3.0 * s, r.h as f32 - 20.0 * s), 1.5 * s, ORANGE);
                let at = Rect::new(r.x + p(12.0), r.y + p(8.0), r.w - p(22.0), p(24.0));
                g.g.label(&a.title, pt(s, 11.0, 700, &a.title), at, INK, Align::Left);
                let f = pt(s, 10.0, 400, &a.body);
                g.push(Rect::new(at.x, r.y + p(34.0), at.w, r.h - p(36.0)), 0);
                let line = (f.height as f32).min(19.0 * s);
                g.g.paragraph(&a.body, f, Rect::new(at.x, r.y + p(34.0), at.w, 0), line, MUTED, Align::Left);
                g.pop();
                g.hit(action, r);
            }
            g.pop();
            scroll.paint(g.g, s);
        });
    }
}

/// Shows these reminders, or nothing when there are none.
pub fn show(mut alarms: Vec<Alarm>) {
    alarms.sort_by_key(|a| std::cmp::Reverse(a.created_at));
    if alarms.is_empty() {
        return hide();
    }
    if POPUP.with(|p| p.try_borrow().is_ok_and(|p| p.is_none())) {
        let ex = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let panel = Panel::new(w!("PetCalendarAlarms"), "펫 캘린더 · 알림", ex, proc);
        POPUP.with(|p| p.replace(Some(Popup { panel, alarms: Vec::new(), scroll: Scroll::default() })));
    }
    with(|p| {
        let more = alarms.len() > p.alarms.len();
        p.alarms = alarms;
        if more || !p.panel.visible() {
            p.scroll.jump(0);
            p.place();
        } else if let Some(area) = panel::area_of(p.panel.rect()) {
            p.size(area);
        }
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
        let _ = unsafe { SetWindowPos(p.panel.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) };
        p.panel.invalidate();
    });
}

pub fn hide() {
    with(|p| {
        p.alarms.clear();
        let _ = unsafe { ShowWindow(p.panel.hwnd, SW_HIDE) };
    });
}
pub fn stop() {
    let popup = POPUP.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.take()));
    drop(popup);
}
/// The font or its size changed.
pub fn changed() {
    with(|p| p.panel.invalidate());
}

pub fn visible() -> bool {
    with(|p| p.panel.visible()) == Some(true)
}
pub fn window() -> i64 {
    with(|p| p.panel.hwnd.0 as i64).unwrap_or(0)
}

/// Commands of the tests.
pub fn layout() -> Value {
    with(|p| {
        p.paint();
        let r = p.panel.rect();
        let shape = |r: Rect| json!({"x": r.x, "y": r.y, "width": r.w, "height": r.h});
        let close = p.panel.hits.iter().find(|h| h.action == Action::Item("close")).map(|h| shape(h.rect));
        json!({"dpi": (p.panel.s * 96.0) as i32, "width": r.w, "height": r.h, "close": close, "list": shape(p.scroll.area),
            "itemHeight": px(ROW, p.panel.s), "scrollMaximum": p.scroll.max()})
    })
    .unwrap_or_default()
}
pub fn capture(path: &str) -> petcalendar_core::Result<()> {
    with(|p| {
        p.paint();
        p.panel.capture(path)
    })
    .unwrap_or(Ok(()))
}

extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let zero = LRESULT(0);
    let default = || unsafe { DefWindowProcW(hwnd, msg, w, l) };
    let (x, y) = point(l);
    let alarm = |i: usize| with(|p| p.alarms.get(i).cloned()).flatten();
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_PAINT => with(|p| p.paint()).map_or_else(default, |()| zero),
        WM_MOUSEMOVE => {
            let on = with(|p| {
                if p.scroll.grab.is_some() {
                    p.scroll.drag(y, p.panel.s);
                    p.panel.invalidate();
                    return None;
                }
                p.panel.moved(x, y).then(|| p.panel.pointer.hover.clone())
            });
            if let Some(Some(on)) = on {
                panel::tip(match on {
                    Some(Action::Item("close")) => Some("모든 알림 확인하고 닫기".into()),
                    Some(Action::Row(i)) => alarm(i).map(|a| format!("{}\n{}\n우클릭하여 알림 미루기", a.title, a.body)),
                    _ => None,
                });
            }
            zero
        }
        WM_MOUSELEAVE => {
            with(|p| p.panel.left());
            zero
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            with(|p| {
                let s = p.panel.s;
                if p.scroll.track(s).has(x, y) {
                    p.scroll.grab = Some((y, p.scroll.offset));
                } else {
                    p.panel.press(x, y);
                }
            });
            unsafe { SetCapture(hwnd) };
            zero
        }
        WM_LBUTTONUP => {
            let _ = unsafe { ReleaseCapture() };
            let clicked = with(|p| {
                p.scroll.grab = None;
                p.panel.release(x, y)
            });
            match clicked.flatten() {
                Some(Action::Item("close")) => shell::acknowledge(None),
                Some(Action::Row(i)) => {
                    if let Some(a) = alarm(i) {
                        shell::open_alarm(&a);
                    }
                }
                _ => {}
            }
            zero
        }
        WM_RBUTTONUP => {
            if let Some(Some(Action::Row(i))) = with(|p| p.panel.hit(x, y).cloned()) {
                if let Some(a) = alarm(i) {
                    snooze_menu(&a.id).show_at_pointer();
                }
            }
            zero
        }
        WM_MOUSEWHEEL => {
            with(|p| {
                let by = -i32::from((w.0 >> 16) as i16) * px(48.0, p.panel.s) / 120;
                p.scroll.jump(p.scroll.offset + by);
                p.panel.invalidate();
            });
            zero
        }
        WM_SETCURSOR => {
            let hand = with(|p| p.panel.pointer.hover.is_some()) == Some(true);
            unsafe { SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).ok()) };
            LRESULT(1)
        }
        WM_CLOSE => {
            shell::acknowledge(None);
            zero
        }
        _ => default(),
    }
}

pub fn snooze_menu(id: &str) -> Menu {
    let (five, ten) = (id.to_owned(), id.to_owned());
    Menu::new().item("5분 미루기", move || shell::snooze(&five, 5)).item("10분 미루기", move || shell::snooze(&ten, 10))
}

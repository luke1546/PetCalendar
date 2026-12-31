//! A small question in a window of its own, for when the calendar is hidden or not there yet.
use crate::canvas::{Align, Color, Rect};
use crate::edit::{self, Edit};
use crate::panel::{point, primary_area, pt, Panel};
use crate::text::wide;
use crate::theme::*;
use crate::ui::{Action, Painter};
use petcalendar_core::model::Settings;
use std::cell::RefCell;
use std::rc::Rc;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The number of the button that Esc and × press.
pub const CANCEL: usize = 0;

#[derive(Default)]
pub struct Prompt {
    pub title: &'static str,
    pub heading: &'static str,
    pub text: String,
    /// What to start with, and the most letters.
    pub edit: Option<(String, usize)>,
    pub hint: &'static str,
    /// Choices in columns; the first is chosen at first.
    pub rows: Vec<[String; 3]>,
    pub width: f32,
    /// The first cancels; the last is orange.
    pub buttons: Vec<&'static str>,
    /// The button Enter presses.
    pub enter: usize,
}

pub struct Answer {
    pub button: usize,
    pub text: String,
    pub row: usize,
}

struct Open {
    about: Prompt,
    panel: Panel,
    edit: Option<Rc<Edit>>,
    row: usize,
    scroll: Scroll,
    answer: Option<usize>,
    settings: Settings,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

fn with<T>(work: impl FnOnce(&mut Open) -> T) -> Option<T> {
    OPEN.with(|o| o.try_borrow_mut().ok()?.as_mut().map(work))
}

const ROWS: i32 = 8;

fn paint_words(p: &Painter, words: &str, points: f32, weight: i32, color: Color, r: Rect) -> i32 {
    let f = pt(p.s, points, weight, words);
    p.g.paragraph(words, f, r, f.height as f32 * 1.15, color, Align::Left)
}

/// Draws everything and returns the height it takes.
fn contents(p: &mut Painter, size: Rect, about: &Prompt, edit: Option<&Rc<Edit>>, chosen: usize, scroll: &Scroll) -> i32 {
    let s = p.s;
    let (pad, gap) = (px(20.0, s), px(12.0, s));
    let room = Rect::new(pad, 0, size.w - 2 * pad, 0);
    let mut y = pad;
    let heading = if about.heading.is_empty() { about.title } else { about.heading };
    y += paint_words(p, heading, 13.0, 700, INK, Rect { y, w: room.w - px(30.0, s), ..room }) + gap;
    let close = Rect::new(size.w - px(42.0, s), px(12.0, s), px(30.0, s), px(30.0, s));
    crate::panel::small_button(p, Action::Item("close"), crate::panel::Face::Icon("close"), close);
    y += paint_words(p, &about.text, 10.0, 400, HINT, Rect { y, ..room }) + gap;
    if let Some(edit) = edit {
        let f = pt(s, 11.0, 400, "");
        let r = Rect::new(pad, y, room.w, f.height + px(16.0, s));
        p.boxed(r, 8.0, FIELD, if edit.focused() { ORANGE } else { FIELD_LINE });
        p.edit(edit, Rect::new(r.x + px(10.0, s), r.y + px(8.0, s), r.w - px(20.0, s), f.height), f);
        y = r.bottom() + gap;
    }
    if !about.hint.is_empty() {
        y += paint_words(p, about.hint, 9.0, 400, MUTED, Rect { y, ..room }) + gap;
    }
    if !about.rows.is_empty() {
        let area = Rect::new(pad, y, room.w, scroll.area.h);
        p.boxed(area.grown(px(1.0, s)), 8.0, FIELD, LINE);
        p.push(area, -scroll.offset);
        let h = px(30.0, s);
        for (i, row) in about.rows.iter().enumerate() {
            let r = Rect::new(area.x, area.y + i as i32 * h, area.w - px(14.0, s), h);
            let action = Action::Row(i);
            if i == chosen {
                p.fill(r, 6.0, Color(0xffe1b8));
            } else if p.hover(&action) {
                p.fill(r, 6.0, HOVER);
            }
            let f = pt(s, 10.0, 400, &row[0]);
            let cell = Rect::new(r.x + px(10.0, s), r.y, r.w - px(20.0, s), r.h);
            p.g.label(&row[0], f, cell, INK, Align::Left);
            p.g.text(&row[2], f, cell, INK, Align::Right);
            p.g.text(&row[1], f, Rect { w: cell.w - px(110.0, s), ..cell }, INK, Align::Right);
            p.hit(action, r);
        }
        p.pop();
        scroll.paint(p.g, s);
        y = area.bottom() + gap;
    }
    let mut x = size.w - pad;
    let h = px(38.0, s);
    let last = about.buttons.len() - 1;
    for (i, label) in about.buttons.iter().enumerate().rev() {
        let kind = if i == last { ButtonKind::MediumPrimary } else { ButtonKind::Medium };
        let (w, own) = icon_button_size(kind, label, "", s);
        x -= w;
        let action = Action::Control(i);
        let look =
            Look { hover: p.hover(&action), pressed: p.pressed(&action), focused: p.pointer.cues && p.focused(&action), disabled: false };
        let r = Rect::new(x, y, w, own.max(h));
        icon_button(p.g, kind, label, "", r, look, s);
        p.hit(action, r);
        x -= px(10.0, s);
    }
    y + h + pad
}

impl Open {
    fn paint(&mut self) {
        let Open { about, panel, edit, row, scroll, settings, .. } = self;
        panel.paint(settings, |p, size| {
            Panel::paper(p, size, 14.0);
            contents(p, size, about, edit.as_ref(), *row, scroll);
        });
    }

    fn place(&mut self) {
        let Open { about, panel, edit, row, scroll, settings, .. } = self;
        let (s, area) = (panel.s, primary_area());
        let w = px(about.width, s).min(area.w);
        let content = about.rows.len() as i32 * px(30.0, s);
        scroll.place(Rect::new(0, 0, w - px(40.0, s), content.min(ROWS * px(30.0, s))), content);
        panel.place(Rect::new(area.x, area.y, w, px(600.0, s)));
        let mut h = 0;
        panel.draw(settings, |p, size| h = contents(p, size, about, edit.as_ref(), *row, scroll));
        // Now that it is known where the list begins.
        if let Some(first) = panel.hits.iter().find(|h| h.action == Action::Row(0)) {
            scroll.place(Rect { x: first.rect.x, y: first.rect.y, ..scroll.area }, content);
        }
        panel.place(Rect::new(area.x + (area.w - w) / 2, area.y + (area.h - h) / 2, w, h));
        panel.shape(14.0);
    }

    fn press(&mut self, i: usize) {
        self.answer = Some(i);
    }
}
/// Shows the question and waits for the answer. Nothing may be borrowed.
pub fn ask(about: Prompt, settings: &Settings) -> Answer {
    let none = Answer { button: CANCEL, text: String::new(), row: 0 };
    if with(|_| ()).is_some() {
        // Only one at a time.
        return none;
    }
    let ex = WS_EX_TOPMOST | WS_EX_APPWINDOW;
    let panel = Panel::new(w!("PetCalendarPrompt"), about.title, ex, proc);
    let hwnd = panel.hwnd;
    let edit = about.edit.as_ref().map(|(value, most)| {
        let edit = Edit::new(hwnd, false, *most, FIELD, "");
        edit.set_text(value);
        Rc::new(edit)
    });
    let focus = (edit.is_none()).then_some(Action::Control(about.enter));
    let mut open = Open { about, panel, edit: edit.clone(), row: 0, scroll: Scroll::default(), answer: None, settings: settings.clone() };
    open.panel.pointer.focus = focus;
    open.place();
    OPEN.with(|o| o.replace(Some(open)));
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = windows::Win32::Graphics::Gdi::UpdateWindow(hwnd);
    }
    if let Some(edit) = &edit {
        edit.focus(true);
    }
    let mut m = MSG::default();
    while with(|o| o.answer.is_none()) == Some(true) {
        match unsafe { GetMessageW(&mut m, None, 0, 0) }.0 {
            // Closing the app closes this too.
            0 | -1 => {
                unsafe { PostQuitMessage(0) };
                break;
            }
            _ => {}
        }
        if m.message == WM_KEYDOWN && key(m.hwnd, hwnd, VIRTUAL_KEY(m.wParam.0 as u16)) {
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    let open = OPEN.with(|o| o.take());
    let Some(open) = open else { return none };
    Answer { button: open.answer.unwrap_or(CANCEL), text: edit.map(|e| e.text()).unwrap_or_default(), row: open.row }
}

fn key(target: HWND, own: HWND, key: VIRTUAL_KEY) -> bool {
    let ours = target == own || unsafe { IsChild(own, target) }.as_bool();
    if !ours {
        return false;
    }
    with(|o| {
        let typing = target != own;
        let buttons = o.about.buttons.len();
        match key {
            VK_ESCAPE => o.press(CANCEL),
            VK_RETURN => {
                let on = o.panel.pointer.focus.clone().filter(|_| !typing);
                let i = if let Some(Action::Control(i)) = on { i } else { o.about.enter };
                o.press(i);
            }
            VK_SPACE if !typing => {
                if let Some(Action::Control(i)) = o.panel.pointer.focus {
                    o.press(i);
                }
            }
            VK_UP | VK_DOWN if !o.about.rows.is_empty() => {
                let by = if key == VK_UP { -1 } else { 1 };
                o.row = (o.row as i32 + by).clamp(0, o.about.rows.len() as i32 - 1) as usize;
                let (h, at) = (px(30.0, o.panel.s), o.row as i32);
                o.scroll.jump(o.scroll.offset.clamp((at + 1) * h - o.scroll.area.h, at * h));
            }
            VK_TAB => {
                let back = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
                let stops = buttons + usize::from(o.edit.is_some());
                let now = match o.panel.pointer.focus {
                    Some(Action::Control(i)) if !typing => i,
                    _ => buttons,
                };
                let next = (now + if back { stops - 1 } else { 1 }) % stops;
                o.panel.pointer.cues = true;
                if let Some(edit) = o.edit.as_ref().filter(|_| next == buttons) {
                    o.panel.pointer.focus = None;
                    edit.focus(true);
                } else {
                    o.panel.pointer.focus = Some(Action::Control(next));
                    let _ = unsafe { SetFocus(Some(own)) };
                }
            }
            _ => return false,
        }
        o.panel.invalidate();
        true
    }) == Some(true)
}

extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let zero = LRESULT(0);
    let default = || unsafe { DefWindowProcW(hwnd, msg, w, l) };
    let (x, y) = point(l);
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => with(|o| o.paint()).map_or_else(default, |()| zero),
        WM_CTLCOLOREDIT => edit::colors(HWND(l.0 as _), HDC(w.0 as _)).unwrap_or_else(default),
        WM_COMMAND => {
            with(|o| o.panel.invalidate());
            zero
        }
        WM_NCHITTEST => {
            let drag = with(|o| {
                let r = o.panel.rect();
                y - r.y < px(44.0, o.panel.s) && o.panel.hit(x - r.x, y - r.y).is_none()
            });
            LRESULT(if drag == Some(true) { HTCAPTION } else { HTCLIENT } as isize)
        }
        WM_MOUSEMOVE => {
            with(|o| {
                if o.scroll.grab.is_some() {
                    o.scroll.drag(y, o.panel.s);
                    o.panel.invalidate();
                } else {
                    o.panel.moved(x, y);
                }
            });
            zero
        }
        WM_MOUSELEAVE => {
            with(|o| o.panel.left());
            zero
        }
        WM_LBUTTONDOWN => {
            with(|o| {
                if o.scroll.track(o.panel.s).has(x, y) {
                    o.scroll.grab = Some((y, o.scroll.offset));
                } else if let Some(Action::Row(i)) = o.panel.press(x, y) {
                    o.row = i;
                }
            });
            unsafe { SetCapture(hwnd) };
            zero
        }
        WM_LBUTTONDBLCLK => {
            // A second click on a row takes it.
            with(|o| {
                if let Some(Action::Row(_)) = o.panel.press(x, y) {
                    o.press(o.about.enter);
                }
            });
            zero
        }
        WM_LBUTTONUP => {
            let _ = unsafe { ReleaseCapture() };
            with(|o| {
                o.scroll.grab = None;
                match o.panel.release(x, y) {
                    Some(Action::Control(i)) => o.press(i),
                    Some(Action::Item(_)) => o.press(CANCEL),
                    _ => {}
                }
            });
            zero
        }
        WM_MOUSEWHEEL => {
            with(|o| {
                let by = -i32::from((w.0 >> 16) as i16) * px(60.0, o.panel.s) / 120;
                o.scroll.jump(o.scroll.offset + by);
                o.panel.invalidate();
            });
            zero
        }
        WM_CLOSE => {
            with(|o| o.press(CANCEL));
            zero
        }
        _ => default(),
    }
}

/// A question Windows asks, on top of a prompt.
pub fn confirm(words: &str, title: &str) -> bool {
    let (words, title) = (wide(words), wide(title));
    let (words, title) = (windows::core::PCWSTR(words.as_ptr()), windows::core::PCWSTR(title.as_ptr()));
    unsafe { MessageBoxW(None, words, title, MB_YESNO | MB_ICONQUESTION | MB_TOPMOST) == IDYES }
}

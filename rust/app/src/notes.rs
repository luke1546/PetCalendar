//! Sticky notes on the desktop, kept in sticky-notes.json.
use crate::canvas::{Align, Area, Color, Rect, BLACK};
use crate::edit::{self, Edit};
use crate::host;
use crate::menu::Menu;
use crate::panel::{self, point, pt, resize_edge, Panel};
use crate::shell;
use crate::theme::*;
use crate::timer::Timer;
use crate::ui::{Action, Painter};
use petcalendar_core::store::{new_id, preserve, to_json, write_atomic};
use petcalendar_core::{AppError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

const TITLE: &str = "스티커 메모";
const MIN: (i32, i32) = (150, 120);
/// Name, paper and title bar.
const COLORS: [(&str, u32, u32); 4] =
    [("yellow", 0xfff2a8, 0xffe680), ("pink", 0xffd9e2, 0xffc4d2), ("green", 0xdcf2cf, 0xc7e8b6), ("blue", 0xd8ecfb, 0xc2e0f7)];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub id: String,
    #[serde(deserialize_with = "or_empty")]
    pub text: String,
    #[serde(deserialize_with = "or_empty")]
    pub color: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub closed: bool,
}

fn or_empty<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}

impl Default for Note {
    fn default() -> Self {
        Note { id: String::new(), text: String::new(), color: "yellow".into(), x: -1, y: -1, width: 240, height: 220, closed: false }
    }
}

struct Window {
    id: String,
    panel: Panel,
    edit: Rc<Edit>,
    /// The scroll bar was grabbed here.
    grab: Option<(i32, i32)>,
}

struct Notes {
    path: PathBuf,
    /// The newest text while the file itself cannot be written.
    pending: PathBuf,
    notes: Vec<Note>,
    windows: Vec<Window>,
    save: Option<Timer>,
    retry: Option<Timer>,
    delay: u32,
    unsaved: bool,
}

thread_local! {
    static NOTES: RefCell<Option<Notes>> = const { RefCell::new(None) };
}

fn with<T>(work: impl FnOnce(&mut Notes) -> T) -> Option<T> {
    NOTES.with(|n| n.try_borrow_mut().ok()?.as_mut().map(work))
}
fn with_window<T>(hwnd: HWND, work: impl FnOnce(&mut Notes, usize) -> T) -> Option<T> {
    with(|n| {
        let i = n.windows.iter().position(|w| w.panel.hwnd == hwnd)?;
        Some(work(n, i))
    })
    .flatten()
}

fn color(name: &str) -> usize {
    COLORS.iter().position(|c| c.0 == name).unwrap_or(0)
}

fn parse(text: &str) -> std::result::Result<Vec<Note>, serde_json::Error> {
    let notes: Option<Vec<Option<Note>>> = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
    Ok(notes.unwrap_or_default().into_iter().flatten().filter(|n| !n.id.is_empty()).collect())
}

/// A place on one of the screens: where it was if that still exists.
fn fit(saved: Rect, area: Rect) -> Rect {
    let (w, h) = (saved.w.max(MIN.0).min(area.w), saved.h.max(MIN.1).min(area.h));
    Rect::new(saved.x.clamp(area.x, area.right() - w), saved.y.clamp(area.y, area.bottom() - h), w, h)
}

fn preview(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("(빈 메모)");
    let mut short: String = line.chars().take(22).collect();
    if short.len() < line.len() {
        short.push('…');
    }
    short
}

/// Takes the marks of a list away: `- `, `• `, `1. `, `[ ] `.
fn strip_marks(line: &str) -> String {
    let mut rest = line.trim();
    loop {
        let digits = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let next = if let Some(r) = rest.strip_prefix(['-', '*', '•', '·', '▪', '◦', '✓', '✔', '☐', '☑']) {
            r
        } else if let Some(r) = digits.strip_prefix(['.', ')']).filter(|_| digits.len() < rest.len()) {
            r
        } else if let Some(r) = ["[ ]", "[x]", "[X]", "[]"].iter().find_map(|m| rest.strip_prefix(m)) {
            r
        } else {
            break;
        };
        rest = next.trim_start();
    }
    petcalendar_core::rules::cut(rest.trim(), 200).to_owned()
}

impl Notes {
    fn write(&self) -> bool {
        let text = to_json(&self.notes);
        match write_atomic(&self.path, &text, None) {
            Ok(()) => {
                let _ = std::fs::remove_file(&self.pending);
                true
            }
            Err(e) => {
                shell::log(&format!("sticky-notes.json: {e}"));
                if let Err(e) = write_atomic(&self.pending, &text, None) {
                    shell::log(&format!("sticky-notes.pending.json: {e}"));
                }
                false
            }
        }
    }

    /// A failed save is tried again by itself, and shown on the notes until it works.
    fn save(&mut self) {
        self.save = None;
        let saved = self.write();
        if saved {
            self.retry = None;
            self.delay = 1000;
        } else {
            self.retry = Some(Timer::once(self.delay, || {
                with(|n| n.save());
            }));
            self.delay = (self.delay * 2).min(30_000);
        }
        if self.unsaved == saved {
            self.unsaved = !saved;
            self.windows.iter().for_each(|w| w.panel.invalidate());
        }
    }
    fn save_soon(&mut self) {
        self.save = Some(Timer::once(500, || {
            with(|n| n.save());
        }));
    }

    fn note(&mut self, i: usize) -> Option<&mut Note> {
        let id = &self.windows[i].id;
        self.notes.iter_mut().find(|n| n.id == *id)
    }

    fn open(&mut self, id: &str) {
        let Some(note) = self.notes.iter_mut().find(|n| n.id == id) else { return };
        note.closed = false;
        let saved = Rect::new(note.x, note.y, note.width, note.height);
        let r = fit(saved, panel::area_of(saved).unwrap_or_else(panel::primary_area));
        (note.x, note.y, note.width, note.height) = (r.x, r.y, r.w, r.h);
        let mut panel = Panel::new(w!("PetCalendarNote"), "펫 캘린더 · 스티커 메모", WS_EX_TOOLWINDOW, proc);
        panel.place(r);
        panel.sync_scale();
        let back = Color(COLORS[color(&note.color)].1);
        let edit = Edit::new(panel.hwnd, true, 100_000, back, "");
        edit.set_text(&note.text);
        edit.own_menu();
        let _ = unsafe { ShowWindow(panel.hwnd, SW_SHOWNOACTIVATE) };
        panel.invalidate();
        self.windows.push(Window { id: id.into(), panel, edit: Rc::new(edit), grab: None });
        if r != saved {
            self.save();
        }
    }

    /// Puts the caret at the end of a note, bringing it to the front.
    fn focus(&self, id: &str) {
        let Some(w) = self.windows.iter().find(|w| w.id == id) else { return };
        let _ = unsafe { SetForegroundWindow(w.panel.hwnd) };
        // The box can take the keyboard once it is on screen.
        let hwnd = w.panel.hwnd;
        host::run_soon(move || {
            let _ = unsafe { windows::Win32::Graphics::Gdi::UpdateWindow(hwnd) };
            if let Some(edit) = with_window(hwnd, |n, i| n.windows[i].edit.clone()) {
                edit.focus(false);
                let end = unsafe { GetWindowTextLengthW(edit.hwnd) };
                edit.send(EM_SETSEL, end as usize, end as isize);
            }
        });
    }

    fn create(&mut self, beside: Option<Rect>) {
        let area = beside.and_then(panel::area_of).unwrap_or_else(panel::primary_area);
        let s = beside
            .and_then(|_| self.windows.first().map(|w| w.panel.s))
            .unwrap_or_else(|| unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() } as f32 / 96.0);
        let (w, h, gap) = (px(240.0, s), px(220.0, s), px(14.0, s));
        let step = px(26.0, s) * (self.windows.len() % 6) as i32;
        let (x, y) = match beside {
            Some(b) => {
                let mut x = b.x - gap - w - step;
                if x < area.x {
                    x = b.right() + gap + step;
                }
                if x + w > area.right() {
                    x = area.x.max(b.x + step);
                }
                (x, b.y + step)
            }
            None => (area.x + (area.w - w) / 2 + step, area.y + (area.h - h) / 2 + step),
        };
        let r = fit(Rect::new(x, y, w, h), area);
        let id = new_id().replace('-', "");
        self.notes.push(Note { id: id.clone(), x: r.x, y: r.y, width: r.w, height: r.h, ..Note::default() });
        self.save();
        self.open(&id);
        self.focus(&id);
    }

    fn reopen(&mut self, id: &str) {
        if !self.windows.iter().any(|w| w.id == id) {
            self.open(id);
        }
        self.save();
        self.focus(id);
    }

    /// What the window says goes into its note.
    fn remember(&mut self, i: usize) {
        let (text, r) = (self.windows[i].edit.text(), self.windows[i].panel.rect());
        if let Some(n) = self.note(i) {
            n.text = text.replace('\n', "\r\n");
            (n.x, n.y, n.width, n.height) = (r.x, r.y, r.w, r.h);
            self.save_soon();
        }
    }
}

impl Window {
    /// The box with the text, and the bar beside it when it scrolls.
    fn places(&self) -> (Rect, Rect) {
        let (size, s) = (self.panel.size(), self.panel.s);
        let (pad, top) = (px(12.0, s), px(36.0, s));
        let bar = Rect::new(size.w - px(16.0, s), top, px(12.0, s), (size.h - top - pad).max(1));
        let (lines, shown, _) = self.lines();
        let w = size.w - 2 * pad - if lines > shown { px(12.0, s) } else { 0 };
        (Rect::new(pad, top, w.max(1), bar.h), bar)
    }
    /// Lines of text, lines that fit, and the first one shown.
    fn lines(&self) -> (i32, i32, i32) {
        let height = self.font().height.max(1);
        let size = self.panel.size();
        let shown = (size.h - px(48.0, self.panel.s)) / height;
        (self.edit.send(EM_GETLINECOUNT, 0, 0) as i32, shown.max(1), self.edit.send(EM_GETFIRSTVISIBLELINE, 0, 0) as i32)
    }
    fn font(&self) -> crate::text::Font {
        pt(self.panel.s, 11.0, 400, "")
    }
    fn thumb(&self) -> Option<Area> {
        let (lines, shown, first) = self.lines();
        let bar = self.places().1;
        (lines > shown).then(|| {
            let h = (bar.h as f32 * shown as f32 / lines as f32).max(24.0 * self.panel.s);
            let y = (bar.h as f32 - h) * first as f32 / (lines - shown) as f32;
            Area::new(bar.x as f32 + 3.0 * self.panel.s, bar.y as f32 + y, 6.0 * self.panel.s, h)
        })
    }
    fn scroll_to(&self, line: i32) {
        let (lines, shown, first) = self.lines();
        self.edit.send(EM_LINESCROLL, 0, (line.clamp(0, (lines - shown).max(0)) - first) as isize);
        self.panel.invalidate();
    }

    fn paint(&mut self, color: usize, unsaved: bool) {
        let (text, thumb, edit, font) = (self.places().0, self.thumb(), self.edit.clone(), self.font());
        self.panel.paint(&shell::state().settings, |p, size| {
            let s = p.s;
            let paper = Color(COLORS[color].1);
            let bar = Rect::new(0, 0, size.w, px(30.0, s));
            let shade = Color(COLORS[color].2);
            p.g.rect(size, paper.mix(BLACK, 0.235));
            p.g.rect(size.grown(-1), paper);
            p.g.rect(Rect::new(1, 1, size.w - 2, bar.h - 1), shade);
            let (b, gap) = (px(22.0, s), px(4.0, s));
            let mut x = size.w - px(8.0, s);
            for name in ["close", "delete", "color", "add"] {
                x -= b;
                button(p, name, Rect::new(x, (bar.h - b) / 2, b, b), shade, Color(COLORS[(color + 1) % 4].1));
                x -= gap;
            }
            if unsaved {
                let words = "저장 안 됨 · 자동 재시도 중";
                let at = Rect::ltrb(px(12.0, s), 0, x - px(2.0, s), bar.h);
                p.g.label(words, pt(s, 9.0, 400, words), at, Color(0xaa0000).mix(shade, 0.25), Align::Left);
            }
            let fold = 14.0 * s;
            let corner = Area::new(size.w as f32 - fold, size.h as f32 - fold, fold, fold);
            p.g.shape("M14 0L14 14L0 14Z", corner, 14.0, 0.0, paper.mix(BLACK, 0.12));
            if let Some(thumb) = thumb {
                p.g.fill(thumb, 3.0 * s, paper.mix(BLACK, 0.28));
            }
            p.edit(&edit, text, font);
        });
    }
}

fn button(p: &mut Painter, name: &'static str, r: Rect, back: Color, next: Color) {
    let (s, action) = (p.s, Action::Item(name));
    let shade = if p.hover(&action) { back.mix(BLACK, 0.157) } else { back };
    if p.hover(&action) {
        p.g.ellipse(r.f(), shade);
    }
    let ink = shade.mix(BLACK, 0.63);
    let inner = r.f().grown(-5.0 * s);
    match name {
        "color" => {
            p.g.ellipse(inner, shade.mix(BLACK, 0.47));
            p.g.ellipse(inner.grown(-1.2 * s), next);
        }
        "delete" => p.g.icon("trash", inner, ink, 2.4),
        "close" => p.g.icon("close", inner.grown(-0.5 * s), ink, 3.0),
        _ => p.g.icon("plus", inner.grown(-0.5 * s), ink, 3.0),
    }
    p.hit(action, r);
}

// ---- From outside ----
pub fn start(dir: &Path) {
    let (path, pending) = (dir.join("sticky-notes.json"), dir.join("sticky-notes.pending.json"));
    let mut notes = Vec::new();
    if let Ok(text) = std::fs::read_to_string(&path) {
        notes = parse(&text).unwrap_or_else(|e| {
            shell::log(&format!("sticky-notes.json: {e}"));
            shell::preserved(TITLE, preserve(&path));
            Vec::new()
        });
    }
    // Written when the file itself could not be; older than that file it is out of date.
    let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let mut recovered = false;
    if pending.exists() && time(&pending) > time(&path) {
        match std::fs::read_to_string(&pending).map_err(|e| e.to_string()).and_then(|t| parse(&t).map_err(|e| e.to_string())) {
            Ok(newer) => (notes, recovered) = (newer, true),
            Err(e) => {
                shell::log(&format!("sticky-notes.pending.json: {e}"));
                shell::preserved("스티커 메모 임시 저장본", preserve(&pending));
            }
        }
    }
    let new = Notes { path, pending, notes, windows: Vec::new(), save: None, retry: None, delay: 1000, unsaved: false };
    NOTES.with(|n| n.replace(Some(new)));
    with(|n| {
        if recovered {
            n.save();
        }
        open_all(n);
    });
}

fn open_all(n: &mut Notes) {
    let open: Vec<String> = n.notes.iter().filter(|n| !n.closed).map(|n| n.id.clone()).collect();
    open.iter().for_each(|id| n.open(id));
}

pub fn stop() {
    let notes = NOTES.with(|n| n.try_borrow_mut().ok().and_then(|mut n| n.take()));
    if let Some(mut notes) = notes {
        (notes.save, notes.retry) = (None, None);
        for tries in 0..4 {
            if tries > 0 {
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            if notes.write() {
                break;
            }
        }
    }
}

/// The font or its size changed.
pub fn changed() {
    with(|n| n.windows.iter().for_each(|w| w.panel.invalidate()));
}

/// A new note beside a window, or a menu with the closed ones.
pub fn request(beside: Option<Rect>) {
    let new = move || {
        with(|n| n.create(beside));
    };
    let closed: Vec<(String, String)> =
        with(|n| n.notes.iter().rev().filter(|n| n.closed).map(|n| (n.id.clone(), preview(&n.text))).collect()).unwrap_or_default();
    if closed.is_empty() {
        return new();
    }
    let mut menu = Menu::new().item("+ 새 메모", new).line();
    for (id, words) in closed.iter().take(12) {
        let id = id.clone();
        menu = menu.item(words, move || {
            with(|n| n.reopen(&id));
        });
    }
    if closed.len() > 1 {
        menu = menu.item("닫은 메모 모두 열기", move || {
            with(|n| closed.iter().for_each(|(id, _)| n.reopen(id)));
        });
    }
    menu.show_at_pointer();
}

pub fn backup() -> Vec<Note> {
    with(|n| n.notes.clone()).unwrap_or_default()
}

pub fn check_backup(value: &Value) -> Result<Vec<Note>> {
    let bad = || AppError::new(400, "백업의 스티커 메모를 확인해 주세요.");
    let mut notes = parse(&value.to_string()).map_err(|_| bad())?;
    if notes.len() > 500 || notes.iter().any(|n| petcalendar_core::rules::units(&n.text) > 100_000) {
        return Err(AppError::new(400, "백업의 스티커 메모가 너무 커요."));
    }
    let mut ids = HashSet::new();
    if !notes.iter().all(|n| ids.insert(n.id.clone())) {
        return Err(bad());
    }
    for n in &mut notes {
        n.color = COLORS[color(&n.color)].0.into();
    }
    Ok(notes)
}

/// Writes other notes and shows them. Nothing changes when they cannot be written.
pub fn replace(notes: Vec<Note>) -> Result<()> {
    with(|n| {
        write_atomic(&n.path, &to_json(&notes), None).map_err(|e| AppError::new(500, format!("스티커 메모를 저장하지 못했습니다. {e}")))?;
        let _ = std::fs::remove_file(&n.pending);
        (n.save, n.retry, n.delay, n.unsaved) = (None, None, 1000, false);
        n.windows.clear();
        n.notes = notes;
        open_all(n);
        Ok(())
    })
    .unwrap_or_else(|| Err(AppError::new(503, "잠시 후 다시 시도해 주세요.")))
}

/// Commands of the tests.
pub fn command(request: &Value) -> Value {
    let at = request["index"].as_u64().unwrap_or(0) as usize;
    let hwnd = with(|n| n.windows.get(at).map(|w| w.panel.hwnd)).flatten();
    match (request["command"].as_str(), hwnd) {
        (Some("create"), _) => {
            with(|n| n.create(crate::widget::settings().enabled.then(crate::widget::place).flatten()));
        }
        (Some("text"), Some(hwnd)) => {
            if let Some(edit) = with_window(hwnd, |n, i| n.windows[i].edit.clone()) {
                edit.set_text(request["text"].as_str().unwrap_or(""));
                // Windows does not tell about texts it is given, only about typing.
                unsafe { SendMessageW(hwnd, WM_COMMAND, Some(WPARAM((EN_CHANGE as usize) << 16)), Some(LPARAM(edit.hwnd.0 as isize))) };
            }
        }
        (Some("click"), Some(hwnd)) => {
            let name = ["add", "color", "delete", "close"].into_iter().find(|n| request["name"] == *n);
            if let Some(name) = name {
                click(hwnd, name);
            }
        }
        (Some("send"), Some(hwnd)) => {
            let line = with_window(hwnd, |n, i| line_of(&n.windows[i].edit)).flatten();
            if let Some(line) = line {
                if request["to"] == "task" {
                    to_task(line)
                } else {
                    to_event(line)
                }
            }
        }
        (Some("capture"), Some(hwnd)) => {
            let _ = unsafe { windows::Win32::Graphics::Gdi::UpdateWindow(hwnd) };
            with_window(hwnd, |n, i| n.windows[i].panel.capture(request["path"].as_str().unwrap_or("")).is_ok());
        }
        _ => {}
    }
    let open = |n: &Notes| {
        n.windows
            .iter()
            .map(|w| {
                let r = w.panel.rect();
                json!({"id": w.id, "window": w.panel.hwnd.0 as i64, "x": r.x, "y": r.y, "width": r.w, "height": r.h})
            })
            .collect::<Vec<_>>()
    };
    with(|n| json!({"notes": n.notes, "windows": open(n), "unsaved": n.unsaved})).unwrap_or_default()
}

// ---- What its parts do ----
fn click(hwnd: HWND, name: &str) {
    match name {
        "add" => {
            with_window(hwnd, |n, i| n.create(Some(n.windows[i].panel.rect())));
        }
        "color" => {
            with_window(hwnd, |n, i| {
                let Some(note) = n.note(i) else { return };
                let next = (color(&note.color) + 1) % 4;
                note.color = COLORS[next].0.into();
                n.windows[i].edit.set_back(Color(COLORS[next].1));
                n.windows[i].panel.invalidate();
                n.save_soon();
            });
        }
        "delete" => {
            let empty = with_window(hwnd, |n, i| n.windows[i].edit.text().trim().is_empty());
            let question = "이 메모를 삭제할까요?\n삭제한 메모는 되돌릴 수 없어요.";
            let yes = empty == Some(true) || {
                let (text, title) = (crate::text::wide(question), crate::text::wide(TITLE));
                let (text, title) = (windows::core::PCWSTR(text.as_ptr()), windows::core::PCWSTR(title.as_ptr()));
                unsafe { MessageBoxW(Some(hwnd), text, title, MB_YESNO | MB_ICONQUESTION) == IDYES }
            };
            if yes {
                close(hwnd, false);
            }
        }
        "close" => close(hwnd, true),
        _ => {}
    }
}

/// Closing keeps a note unless it is empty.
fn close(hwnd: HWND, keep: bool) {
    let window = with_window(hwnd, |n, i| {
        n.remember(i);
        let window = n.windows.remove(i);
        let empty = |t: &str| t.trim().is_empty();
        if let Some(at) = n.notes.iter().position(|note| note.id == window.id) {
            if keep && !empty(&n.notes[at].text) {
                n.notes[at].closed = true;
            } else {
                n.notes.remove(at);
            }
        }
        n.save();
        window
    });
    drop(window);
}

/// The first line of the selection, or the line with the caret, without the marks of a list.
fn line_of(edit: &Edit) -> Option<String> {
    let units: Vec<u16> = edit.text().replace('\n', "\r\n").encode_utf16().collect();
    let (from, to) = edit.selection();
    let (from, to) = (from.min(units.len()), to.min(units.len()));
    let line = if from < to {
        let chosen = String::from_utf16_lossy(&units[from..to]);
        chosen.lines().map(str::trim).find(|l| !l.is_empty())?.to_owned()
    } else {
        let end = |u: &u16| matches!(*u, 10 | 13);
        let start = units[..from].iter().rposition(end).map_or(0, |i| i + 1);
        let stop = units[from..].iter().position(end).map_or(units.len(), |i| i + from);
        String::from_utf16_lossy(&units[start..stop])
    };
    Some(strip_marks(&line)).filter(|l| !l.is_empty())
}

fn to_event(line: String) {
    host::run_soon(move || {
        host::show();
        host::send(move |app| app.new_event_from_text(&line));
    });
}
fn to_task(line: String) {
    host::send(move |app| {
        app.add_task_text(&line, |app, saved| {
            app.later(move || panel::flash(if saved { "할 일에 넣었어요 ✓" } else { "할 일에 넣지 못했어요" }));
        });
    });
}

fn context_menu(hwnd: HWND, at: (i32, i32)) {
    let Some(edit) = with_window(hwnd, |n, i| n.windows[i].edit.clone()) else { return };
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(edit.hwnd, &mut r) };
    let keyboard = at == (-1, -1);
    let (from, to) = edit.selection();
    if !keyboard {
        let local = ((at.1 - r.top) as u16 as isize) << 16 | (at.0 - r.left) as u16 as isize;
        let pointed = edit.send(EM_CHARFROMPOS, 0, local) as usize & 0xffff;
        let whole = to - from >= unsafe { GetWindowTextLengthW(edit.hwnd) } as usize;
        // A selection around the click stays; the whole text, selected when the note opened, is not one.
        if from == to || whole || pointed < from || pointed > to {
            edit.send(EM_SETSEL, pointed, pointed as isize);
        }
    }
    let (from, to) = edit.selection();
    let (chosen, line) = (from < to, line_of(&edit));
    let words = if chosen {
        ("선택한 글로 일정 만들기", "선택한 글을 할 일로 보내기")
    } else {
        ("이 줄로 일정 만들기", "이 줄을 할 일로 보내기")
    };
    let has = line.is_some();
    let (a, b) = (line.clone().unwrap_or_default(), line.unwrap_or_default());
    let send = |message: u32, w: usize, l: isize| {
        let edit = edit.clone();
        move || {
            edit.send(message, w, l);
        }
    };
    let text = unsafe { windows::Win32::System::DataExchange::IsClipboardFormatAvailable(13) }.is_ok();
    Menu::new()
        .choice(words.0, false, has, move || to_event(a))
        .choice(words.1, false, has, move || to_task(b))
        .line()
        .choice("잘라내기\tCtrl+X", false, chosen, send(WM_CUT, 0, 0))
        .choice("복사\tCtrl+C", false, chosen, send(WM_COPY, 0, 0))
        .choice("붙여넣기\tCtrl+V", false, text, send(WM_PASTE, 0, 0))
        .item("모두 선택\tCtrl+A", send(EM_SETSEL, 0, -1))
        .show(Some(hwnd), if keyboard { (r.left, r.top) } else { at }, false);
}

extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let zero = LRESULT(0);
    let default = || unsafe { DefWindowProcW(hwnd, msg, w, l) };
    let (x, y) = point(l);
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let painted = with_window(hwnd, |n, i| {
                let (unsaved, color) = (n.unsaved, n.note(i).map_or(0, |n| color(&n.color)));
                n.windows[i].paint(color, unsaved);
            });
            painted.map_or_else(default, |()| zero)
        }
        WM_CTLCOLOREDIT => edit::colors(HWND(l.0 as _), HDC(w.0 as _)).unwrap_or_else(default),
        WM_COMMAND => {
            let code = (w.0 >> 16) as u32;
            with_window(hwnd, |n, i| {
                if code == EN_CHANGE {
                    n.remember(i);
                }
                if matches!(code, EN_CHANGE | EN_VSCROLL) {
                    n.windows[i].panel.invalidate();
                }
            });
            zero
        }
        WM_CONTEXTMENU => {
            context_menu(hwnd, (x, y));
            zero
        }
        WM_NCHITTEST => {
            let hit = with_window(hwnd, |n, i| {
                let (r, s) = (n.windows[i].panel.rect(), n.windows[i].panel.s);
                let at = (x - r.x, y - r.y);
                let free = at.1 < px(30.0, s) && n.windows[i].panel.hit(at.0, at.1).is_none();
                resize_edge(r, at.0, at.1, px(6.0, s).max(5)).unwrap_or(if free { HTCAPTION } else { HTCLIENT })
            });
            LRESULT(hit.unwrap_or(HTCLIENT) as isize)
        }
        WM_GETMINMAXINFO => {
            unsafe { &mut *(l.0 as *mut MINMAXINFO) }.ptMinTrackSize = POINT { x: MIN.0, y: MIN.1 };
            zero
        }
        WM_MOVE | WM_SIZE => {
            with_window(hwnd, |n, i| {
                n.remember(i);
                n.windows[i].panel.invalidate();
            });
            zero
        }
        WM_DPICHANGED => {
            let r = unsafe { *(l.0 as *const RECT) };
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = unsafe { SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags) };
            zero
        }
        WM_MOUSEMOVE => {
            let tip = with_window(hwnd, |n, i| {
                let win = &mut n.windows[i];
                if let Some((from, first)) = win.grab {
                    let (lines, shown, _) = win.lines();
                    let room = win.places().1.h as f32 - win.thumb().map_or(0.0, |t| t.h);
                    win.scroll_to(first + ((y - from) as f32 / room.max(1.0) * (lines - shown) as f32).round() as i32);
                    return None;
                }
                win.panel.moved(x, y).then(|| win.panel.pointer.hover.clone())
            });
            if let Some(Some(on)) = tip {
                let words = match on {
                    Some(Action::Item("add")) => Some("새 메모"),
                    Some(Action::Item("color")) => Some("색 바꾸기"),
                    Some(Action::Item("delete")) => Some("메모 삭제"),
                    Some(Action::Item("close")) => Some("닫기 (내용은 남아 있어요. 위젯 +에서 다시 열기)"),
                    _ => None,
                };
                panel::tip(words.map(Into::into));
            }
            zero
        }
        WM_MOUSELEAVE => {
            with_window(hwnd, |n, i| n.windows[i].panel.left());
            zero
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let held = with_window(hwnd, |n, i| {
                let win = &mut n.windows[i];
                if let Some(thumb) = win.thumb().filter(|_| win.places().1.has(x, y)) {
                    let (_, shown, first) = win.lines();
                    if (y as f32) < thumb.y {
                        win.scroll_to(first - shown);
                    } else if y as f32 > thumb.y + thumb.h {
                        win.scroll_to(first + shown);
                    } else {
                        win.grab = Some((y, first));
                    }
                } else {
                    win.panel.press(x, y);
                }
            });
            if held.is_some() {
                unsafe { SetCapture(hwnd) };
            }
            zero
        }
        WM_LBUTTONUP => {
            let _ = unsafe { ReleaseCapture() };
            let clicked = with_window(hwnd, |n, i| {
                n.windows[i].grab = None;
                n.windows[i].panel.release(x, y)
            });
            if let Some(Some(Action::Item(name))) = clicked {
                click(hwnd, name);
            }
            zero
        }
        WM_SETFOCUS => {
            if let Some(edit) = with_window(hwnd, |n, i| n.windows[i].edit.clone()) {
                edit.focus(false);
            }
            zero
        }
        WM_CLOSE => {
            close(hwnd, true);
            zero
        }
        _ => default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_marks_are_left_out() {
        let lines = [("- [ ] 우유 사기", "우유 사기"), ("1. 회의", "회의"), ("  • ✓ 끝", "끝"), ("2026 계획", "2026 계획"), ("--", "")];
        assert!(lines.iter().all(|(from, to)| strip_marks(from) == *to));
    }

    #[test]
    fn notes_come_back_onto_the_screen() {
        let area = Rect::new(0, 0, 1000, 800);
        assert_eq!(fit(Rect::new(-500, 900, 240, 220), area), Rect::new(0, 580, 240, 220));
        assert_eq!(fit(Rect::new(10, 10, 20, 20), area), Rect::new(10, 10, 150, 120));
    }

    #[test]
    fn files_and_backups_are_checked() {
        let notes = parse(r#"[null,{"id":"a","text":null,"color":"red"},{"text":"no id"}]"#).unwrap();
        assert_eq!((notes.len(), notes[0].width), (1, 240));
        assert_eq!(check_backup(&json!([{"id": "a", "color": "red"}])).unwrap()[0].color, "yellow");
        assert!(check_backup(&json!([{"id": "a"}, {"id": "a"}])).is_err());
        assert!(check_backup(&json!([{"id": "a", "text": "x".repeat(100_001)}])).is_err());
        assert_eq!(preview("\n  장보기 목록\n우유"), "장보기 목록");
        assert_eq!(preview(&"가".repeat(30)).chars().count(), 23);
    }
}

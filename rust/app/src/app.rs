//! The calendar window's behaviour: what clicks and keys do, saving, dialogs and messages.
//! `host` feeds it window messages.
mod data;
mod screens;

pub use screens::Goto;

use crate::canvas::{Align, Canvas, Color, Rect};
use crate::dialog::{Answer, Control, Dialog, EventMode, Kind, CLOSE};
use crate::edit::Edit;
use crate::fields::{FieldKey, Owner, Pick, Popup};
use crate::pages::Page;
use crate::text;
use crate::theme::*;
use crate::toast::{Link, Toast, Tone, Undo};
use crate::ui::*;
use crate::view::{clock, snap, Dragged, Target, View, MARGIN, PAGE_DAY, PAGE_SEARCH, PAGE_TASKS, WEEK};
use petcalendar_core::calendar::{self, Filter};
use petcalendar_core::changes::{self, exclude, find_event, unpin};
use petcalendar_core::date::Day;
use petcalendar_core::history::History;
use petcalendar_core::model::{Category, Event, State, Task};
use petcalendar_core::prefs::Prefs;
use petcalendar_core::rules::{self, done};
use petcalendar_core::store::{new_id, Store};
use petcalendar_core::zone::{self, epoch_ms, iso_utc};
use petcalendar_core::{AppError, Result};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// A save finished; the parameter owns the `Saved`.
pub const WM_SAVED: u32 = WM_APP + 1;

pub const TIMER_CLOCK: usize = 1;
pub const TIMER_GLIDE: usize = 2;
pub const TIMER_SEARCH: usize = 3;
pub const TIMER_DRAFT: usize = 4;
pub const TIMER_TIP: usize = 5;
const TIMER_HINT: usize = 6;
const TIMER_BACKUP: usize = 7;
/// Messages close themselves: this plus their number.
const TIMER_TOAST: usize = 1000;

/// Things that must wait until the app is no longer borrowed, because they send messages back.
pub enum After {
    Show(SHOW_WINDOW_CMD),
    /// Anything that opens windows or menus of its own.
    Run(Box<dyn FnOnce()>),
    /// Draw now: a text box can take the keyboard only once it is on screen, and what is typed until
    /// then would be lost.
    Draw,
}

struct Job {
    state: State,
    batch: u64,
    /// Fail when the file has moved on since this state was read (saves from outside the window).
    strict: bool,
}

pub struct Saved {
    result: Result<Arc<State>>,
    /// Not tried, because the change before it failed.
    skipped: bool,
}

type Done = Box<dyn FnOnce(&mut App, Result<()>)>;

struct Pending {
    before: Arc<State>,
    after: Arc<State>,
    /// Can be undone.
    record: bool,
    done: Done,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Bar {
    List(usize),
    Dialog,
}

/// Something held with the mouse button down.
enum Held {
    Item(Dragged),
    /// Dates of the month grid, from the one pressed.
    Dates(Day),
    /// Hours of one day in the week view, from the minute pressed.
    Hours(Day, i32),
}

struct Drag {
    held: Held,
    from: (i32, i32),
    at: (i32, i32),
    /// It has moved far enough to be a drag and not a click.
    active: bool,
}

/// A schedule copied with Ctrl+C, and the text put on the clipboard for it.
struct Copied {
    event: Event,
    text: String,
}

pub struct App {
    pub hwnd: HWND,
    pub view: View,
    pub canvas: Canvas,
    pub dialogs: Vec<Dialog>,
    pub toasts: Vec<Toast>,
    pub after: Vec<After>,
    pub hits: Vec<Hit>,
    pub pointer: Pointer,
    /// What screen readers know.
    pub told: crate::access::Told,
    s: f32,
    /// Chosen on the command line instead of the monitor's.
    fixed_scale: Option<f32>,
    popup: Option<Popup>,
    /// A field that needs attention, and why.
    tip: Option<(Action, String)>,
    /// What the thing under a resting pointer does, and where the pointer is.
    hint: Option<(String, (i32, i32))>,
    pointer_at: (i32, i32),
    drag: Option<Drag>,
    copied: Option<Copied>,
    prefs: Prefs,
    history: History,
    saved: Arc<State>,
    jobs: Option<Sender<Job>>,
    worker: Option<JoinHandle<()>>,
    pending: VecDeque<Pending>,
    batch: u64,
    failure: String,
    want_focus: Option<(Rc<Edit>, bool)>,
    dragging: Option<Bar>,
    glide: Option<Instant>,
    next: u64,
    /// Asked for from outside while a dialog was open.
    waiting: Option<Goto>,
    /// Reminders that came while the window was hidden.
    deferred: Vec<(String, String)>,
    backup: data::AutoBackup,
    updating: screens::Updating,
    /// The new version last told about.
    offered: Option<crate::update::Version>,
}

impl App {
    pub fn new(hwnd: HWND, dir: &Path, dpi: u32, fixed_scale: Option<f32>) -> Result<App> {
        let mut store = Store::open(dir)?;
        let state = store.snapshot();
        text::configure(&state.settings);
        let (jobs, queue) = channel::<Job>();
        let window = hwnd.0 as isize;
        // Saves run one after another, away from the window, so a slow disk never blocks drawing.
        let worker = std::thread::spawn(move || {
            let mut failed = None;
            for mut job in queue {
                let skipped = failed == Some(job.batch) && !job.strict;
                let result = if skipped {
                    Err(AppError::new(500, "앞선 변경을 저장하지 못했습니다."))
                } else {
                    if !job.strict {
                        job.state.revision = store.snapshot().revision;
                    }
                    store.save(job.state)
                };
                if result.is_err() && !job.strict {
                    failed = Some(job.batch);
                }
                let saved = Box::into_raw(Box::new(Saved { result, skipped }));
                let sent = unsafe { PostMessageW(Some(HWND(window as _)), WM_SAVED, WPARAM(0), LPARAM(saved as isize)) };
                if sent.is_err() {
                    drop(unsafe { Box::from_raw(saved) });
                }
            }
        });
        let prefs = Prefs::open(dir);
        let mut view = View::new(hwnd, state.clone());
        if prefs.week_view {
            view.week = true;
            view.refresh();
        }
        Ok(App {
            hwnd,
            view,
            canvas: Canvas::new(1, 1),
            dialogs: Vec::new(),
            toasts: Vec::new(),
            after: Vec::new(),
            hits: Vec::new(),
            pointer: Pointer::default(),
            told: Default::default(),
            s: fixed_scale.unwrap_or(dpi as f32 / 96.0),
            fixed_scale,
            popup: None,
            tip: None,
            hint: None,
            pointer_at: (0, 0),
            drag: None,
            copied: None,
            prefs,
            history: History::default(),
            saved: state,
            jobs: Some(jobs),
            worker: Some(worker),
            pending: VecDeque::new(),
            batch: 0,
            failure: String::new(),
            want_focus: None,
            dragging: None,
            glide: None,
            next: 0,
            waiting: None,
            deferred: Vec::new(),
            backup: data::AutoBackup::default(),
            updating: screens::Updating::default(),
            offered: None,
        })
    }

    /// Does something once the app is free again.
    pub fn later(&mut self, work: impl FnOnce() + 'static) {
        self.after.push(After::Run(Box::new(work)));
    }

    /// Finishes the saves that are still running.
    pub fn stop(&mut self) {
        self.store_draft();
        self.jobs = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    pub fn scale(&self) -> f32 {
        self.s
    }

    pub fn set_dpi(&mut self, dpi: u32) {
        self.s = self.fixed_scale.unwrap_or(dpi as f32 / 96.0);
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        self.canvas.resize(w, h);
        self.popup = None;
        self.view.resize(w, h, self.s);
        self.arrange();
    }

    fn timer(&self, id: usize, ms: u32) {
        unsafe { SetTimer(Some(self.hwnd), id, ms, None) };
    }
    fn stop_timer(&self, id: usize) {
        let _ = unsafe { KillTimer(Some(self.hwnd), id) };
    }

    // ---- Drawing ----
    pub fn invalidate(&self, r: Rect) {
        let _ = unsafe { InvalidateRect(Some(self.hwnd), Some(&r.win()), false) };
    }
    pub fn invalidate_all(&self) {
        let _ = unsafe { InvalidateRect(Some(self.hwnd), None, false) };
    }

    /// Places dialogs and messages again, and redraws.
    pub fn arrange(&mut self) {
        for d in &mut self.dialogs {
            d.layout(self.view.area, self.s);
        }
        Toast::layout(&mut self.toasts, self.view.area, self.s);
        self.invalidate_all();
    }

    fn refresh(&mut self) {
        self.view.refresh();
        self.sync_dialogs();
        self.arrange();
    }

    pub fn paint(&mut self, dirty: Rect) {
        let (s, g) = (self.s, &self.canvas);
        let state = self.view.state.clone();
        g.begin(dirty);
        let (w, h) = g.size();
        let (frame, edge) = (Rect::new(0, 0, w, h), px(1.0, s));
        if self.view.maximized {
            g.rect(frame, PAPER);
        } else {
            let paper = frame.grown(-edge).f();
            g.fill_under(frame.f(), 0.0, FRAME, paper, 17.0 * s);
            g.fill(paper, 17.0 * s, PAPER);
        }
        let live = self.dialogs.is_empty();
        let mut p = Painter::new(g, s, &state.settings, if live { self.pointer.clone() } else { Pointer::default() });
        p.live = live;
        self.view.paint(&mut p);
        for (i, d) in self.dialogs.iter().enumerate() {
            // Only the top layer can be used.
            p.hits.clear();
            p.live = i + 1 == self.dialogs.len();
            p.pointer = if p.live { self.pointer.clone() } else { Pointer::default() };
            g.tint(self.view.area, INK, 0.42);
            d.paint(&mut p);
        }
        self.paint_ghost(&p);
        for t in &self.toasts {
            t.paint(&mut p);
        }
        if let Some((action, message)) = &self.tip {
            if let Some(at) = p.hits.iter().find(|h| h.action == *action).map(|h| h.rect) {
                let f = font(s, 11.0, 400, message);
                let (w, h) = (text::width(message, f) + px(24.0, s), f.height + px(14.0, s));
                let r = Rect::new(at.x, at.bottom() + px(4.0, s), w, h);
                p.boxed(r, 7.0, Color(0x3b342c), Color(0x3b342c));
                g.text(message, f, r, CARD, Align::Center);
                p.covers.push(r);
            }
        }
        if let Some((words, at)) = &self.hint {
            let f = font(s, 11.0, 400, words);
            let (w, h) = (text::width(words, f) + px(16.0, s), f.height + px(8.0, s));
            let y = if at.1 + px(22.0, s) + h < frame.h { at.1 + px(22.0, s) } else { at.1 - h - px(6.0, s) };
            let r = Rect::new((at.0 + px(6.0, s)).min(frame.w - w - px(8.0, s)).max(px(4.0, s)), y, w, h);
            p.boxed(r, 6.0, Color(0x3b342c), Color(0x3b342c));
            g.text(words, f, r, CARD, Align::Center);
            p.covers.push(r);
        }
        if let Some(popup) = &self.popup {
            popup.paint(g);
            p.covers.push(popup.rect);
        }
        let (hits, edits, covers) = (p.hits, p.edits, p.covers);
        self.hits = hits;
        for edit in self.edits() {
            if !edits.iter().any(|e| Rc::ptr_eq(&e.edit, &edit)) {
                edit.hide();
            }
        }
        for e in &edits {
            e.edit.place(e.rect, e.clip, &covers, e.font);
        }
        if let Some((edit, select)) = self.want_focus.take() {
            edit.focus(select);
        }
        self.announce();
    }

    /// Something done through a screen reader.
    pub fn use_part(&mut self, action: Action) {
        match action {
            Action::Cell(day) => self.click_cell(day, true),
            action => self.act(action),
        }
        self.arrange();
    }
    pub fn focus_part(&mut self, action: Action) {
        self.pointer.cues = true;
        if self.dialogs.is_empty() {
            self.focus_window();
            self.pointer.focus = Some(action);
            self.invalidate_all();
        } else {
            self.focus_on(action);
        }
    }

    fn edits(&self) -> Vec<Rc<Edit>> {
        let own = [self.view.search.clone(), self.view.task_title.clone()];
        own.into_iter().chain(self.dialogs.iter().flat_map(|d| d.edits().cloned())).collect()
    }

    // ---- Messages to the user ----
    pub fn toast(&mut self, title: &str, detail: &str, tone: Tone, ms: u32) {
        self.push_toast(title, detail, tone, ms, None, None);
    }
    pub fn say(&mut self, title: &str, detail: &str) {
        self.toast(title, detail, Tone::Info, 6000);
    }
    pub fn complain(&mut self, title: &str, detail: &str) {
        self.toast(title, detail, Tone::Error, 6000);
    }
    /// Offers to take the last change back.
    fn undo_toast(&mut self, title: &str, detail: &str, done: &'static str) {
        let undo = self.history.last().map(|e| Undo { entry: e.id, done });
        self.push_toast(title, detail, Tone::Info, 5000, undo, None);
    }
    fn link_toast(&mut self, title: &str, link: Link, ms: u32) {
        self.push_toast(title, "", Tone::Info, ms, None, Some(link));
    }
    fn push_toast(&mut self, title: &str, detail: &str, tone: Tone, ms: u32, undo: Option<Undo>, link: Option<Link>) {
        self.next += 1;
        let id = self.next;
        self.toasts.push(Toast { id, title: title.into(), detail: detail.into(), tone, undo, link, rect: Rect::default() });
        self.timer(TIMER_TOAST + id as usize, ms);
        self.arrange();
    }
    fn close_toast(&mut self, id: u64) {
        self.stop_timer(TIMER_TOAST + id as usize);
        self.toasts.retain(|t| t.id != id);
        self.arrange();
    }
    /// Points at a field that still needs something.
    fn point_at(&mut self, action: Action, message: &str) {
        if let Action::Control(i) = action {
            self.focus_control(i);
        }
        self.tip = Some((action, message.into()));
        self.timer(TIMER_TIP, 2400);
        self.invalidate_all();
    }

    // ---- Saving ----
    pub fn saving(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Shows a change at once and saves it in the background. `done` learns whether it was saved; if
    /// not, the calendar goes back to what is on disk.
    pub fn commit(&mut self, change: impl FnOnce(&mut State) -> Result<()>, done: impl FnOnce(&mut App, bool) + 'static) {
        self.commit_as(change, true, Box::new(move |app, result| done(app, result.is_ok())));
    }

    fn commit_as(&mut self, change: impl FnOnce(&mut State) -> Result<()>, record: bool, done: Done) {
        let before = self.view.state.clone();
        let mut next = (*before).clone();
        if let Err(error) = change(&mut next).and_then(|()| rules::check_state(&next)) {
            self.failure.clone_from(&error.message);
            self.complain("내용을 확인해 주세요", &error.message);
            return done(self, Err(error));
        }
        let after = Arc::new(next);
        self.view.state = after.clone();
        self.send(Job { state: (*after).clone(), batch: self.batch, strict: false });
        self.pending.push_back(Pending { before, after, record, done });
        self.sync_saving();
        self.refresh();
    }

    /// Saves a whole state from outside, if it was made from the current one.
    pub fn replace(&mut self, state: State, done: Done) {
        let shown = self.view.state.clone();
        self.send(Job { state, batch: self.batch, strict: true });
        self.pending.push_back(Pending { before: shown.clone(), after: shown, record: false, done });
        self.sync_saving();
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job);
        }
    }

    fn sync_saving(&mut self) {
        let saving = self.saving();
        self.view.saving = saving;
        for d in &mut self.dialogs {
            if let Some(save) = d.form().map(|f| f.save) {
                d.enable(save, !saving);
            }
        }
    }

    pub fn saved(&mut self, saved: Saved) {
        let Some(job) = self.pending.pop_front() else { return };
        self.sync_saving();
        let result = match saved.result {
            Ok(state) => {
                let before = std::mem::replace(&mut self.saved, state.clone());
                self.later(move || crate::shell::changed(&before, &state));
                if job.record {
                    self.history.record(&job.before, &job.after);
                }
                if self.pending.is_empty() {
                    let known = self.view.state == self.saved || Arc::ptr_eq(&self.view.state, &job.after);
                    let replaced = Arc::ptr_eq(&job.before, &job.after);
                    self.view.state = self.saved.clone();
                    self.view.banner = None;
                    self.view.failed = false;
                    self.view.status = if replaced {
                        "다른 창의 변경 내용을 반영했어요".into()
                    } else {
                        format!("이 PC에 저장됨 · {}", zone::now_local().hhmm())
                    };
                    if known && !replaced {
                        self.invalidate(self.view.footer());
                    } else {
                        self.refresh();
                    }
                }
                Ok(())
            }
            Err(error) => {
                if !Arc::ptr_eq(&job.before, &job.after) && !saved.skipped {
                    self.batch += 1;
                    self.view.state = self.saved.clone();
                    self.failure.clone_from(&error.message);
                    self.view.banner = Some(error.message.clone());
                    self.view.status = "저장하지 못함 · 입력 내용을 확인해 주세요".into();
                    self.view.failed = true;
                    self.refresh();
                    self.toast("저장을 완료하지 못했어요", &error.message, Tone::Error, 10_000);
                }
                Err(error)
            }
        };
        (job.done)(self, result);
    }

    pub fn saved_state(&self) -> Arc<State> {
        self.saved.clone()
    }

    fn undo(&mut self, back: bool) {
        let Some(entry) = self.history.take(back) else {
            return self.say(if back { "되돌릴 작업이 없어요" } else { "다시 실행할 작업이 없어요" }, "");
        };
        let change = entry.clone();
        let done = move |app: &mut App, result: Result<()>| {
            let (id, label) = (entry.id, entry.label.clone());
            app.history.finish(entry, back, result.is_ok());
            if result.is_err() {
                return;
            }
            if back {
                app.toasts.retain(|t| t.undo.as_ref().is_none_or(|u| u.entry != id));
                app.say("실행을 취소했어요", &format!("{label}\nCtrl+Y로 다시 실행할 수 있어요."));
            } else {
                app.say("다시 실행했어요", &label);
            }
        };
        let apply = move |s: &mut State| {
            change.apply(s, back);
            Ok(())
        };
        self.commit_as(apply, false, Box::new(done));
    }

    /// The undo button of a message: takes back exactly that change.
    fn undo_from(&mut self, toast: u64) {
        let Some(t) = self.toasts.iter().find(|t| t.id == toast) else { return };
        if let Some(link) = t.link {
            self.close_toast(toast);
            return self.follow(link);
        }
        let (Some(undo), detail) = (t.undo.clone(), t.detail.clone()) else { return };
        let entry = self.history.find(undo.entry).cloned();
        let last = self.history.last().is_some_and(|e| e.id == undo.entry);
        self.close_toast(toast);
        let Some(entry) = entry.filter(|e| e.current(&self.view.state)) else {
            return self.complain("되돌리지 못했어요", "그 뒤에 내용이 바뀌었거나 이미 되돌린 작업이에요.");
        };
        if last {
            self.history.take(true);
        }
        let change = entry.clone();
        let done = move |app: &mut App, result: Result<()>| {
            let saved = result.is_ok();
            if last {
                app.history.finish(entry, true, saved);
            }
            if saved {
                app.say(undo.done, &detail);
            }
        };
        let apply = move |s: &mut State| {
            change.apply(s, true);
            Ok(())
        };
        self.commit_as(apply, !last, Box::new(done));
    }

    // ---- Moving through the calendar ----
    pub fn jump(&mut self, day: Day) {
        self.view.selected = day;
        self.view.month = day.first_of_month();
        self.view.limits[List::Day as usize] = PAGE_DAY;
        self.view.scrolls[List::Day as usize].jump(0);
        self.refresh();
    }
    pub fn page(&mut self, by: i32) {
        self.jump(if self.view.week { self.view.selected.add(7 * by) } else { self.view.month.add_months(by) });
    }
    fn set_week(&mut self, on: bool) {
        if self.view.week != on {
            self.view.week = on;
            self.view.week_fresh = true;
            self.view.scrolls[WEEK].jump(0);
            self.pointer.focus = None;
            self.prefs.week_view = on;
            self.prefs.save();
            self.jump(self.view.selected);
        }
    }
    /// Shows what is on disk, after a failed save.
    fn reload(&mut self) {
        if !self.saving() {
            self.view.state = self.saved.clone();
            self.view.banner = None;
            self.view.failed = false;
            self.view.status = "최신 내용을 불러왔어요".into();
            self.refresh();
            self.say("최신 내용을 불러왔어요", "입력 중인 내용은 확인 후 다시 저장해 주세요.");
        }
    }
    fn click_cell(&mut self, day: Day, select_only: bool) {
        let again = self.view.selected == day;
        self.jump(day);
        if again && !select_only {
            self.open_new(day);
        }
    }
    fn apply_search(&mut self) {
        let search = self.view.search.text().trim().to_lowercase();
        if search != self.view.filter.search {
            self.view.filter.search = search;
            self.view.limits[List::Search as usize] = PAGE_SEARCH;
            self.view.limits[List::Day as usize] = PAGE_DAY;
            self.view.scrolls[List::Search as usize].jump(0);
            self.refresh();
        }
    }

    pub fn tick_clock(&mut self) {
        let now = zone::now_local();
        let (day, clock) = (now.date(), now.hhmm());
        if day != self.view.today {
            if self.view.selected == self.view.today {
                self.view.selected = day;
                self.view.month = day.first_of_month();
            }
            self.view.today = day;
            self.view.clock = clock;
            self.refresh();
        } else if clock != self.view.clock {
            self.view.clock = clock;
            self.invalidate(self.view.masthead());
            if self.view.week {
                self.invalidate(self.view.grid());
            }
        }
        self.timer(TIMER_CLOCK, (60 - now.seconds() % 60) as u32 * 1000 + 30);
    }

    // ---- Dialogs ----
    fn event_dialog(&mut self) -> Option<&mut Dialog> {
        self.dialogs.iter_mut().rev().find(|d| d.form().is_some())
    }

    pub fn show_dialog(&mut self, mut dialog: Dialog) {
        dialog.layout(self.view.area, self.s);
        let first = dialog.first;
        let back = self.focused();
        if let Some(under) = self.dialogs.last_mut() {
            under.back = back;
        }
        self.dialogs.push(dialog);
        self.popup = None;
        self.tip = None;
        self.pointer = Pointer { cues: self.pointer.cues, ..Pointer::default() };
        self.focus_control(first);
        self.sync_saving();
        self.invalidate_all();
    }

    fn close_dialog(&mut self) {
        self.focus_window();
        self.dialogs.pop();
        self.popup = None;
        self.tip = None;
        self.pointer = Pointer { cues: self.pointer.cues, ..Pointer::default() };
        if let Some(top) = self.dialogs.last_mut() {
            let back = top.back.take().unwrap_or(Action::Control(top.first));
            self.focus_on(back);
        } else {
            self.open_waiting();
        }
        self.invalidate_all();
    }

    pub fn cancel_dialog(&mut self) {
        let saving = self.saving();
        let Some(top) = self.dialogs.last_mut() else { return };
        match &mut top.kind {
            Kind::Ask { done, .. } => {
                let done = done.take();
                self.close_dialog();
                if let Some(done) = done {
                    done(self, None);
                }
            }
            Kind::Page(Page::Tour { .. }) => self.end_tour(),
            Kind::Page(_) => self.close_dialog(),
            Kind::Event(_) if saving => {}
            Kind::Event(_) => {
                self.store_draft();
                self.close_dialog();
            }
        }
    }

    fn answer(&mut self, i: usize) {
        let Some(Dialog { kind: Kind::Ask { answers, done }, .. }) = self.dialogs.last_mut() else { return };
        let Some(answer) = answers.iter().find(|a| a.0 == i).map(|a| a.1) else { return };
        let done = done.take();
        self.close_dialog();
        if let Some(done) = done {
            done(self, answer);
        }
    }

    fn confirm(&mut self, title: &str, text: &str, label: &str, yes: impl FnOnce(&mut App) + 'static) {
        let done: Answer = Box::new(move |app, answer| {
            if answer.is_some() {
                yes(app);
            }
        });
        self.show_dialog(Dialog::ask(title, text, &[("취소", None), (label, Some("yes"))], done));
    }

    /// Asks whether a change to a repeating schedule is for one date or for all.
    fn ask_scope(&mut self, action: &str, day: &str, then: impl FnOnce(&mut App, bool) + 'static) {
        let day = calendar::format_day(rules::date(day));
        let text = format!("{day} 일정을 {action}합니다. 적용할 범위를 선택해 주세요.");
        let buttons = [("취소", None), ("전체 일정", Some("all")), ("이번 일정만", Some("one"))];
        let done: Answer = Box::new(move |app, answer| {
            if let Some(answer) = answer {
                then(app, answer == "one");
            }
        });
        self.show_dialog(Dialog::ask("반복 일정 적용 범위", &text, &buttons, done));
    }

    pub fn open_new(&mut self, day: Day) {
        self.open_filled(day, day, None, "");
    }

    /// A new schedule with its dates, minutes of the day and title already filled in.
    fn open_filled(&mut self, from: Day, to: Day, times: Option<(i32, i32)>, title: &str) {
        let key = from.key();
        let (start_time, end_time) = times.map(|(a, b)| (clock(a), clock(b))).unwrap_or_default();
        let event = Event {
            title: title.into(),
            start_date: key.clone(),
            end_date: to.key(),
            start_time,
            end_time,
            category: calendar::default_category(&self.view.state.settings),
            repeat: "none".into(),
            reminder: self.view.state.settings.default_reminder,
            ..Event::default()
        };
        self.open_editor(&event, &key, EventMode::New);
    }

    fn open_event(&mut self, id: &str, occurrence: &str, copy: bool) {
        if let Some(event) = self.view.state.events.iter().find(|e| e.id == id).cloned() {
            self.open_editor(&event, occurrence, if copy { EventMode::Copy } else { EventMode::Edit });
        }
    }

    fn open_editor(&mut self, event: &Event, occurrence: &str, mode: EventMode) {
        if self.saving() {
            return;
        }
        if self.event_dialog().is_some() {
            if mode != EventMode::Copy {
                return;
            }
            self.close_dialog();
        }
        let state = self.view.state.clone();
        let mut dialog = Dialog::event(self.hwnd, &state, event, occurrence, mode);
        let key = dialog.form().and_then(|f| f.draft_key.clone()).unwrap_or_default();
        let draft = self.prefs.drafts.get(&key).cloned();
        let restored = draft.is_some_and(|d| dialog.restore(&state, &d));
        self.show_dialog(dialog);
        if restored {
            self.say("작성 중이던 내용을 불러왔어요", "저장하거나 내용을 수정해 이어서 작성하세요.");
        }
    }

    /// Keeps what was typed, in case the app is closed before saving.
    pub fn store_draft(&mut self) {
        self.stop_timer(TIMER_DRAFT);
        let Some(d) = self.event_dialog() else { return };
        let Some(key) = d.form().and_then(|f| f.draft_key.clone()) else { return };
        let draft = d.draft();
        if self.prefs.drafts.get(&key) != draft.as_ref() {
            match draft {
                Some(draft) => self.prefs.drafts.insert(key, draft),
                None => self.prefs.drafts.remove(&key),
            };
            self.prefs.save();
        }
    }

    /// Closes the editor after its schedule was saved or deleted.
    fn finish_event(&mut self) {
        self.stop_timer(TIMER_DRAFT);
        let Some(d) = self.event_dialog() else { return };
        if let Some(key) = d.form_mut().and_then(|f| f.draft_key.take()) {
            if self.prefs.drafts.remove(&key).is_some() {
                self.prefs.save();
            }
        }
        while self.event_dialog().is_some() {
            self.close_dialog();
        }
    }

    fn event_error(&mut self, message: &str) {
        if let Some(d) = self.event_dialog() {
            d.show_error(message);
        }
        self.arrange();
        if let Some(d) = self.event_dialog() {
            let end = d.scroll.max();
            d.scroll.jump(end);
        }
    }

    pub fn submit_event(&mut self) {
        if self.saving() {
            return;
        }
        let state = self.view.state.clone();
        let Some(d) = self.event_dialog() else { return };
        if let Some(i) = d.missing() {
            return self.point_at(Action::Control(i), "이 입력란을 작성하세요.");
        }
        let Some(form) = d.form() else { return };
        let (editing, occurrence) = (form.editing.clone(), form.occurrence.clone());
        let existing = editing.and_then(|id| state.events.iter().find(|e| e.id == id).cloned());
        let Some(item) = d.read_event(existing.as_deref()) else { return };
        match existing {
            Some(existing) if existing.repeat != "none" => {
                let day = occurrence.clone();
                self.ask_scope("수정", &day, move |app, one| {
                    if one {
                        app.save_one(item, &existing, occurrence);
                    } else {
                        app.save_whole(item, Some(&existing), &occurrence);
                    }
                });
            }
            existing => self.save_whole(item, existing.as_deref(), &occurrence),
        }
    }

    /// Checks a change before the editor lets go of it, and shows what is wrong there.
    fn event_change(&mut self, change: impl Fn(&mut State) -> Result<()> + 'static, title: &'static str, detail: String) {
        let mut probe = (*self.view.state).clone();
        if let Err(error) = change(&mut probe).and_then(|()| rules::check_state(&probe)) {
            return self.event_error(&error.message);
        }
        self.commit(change, move |app, saved| {
            if saved {
                app.finish_event();
                app.say(title, &detail);
            } else {
                let message = app.failure.clone();
                app.event_error(&message);
            }
        });
    }

    /// Takes one date out of a series and adds it as a schedule of its own.
    fn save_one(&mut self, mut item: Event, series: &Event, day: String) {
        item.id = new_id();
        item.repeat = "none".into();
        item.repeat_until.clear();
        item.excluded_dates.clear();
        item.completed_dates = if done(series, &day) { vec![item.start_date.clone()] } else { Vec::new() };
        item.pinned = item.pinned && (!series.pinned || series.pinned_date == day);
        item.pinned_date = if item.pinned { item.start_date.clone() } else { String::new() };
        let (id, title) = (series.id.clone(), item.title.clone());
        let change = move |s: &mut State| {
            exclude(s, &id, &day)?;
            if item.pinned {
                unpin(s);
            }
            s.events.push(Arc::new(item.clone()));
            Ok(())
        };
        self.event_change(change, "이번 일정만 수정했어요", title);
    }

    fn save_whole(&mut self, mut item: Event, existing: Option<&Event>, occurrence: &str) {
        if let Some(e) = existing.filter(|e| e.repeat != "none") {
            let shift = rules::date(occurrence).0 - rules::date(&e.start_date).0;
            item.start_date = rules::add_days(&item.start_date, -shift);
            item.end_date = rules::add_days(&item.end_date, -shift);
        }
        if !item.pinned {
            item.pinned_date.clear();
        } else if !rules::is_date(&item.pinned_date) || !rules::occurs_on(&item, &item.pinned_date) {
            item.pinned_date = item.start_date.clone();
        }
        let title = item.title.clone();
        let change = move |s: &mut State| {
            if item.pinned {
                unpin(s);
            }
            let item = Arc::new(item.clone());
            match s.events.iter_mut().find(|e| e.id == item.id) {
                Some(e) => *e = item,
                None => s.events.push(item),
            }
            Ok(())
        };
        let done = if existing.is_some() { "일정을 수정했어요" } else { "새 일정을 적어두었어요" };
        self.event_change(change, done, title);
    }

    // ---- Schedules ----
    fn toggle_event(&mut self, id: String, day: String) {
        self.toggle_then(id, day, |_, _| {});
    }
    pub fn toggle_then(&mut self, id: String, day: String, then: impl FnOnce(&mut App, bool) + 'static) {
        let change = move |s: &mut State| {
            let e = find_event(s, &id)?;
            match e.completed_dates.iter().position(|d| *d == day) {
                Some(i) => drop(e.completed_dates.remove(i)),
                None => e.completed_dates.push(day),
            }
            Ok(())
        };
        self.commit(change, then);
    }

    /// `day` is the occurrence that was pointed at.
    fn delete_event(&mut self, id: String, day: String) {
        let Some(e) = self.view.state.events.iter().find(|e| e.id == id).cloned() else { return };
        if e.repeat == "none" {
            return self.delete_whole(e);
        }
        let at = day.clone();
        self.ask_scope("삭제", &at, move |app, one| {
            if !one {
                return app.delete_whole(e);
            }
            let title = e.title.clone();
            app.commit(
                move |s| exclude(s, &id, &day),
                move |app, saved| {
                    if saved {
                        app.finish_event();
                        app.undo_toast("이번 일정을 삭제했어요", &title, "삭제를 되돌렸어요");
                    }
                },
            );
        });
    }

    fn delete_whole(&mut self, e: Arc<Event>) {
        let (heading, text) = if e.repeat == "none" {
            ("일정을 삭제할까요?", format!("‘{}’ 일정을 삭제합니다.", e.title))
        } else {
            ("반복 일정을 삭제할까요?", format!("‘{}’의 전체 반복 일정이 삭제됩니다.", e.title))
        };
        self.confirm(heading, &text, "삭제", move |app| {
            let id = e.id.clone();
            let change = move |s: &mut State| {
                s.events.retain(|x| x.id != id);
                Ok(())
            };
            app.commit(change, move |app, saved| {
                if saved {
                    app.finish_event();
                    app.undo_toast("일정을 삭제했어요", &e.title, "삭제를 되돌렸어요");
                }
            });
        });
    }

    /// `toggle` takes the mark away when it is there already.
    fn choose_dday(&mut self, id: String, day: String, toggle: bool) {
        let Some(e) = self.view.state.events.iter().find(|e| e.id == id).cloned() else { return };
        if self.saving() || !rules::occurs_on(&e, &day) {
            return;
        }
        let target = calendar::dday_target(&self.view.state, self.view.today);
        let clear = target.is_some_and(|t| t.event.id == id && t.start_date == day);
        if clear && !toggle {
            return;
        }
        let change = move |s: &mut State| {
            unpin(s);
            if !clear {
                let e = find_event(s, &id)?;
                e.pinned = true;
                e.pinned_date = day;
            }
            Ok(())
        };
        self.commit(change, move |app, saved| {
            if saved {
                app.say(if clear { "D-day 선택을 해제했어요" } else { "D-day 일정을 선택했어요" }, &e.title);
            }
        });
    }

    // ---- Dragging ----
    fn hold(&mut self, action: &Action, x: i32, y: i32) {
        if !self.dialogs.is_empty() || self.saving() {
            return;
        }
        let held = match action {
            Action::Event { place, id, start, part: Part::Body } if !matches!(place, Place::Search | Place::List) => {
                let Some(e) = self.view.state.events.iter().find(|e| e.id == *id) else { return };
                let day = if let Place::Cell(day) = place { *day } else { self.view.selected };
                let color = Color::parse(calendar::category_color(&self.view.state.settings, &e.category));
                Held::Item(Dragged { id: id.clone(), start: start.clone(), day: Some(day), title: e.title.clone(), color })
            }
            Action::Task { id, part: Part::Body } => {
                let Some(t) = self.view.state.tasks.iter().find(|t| t.id == *id) else { return };
                Held::Item(Dragged { id: id.clone(), start: String::new(), day: None, title: t.title.clone(), color: Color(0x92b576) })
            }
            Action::Cell(day) | Action::CellTop(day) => Held::Dates(*day),
            Action::WeekSlot(day) => Held::Hours(*day, self.view.minutes_at(y)),
            _ => return,
        };
        self.drag = Some(Drag { held, from: (x, y), at: (x, y), active: false });
    }

    fn drag_to(&mut self, x: i32, y: i32) {
        let Some(mut drag) = self.drag.take() else { return };
        let (dx, dy) = ((x - drag.from.0).abs(), (y - drag.from.1).abs());
        let far = |by: f32| dx.max(dy) > px(by, self.s);
        let day = self.hit(x, y).and_then(|h| h.action.day());
        let before = (self.view.drop, self.view.range, self.view.slot, drag.active);
        match &drag.held {
            Held::Item(item) => {
                drag.active |= far(4.0);
                if drag.active {
                    let tasks = item.day.is_some() && self.view.tasks_panel().has(x, y);
                    let day = day.filter(|d| Some(*d) != item.day).map(Target::Day);
                    self.view.drop = if tasks { Some(Target::Tasks) } else { day };
                    self.view.dragged = Some(item.clone());
                }
            }
            Held::Dates(from) => {
                drag.active |= far(6.0) && day.is_some_and(|d| d != *from);
                if let Some(day) = day.filter(|_| drag.active) {
                    self.view.range = Some((day.min(*from), day.max(*from)));
                }
            }
            Held::Hours(day, from) => {
                drag.active |= dy > px(6.0, self.s);
                if drag.active {
                    let (a, b) = (snap(*from), snap(self.view.minutes_at(y)));
                    self.view.slot = Some((*day, a.min(b), a.max(b) + 30));
                }
            }
        }
        if drag.active {
            self.pointer.press = None;
            self.pointer.hover = None;
            if matches!(drag.held, Held::Item(_)) {
                self.invalidate(self.ghost_area(drag.at).union(self.ghost_area((x, y))));
            }
        }
        drag.at = (x, y);
        if before != (self.view.drop, self.view.range, self.view.slot, drag.active) {
            self.invalidate_all();
        }
        self.drag = Some(drag);
    }

    fn end_drag(&mut self) -> Option<Drag> {
        let drag = self.drag.take()?;
        if drag.active {
            (self.view.dragged, self.view.range, self.view.slot) = (None, None, None);
            self.invalidate_all();
        }
        Some(drag)
    }

    pub fn cancel_drag(&mut self) {
        self.end_drag();
        self.view.drop = None;
    }

    /// Finishes a drag; false when it was only a click.
    fn dropped(&mut self) -> bool {
        let slot = self.view.slot;
        let range = self.view.range;
        let Some(drag) = self.end_drag().filter(|d| d.active) else { return false };
        let target = self.view.drop.take();
        match (drag.held, target) {
            (Held::Item(item), Some(Target::Day(day))) if item.day.is_some() => self.drop_event(item, day),
            (Held::Item(item), Some(Target::Day(day))) => self.drop_task(item, day),
            (Held::Item(item), Some(Target::Tasks)) => self.drop_to_tasks(item),
            (Held::Dates(_), _) => {
                if let Some((from, to)) = range.filter(|(a, b)| a != b) {
                    self.jump(from);
                    self.open_filled(from, to, None, "");
                }
            }
            (Held::Hours(..), _) => {
                if let Some((day, from, to)) = slot {
                    self.jump(day);
                    self.open_filled(day, day, Some((from, to)), "");
                }
            }
            _ => {}
        }
        true
    }

    pub fn drag_cursor(&self) -> Option<PCWSTR> {
        let drag = self.drag.as_ref().filter(|d| d.active)?;
        Some(match drag.held {
            Held::Item(_) => IDC_SIZEALL,
            Held::Dates(_) => IDC_CROSS,
            Held::Hours(..) => IDC_SIZENS,
        })
    }

    fn ghost_area(&self, at: (i32, i32)) -> Rect {
        let p = |v: f32| px(v, self.s);
        Rect::new(at.0 + p(10.0), at.1 + p(8.0), p(200.0), p(26.0)).grown(2)
    }

    fn paint_ghost(&self, p: &Painter) {
        let Some(Drag { held: Held::Item(item), at, active: true, .. }) = &self.drag else { return };
        let (s, f) = (self.s, font(self.s, 10.0, 600, &item.title));
        let area = self.ghost_area(*at).grown(-2);
        let h = px(22.0, s).max(f.height + px(4.0, s));
        let r = Rect::new(area.x, area.y, area.w.min(text::width(&item.title, f) + px(24.0, s)), h);
        p.fill(r, 4.0, item.color);
        let inner = Rect::ltrb(r.x + px(3.0, s), r.y, r.right(), r.bottom());
        p.g.corners(inner.f(), [0.0, 4.0 * s, 4.0 * s, 0.0], item.color.mix(CARD, 0.75));
        let words = Rect::ltrb(r.x + px(10.0, s), r.y, r.right() - px(6.0, s), r.bottom());
        p.g.label(&item.title, f, words, INK, Align::Left);
    }

    fn drop_event(&mut self, item: Dragged, day: Day) {
        let Some(e) = self.view.state.events.iter().find(|e| e.id == item.id).cloned() else { return };
        let delta = day.0 - item.day.unwrap_or(day).0;
        let today = self.view.today;
        let start = item.start.clone();
        let go = move |app: &mut App, one: bool| {
            let change = move |s: &mut State| {
                if one {
                    changes::move_one(s, &item.id, &item.start, delta, today)
                } else {
                    changes::move_whole(s, &item.id, &item.start, delta)
                }
            };
            app.commit(change, move |app, saved| {
                if saved {
                    app.jump(day);
                    app.undo_toast("일정을 옮겼어요", &item.title, "이동을 되돌렸어요");
                }
            });
        };
        if e.repeat == "none" {
            go(self, false)
        } else {
            self.ask_scope("이동", &start, go)
        }
    }

    fn drop_to_tasks(&mut self, item: Dragged) {
        let Some(e) = self.view.state.events.iter().find(|e| e.id == item.id).cloned() else { return };
        let start = item.start.clone();
        let go = move |app: &mut App, one: bool| {
            let change = move |s: &mut State| changes::event_to_task(s, &item.id, &item.start, one);
            app.commit(change, move |app, saved| {
                if saved {
                    app.undo_toast("일정을 할 일로 옮겼어요", &item.title, "일정으로 되돌렸어요");
                }
            });
        };
        if e.repeat == "none" {
            go(self, false)
        } else {
            self.ask_scope("할 일로 이동", &start, go)
        }
    }

    fn drop_task(&mut self, item: Dragged, day: Day) {
        let key = day.key();
        self.commit(
            move |s| changes::task_to_event(s, &item.id, &key),
            move |app, saved| {
                if saved {
                    app.jump(day);
                    app.undo_toast("할 일을 일정으로 옮겼어요", &item.title, "할 일로 되돌렸어요");
                }
            },
        );
    }

    // ---- Copying ----
    /// The schedule under the pointer, else the focused one, else the only one of the selected day.
    fn event_at_pointer(&self) -> Option<(String, String)> {
        for action in [&self.pointer.hover, &self.pointer.focus].into_iter().flatten() {
            if let Action::Event { id, start, .. } = action {
                return Some((id.clone(), start.clone()));
            }
        }
        match self.view.rows_for(self.view.selected).as_slice() {
            [only] => Some((only.event.id.clone(), only.start_date.clone())),
            _ => None,
        }
    }

    fn copy_event(&mut self) {
        let found = self.event_at_pointer();
        let Some((mut event, start)) =
            found.and_then(|(id, start)| Some(((**self.view.state.events.iter().find(|e| e.id == id)?).clone(), start)))
        else {
            return self.say("복사할 일정을 가리켜 주세요", "일정 위에 마우스를 올리고 Ctrl+C를 누르세요.");
        };
        event.end_date = rules::add_days(&start, rules::span(&event));
        event.start_date = start;
        let mut text = format!("{} · {}", event.title, calendar::format_day(rules::date(&event.start_date)));
        if !event.start_time.is_empty() {
            text = format!("{text} {}", event.start_time);
            if !event.end_time.is_empty() {
                text = format!("{text}–{}", event.end_time);
            }
        }
        crate::clip::set(self.hwnd, &text);
        self.say("일정을 복사했어요", &format!("{}\n붙여넣을 날짜를 고르고 Ctrl+V를 누르세요.", event.title));
        self.copied = Some(Copied { event, text });
    }

    fn paste_event(&mut self) {
        let Some(copied) = self.copied.as_ref().filter(|c| crate::clip::get(self.hwnd).as_ref() == Some(&c.text)) else {
            return self.say("붙여넣을 일정이 없어요", "일정 위에 마우스를 올리고 Ctrl+C로 먼저 복사해 주세요.");
        };
        let day = self.view.selected;
        let item = changes::single(&copied.event, &day.key());
        let once = if copied.event.repeat == "none" { "" } else { "\n반복 없이 이 날짜에 한 번만 넣었어요." };
        let detail = format!("{} · {}{once}", item.title, calendar::format_day(day));
        let change = move |s: &mut State| {
            s.events.push(Arc::new(item));
            Ok(())
        };
        self.commit(change, move |app, saved| {
            if saved {
                app.undo_toast("일정을 붙여넣었어요", &detail, "붙여넣기를 되돌렸어요");
            }
        });
    }

    // ---- Categories ----
    fn create_category(&mut self) {
        let Some(d) = self.event_dialog() else { return };
        let Some(f) = d.form() else { return };
        let (name_box, name, color) = (f.category_name, d.value(f.category_name), d.value(f.category_color));
        let name = name.trim().to_owned();
        if name.is_empty() {
            return self.point_at(Action::Control(name_box), "분류 이름을 적어 주세요.");
        }
        let settings = &self.view.state.settings;
        let shown = calendar::categories(settings);
        if shown.iter().any(|id| calendar::category_name(settings, id) == name) {
            return self.complain("이미 있는 분류 이름이에요", &name);
        }
        // A removed built-in category comes back under its own name.
        let hidden = settings.hidden_categories.iter().find(|id| calendar::category_name(settings, id) == name).cloned();
        if hidden.is_none() && settings.categories.len() >= 20 {
            return self.complain("분류는 20개까지 만들 수 있어요", "쓰지 않는 분류를 지운 뒤 다시 추가해 주세요.");
        }
        let id = hidden.clone().unwrap_or_else(|| format!("c-{}", &new_id()[..8]));
        let chosen = id.clone();
        let change = move |s: &mut State| {
            match hidden {
                Some(hidden) => s.settings.hidden_categories.retain(|h| *h != hidden),
                None => s.settings.categories.push(Category { id, name, color }),
            }
            Ok(())
        };
        self.commit(change, move |app, saved| {
            let state = app.view.state.clone();
            if let Some(d) = app.event_dialog().filter(|_| saved) {
                d.sync_chips(&state, &chosen);
                d.name_category(false);
                app.edited();
            }
        });
    }

    fn delete_category(&mut self, id: String) {
        let settings = &self.view.state.settings;
        let name = calendar::category_name(settings, &id).to_owned();
        let Some(other) = calendar::categories(settings).into_iter().find(|c| *c != id) else {
            return self.complain("분류는 하나 이상 있어야 해요", "다른 분류를 먼저 만든 뒤 지워 주세요.");
        };
        let used = self.view.state.events.iter().filter(|e| e.category == id).count();
        let built_in = rules::BUILT_IN_CATEGORIES.contains(&id.as_str());
        let text = if used > 0 {
            let other = calendar::category_name(settings, &other);
            format!("이 분류의 일정 {used}개는 ‘{other}’(으)로 바뀝니다.")
        } else if built_in {
            "사용 중인 일정은 없어요. 나중에 ‘+ 분류’에서 같은 이름으로 다시 만들 수 있어요.".into()
        } else {
            "사용 중인 일정은 없어요.".into()
        };
        self.confirm(&format!("‘{name}’ 분류를 삭제할까요?"), &text, "삭제", move |app| {
            let gone = id.clone();
            let change = move |s: &mut State| {
                if built_in {
                    s.settings.hidden_categories.push(id.clone());
                } else {
                    s.settings.categories.retain(|c| c.id != id);
                }
                for e in s.events.iter_mut().filter(|e| e.category == id) {
                    Arc::make_mut(e).category.clone_from(&other);
                }
                Ok(())
            };
            app.commit(change, move |app, saved| {
                if !saved {
                    return;
                }
                if app.view.filter.category == gone {
                    app.view.filter.category = Filter::default().category;
                }
                let state = app.view.state.clone();
                if let Some(d) = app.event_dialog() {
                    let chosen = d.category();
                    d.sync_chips(&state, &chosen);
                }
                app.refresh();
                app.say("분류를 삭제했어요", &name);
            });
        });
    }

    // ---- Tasks ----
    fn add_task(&mut self) {
        let title = self.view.task_title.text().trim().to_owned();
        if title.is_empty() {
            self.view.task_title.focus(false);
            return self.point_at(Action::TaskBox, "이 입력란을 작성하세요.");
        }
        let task = Task { id: new_id(), title, due_date: self.view.due.value(), created_at: iso_utc(epoch_ms()), done: false };
        let change = move |s: &mut State| {
            s.tasks.push(task);
            Ok(())
        };
        self.commit(change, |app, saved| {
            if saved {
                app.view.task_title.set_text("");
                app.view.due.set("");
                app.view.task_title.focus(false);
                app.invalidate_all();
            }
        });
    }
    fn toggle_task(&mut self, id: String) {
        let change = move |s: &mut State| {
            if let Some(t) = s.tasks.iter_mut().find(|t| t.id == id) {
                t.done = !t.done;
            }
            Ok(())
        };
        self.commit(change, |_, _| {});
    }
    fn delete_task(&mut self, id: String) {
        let Some(title) = self.view.state.tasks.iter().find(|t| t.id == id).map(|t| t.title.clone()) else { return };
        let text = title.clone();
        self.confirm("할 일을 삭제할까요?", &text, "삭제", move |app| {
            let change = move |s: &mut State| {
                s.tasks.retain(|t| t.id != id);
                Ok(())
            };
            app.commit(change, move |app, saved| {
                if saved {
                    app.undo_toast("할 일을 삭제했어요", &title, "삭제를 되돌렸어요");
                }
            });
        });
    }

    // ---- Clicks ----
    pub fn act(&mut self, action: Action) {
        match action {
            Action::Window(button) => {
                let show = match button {
                    WindowButton::Close => return self.hide(),
                    WindowButton::Minimize => After::Show(SW_MINIMIZE),
                    WindowButton::Maximize if self.view.maximized => After::Show(SW_RESTORE),
                    WindowButton::Maximize => After::Show(SW_MAXIMIZE),
                };
                self.after.push(show);
            }
            Action::Open(screen) => self.open_screen(screen),
            Action::Week(on) => self.set_week(on),
            Action::WeekHead(day) | Action::WeekSlot(day) => self.jump(day),
            Action::WeekStrip(day) => self.click_cell(day, false),
            Action::Reload => self.reload(),
            Action::BannerClose => {
                self.view.banner = None;
                self.refresh();
            }
            Action::AddEvent | Action::DayAdd | Action::EmptyAdd => self.open_new(self.view.selected),
            Action::Page(by) => self.page(by),
            Action::Today => self.jump(self.view.today),
            Action::Filter(key) => {
                let same = self.view.filter.category == key;
                self.view.filter.category = if same { Filter::default().category } else { key };
                self.refresh();
            }
            Action::SearchBox => self.view.search.focus(false),
            Action::Cell(day) | Action::CellHoliday(day) => self.click_cell(day, false),
            Action::CellTop(day) => self.click_cell(day, true),
            Action::CellMore(day) => {
                self.jump(day);
                self.open_screen(Screen::Day(day));
            }
            Action::CellAdd(day) => {
                self.jump(day);
                self.open_new(day);
            }
            Action::Event { id, start, part, .. } => match part {
                Part::Body => self.open_event(&id, &start, false),
                Part::Check => self.toggle_event(id, start),
                Part::Flag => self.choose_dday(id, start, true),
                Part::Trash => self.delete_event(id, start),
                Part::Today => self.move_missed(Some((id, start))),
            },
            Action::Do(what) => self.perform(what),
            Action::Choose { id, start } => {
                self.close_dialog();
                self.choose_dday(id, start, false);
            }
            Action::Item(_) | Action::Row(_) | Action::RowCheck(_) => {}
            Action::Task { id, part } => match part {
                Part::Check => self.toggle_task(id),
                Part::Trash => self.delete_task(id),
                _ => {}
            },
            Action::TaskBox => self.view.task_title.focus(false),
            Action::TaskAdd => self.add_task(),
            Action::TaskDue | Action::TaskDueIcon => {}
            Action::HideCompleted => {
                self.view.limits[List::Tasks as usize] = PAGE_TASKS;
                let change = |s: &mut State| {
                    s.settings.hide_completed = !s.settings.hide_completed;
                    Ok(())
                };
                self.commit(change, |_, _| {});
            }
            Action::More(list) => {
                self.view.limits[list as usize] += [PAGE_SEARCH, PAGE_DAY, PAGE_TASKS][list as usize];
                self.refresh();
            }
            Action::Control(CLOSE) => self.cancel_dialog(),
            Action::Control(i) => self.act_control(i),
            Action::ControlIcon(_) | Action::ToastBody(_) => {}
            Action::ToastAction(id) => self.undo_from(id),
            Action::ToastClose(id) => self.close_toast(id),
        }
    }

    fn act_control(&mut self, i: usize) {
        let state = self.view.state.clone();
        let Some(d) = self.dialogs.last_mut() else { return };
        if !d.enabled(i) {
            return;
        }
        match &d.controls[i] {
            Control::Button { enabled: false, .. } | Control::Keys(_) | Control::Progress(_) => return,
            Control::Button { act: Some(what), .. } => {
                let what = *what;
                return self.perform(what);
            }
            Control::Button { .. } => {}
            Control::Check { on, .. } => {
                let on = !on;
                d.check(i, on);
                return self.changed(i);
            }
            Control::Chip { .. } => {
                d.pick_chip(i);
                return self.changed(i);
            }
            Control::Edit(e) => return e.edit.focus(false),
            Control::Parts(_) | Control::Select(..) => return,
        }
        let Some(f) = d.form() else { return self.answer(i) };
        let (id, occurrence) = (f.editing.clone().unwrap_or_default(), f.occurrence.clone());
        if let Some((_, e)) = f.recent.iter().find(|r| r.0 == i) {
            let (e, title) = (e.clone(), f.title);
            d.fill_from(&state, &e);
            self.focus_control(title);
            self.edited();
        } else if i == f.new_category {
            let name = f.category_name;
            d.name_category(true);
            self.arrange();
            self.focus_control(name);
        } else if i == f.cancel_category {
            d.name_category(false);
            self.arrange();
        } else if i == f.add_category {
            self.create_category();
        } else if i == f.delete {
            self.delete_event(id, occurrence);
        } else if i == f.copy {
            self.store_draft();
            self.open_event(&id, &occurrence, true);
        } else if i == f.cancel {
            self.cancel_dialog();
        } else if i == f.save {
            self.submit_event();
        }
    }

    /// A field of the open dialog has a new value.
    fn changed(&mut self, i: usize) {
        let Some(d) = self.dialogs.last_mut() else { return };
        if d.settings_form().is_some() {
            return self.setting_changed(i);
        }
        if let Some(f) = d.form() {
            let (start, end, all_day, time) = (f.start, f.end, f.all_day, f.start_time);
            if i == start && !d.value(start).is_empty() && d.value(end) < d.value(start) {
                let day = d.value(start);
                d.set(end, &day);
            }
            if i == all_day && !d.checked(all_day) && d.value(time).is_empty() {
                d.set(time, "09:00");
            }
            d.sync_event();
        }
        self.edited();
    }

    fn edited(&mut self) {
        self.timer(TIMER_DRAFT, 300);
        self.arrange();
    }

    // ---- Focus ----
    fn focus_window(&mut self) {
        self.want_focus = None;
        let _ = unsafe { SetFocus(Some(self.hwnd)) };
    }

    fn focus_control(&mut self, i: usize) {
        self.focus_on(Action::Control(i));
    }

    /// Gives something in the open dialog the keyboard.
    fn focus_on(&mut self, action: Action) {
        let Some(d) = self.dialogs.last_mut() else { return };
        for control in &mut d.controls {
            if let Control::Parts(parts) = control {
                parts.leave();
            }
        }
        d.reveal(&action);
        let edit = if let Action::Control(i) = action { d.edit(i).cloned() } else { None };
        if let Some(edit) = edit {
            self.pointer.focus = None;
            // The box is shown by the next paint, and can have the keyboard only then.
            self.want_focus = Some((edit, self.pointer.cues));
            self.after.push(After::Draw);
        } else {
            self.focus_window();
            self.pointer.focus = Some(action);
        }
        self.invalidate_all();
    }

    /// What has the keyboard in the open dialog.
    fn focused(&self) -> Option<Action> {
        let d = self.dialogs.last()?;
        let edit = || (0..d.controls.len()).find(|i| d.edit(*i).is_some_and(|e| e.focused()));
        self.pointer.focus.clone().or_else(|| edit().map(Action::Control))
    }

    fn tab(&mut self, by: i32) {
        self.pointer.cues = true;
        if let Some(d) = self.dialogs.last() {
            let mut order = d.order();
            if order.is_empty() {
                return;
            }
            let next = step(order.len(), self.focused().and_then(|a| order.iter().position(|o| *o == a)), by);
            return self.focus_on(order.swap_remove(next));
        }
        let mut order: Vec<Action> = Vec::new();
        for h in &self.hits {
            let edit = matches!(h.action, Action::SearchBox | Action::TaskBox);
            if (edit || h.action.focusable()) && !order.contains(&h.action) {
                order.push(h.action.clone());
            }
        }
        if order.is_empty() {
            return;
        }
        let now = if self.view.search.focused() {
            Some(Action::SearchBox)
        } else if self.view.task_title.focused() {
            Some(Action::TaskBox)
        } else {
            self.pointer.focus.clone()
        };
        let next = step(order.len(), now.and_then(|a| order.iter().position(|o| *o == a)), by);
        let next = order.swap_remove(next);
        self.pointer.focus = None;
        self.view.due.leave();
        match next {
            Action::SearchBox => self.view.search.focus(true),
            Action::TaskBox => self.view.task_title.focus(true),
            other => {
                self.focus_window();
                self.pointer.focus = Some(other);
            }
        }
        self.invalidate_all();
    }

    // ---- Keyboard ----
    /// A key before it reaches a text box. True when it was used up.
    pub fn key(&mut self, target: HWND, key: VIRTUAL_KEY, ctrl: bool, shift: bool, alt: bool) -> bool {
        if let Some(popup) = &mut self.popup {
            let pick = popup.key(key);
            self.pick(pick);
            return true;
        }
        if alt && !matches!(key, VK_DOWN) {
            return false;
        }
        if key == VK_TAB && !ctrl {
            self.tab(if shift { -1 } else { 1 });
            return true;
        }
        if self.dialogs.is_empty() {
            self.calendar_key(target, key, ctrl, shift, alt)
        } else {
            self.dialog_key(target, key, ctrl, alt)
        }
    }

    fn dialog_key(&mut self, target: HWND, key: VIRTUAL_KEY, ctrl: bool, alt: bool) -> bool {
        let at = self.focused();
        let Some(d) = self.dialogs.last() else { return false };
        let form = d.form();
        let naming = form.is_some_and(|f| at == Some(Action::Control(f.category_name)));
        let on = if let Some(Action::Control(i)) = at { i } else { CLOSE };
        if key == VK_ESCAPE {
            if naming {
                self.act_control(form.map_or(0, |f| f.cancel_category));
            } else {
                self.cancel_dialog();
            }
            return true;
        }
        let picking = matches!(d.kind, Kind::Page(Page::Dday { .. }));
        let choices = |d: &Dialog| d.order().into_iter().filter(|a| matches!(a, Action::Choose { .. })).collect::<Vec<_>>();
        if picking && matches!(key, VK_UP | VK_DOWN) {
            let mut order = choices(d);
            if !order.is_empty() {
                let now = at.and_then(|a| order.iter().position(|o| *o == a));
                self.pointer.cues = true;
                let next = step(order.len(), now, if key == VK_DOWN { 1 } else { -1 });
                self.focus_on(order.swap_remove(next));
            }
            return true;
        }
        if target != self.hwnd {
            if key != VK_RETURN || d.edit(on).is_none_or(|e| e.multiline) {
                return false;
            }
            let what = d.enter.iter().find(|e| e.0 == on).map(|e| e.1);
            if naming {
                self.create_category();
            } else if let Some(what) = what {
                self.perform(what);
            } else if form.is_some() {
                self.submit_event();
            } else if let Some(first) = choices(d).into_iter().next().filter(|_| picking) {
                self.act(first);
            }
            return true;
        }
        if matches!(key, VK_PRIOR | VK_NEXT | VK_HOME | VK_END) && matches!(d.kind, Kind::Page(_)) {
            let Some(d) = self.dialogs.last_mut() else { return false };
            let page = d.rect().h * 2 / 3;
            let scroll = &mut d.scroll;
            match key {
                VK_PRIOR => scroll.jump(scroll.offset - page),
                VK_NEXT => scroll.jump(scroll.offset + page),
                VK_HOME => scroll.jump(0),
                _ => scroll.jump(scroll.max()),
            }
            self.invalidate_all();
            return true;
        }
        let Some(action) = at else { return false };
        if ctrl {
            return false;
        }
        let is_form = form.is_some();
        let i = match action {
            Action::Control(i) if i != CLOSE => i,
            other => {
                let go = matches!(key, VK_RETURN | VK_SPACE);
                if go {
                    self.act(other);
                }
                return go;
            }
        };
        let Some(d) = self.dialogs.last_mut() else { return false };
        let along = i32::from(matches!(key, VK_DOWN | VK_RIGHT)) - i32::from(matches!(key, VK_UP | VK_LEFT));
        match &mut d.controls[i] {
            Control::Parts(parts) => {
                let used = parts.key(key, alt);
                match used {
                    FieldKey::Ignored if key == VK_RETURN && is_form => self.submit_event(),
                    FieldKey::Ignored => return false,
                    FieldKey::Moved => self.invalidate_all(),
                    FieldKey::Changed => self.changed(i),
                    FieldKey::Open => self.open_popup(Owner::Control(i)),
                }
            }
            Control::Select(options, at) => {
                if matches!(key, VK_SPACE | VK_F4 | VK_RETURN) || alt {
                    self.open_popup(Owner::Control(i));
                } else if matches!(key, VK_UP | VK_DOWN) {
                    *at = (*at as i32 + along).clamp(0, options.len() as i32 - 1) as usize;
                    self.changed(i);
                } else {
                    return false;
                }
            }
            Control::Chip { .. } if along != 0 => {
                let chips = d.form().map(|f| f.chips.clone()).unwrap_or_default();
                let next = chips[step(chips.len(), chips.iter().position(|c| *c == i), along)];
                self.act_control(next);
                self.focus_control(next);
            }
            Control::Button { .. } if matches!(key, VK_RETURN | VK_SPACE) => self.act_control(i),
            Control::Check { .. } | Control::Chip { .. } if key == VK_SPACE => self.act_control(i),
            _ => return false,
        }
        true
    }

    fn calendar_key(&mut self, target: HWND, key: VIRTUAL_KEY, ctrl: bool, shift: bool, alt: bool) -> bool {
        let typing = target != self.hwnd;
        let due = self.pointer.focus == Some(Action::TaskDue);
        if ctrl {
            match key {
                VK_F => self.view.search.focus(true),
                VK_Z if !typing => self.undo(!shift),
                VK_Y if !typing => self.undo(false),
                VK_C if !typing => self.copy_event(),
                VK_V if !typing => self.paste_event(),
                _ => return false,
            }
            return true;
        }
        if typing {
            let (search, task) = (self.view.search.focused(), self.view.task_title.focused());
            match key {
                VK_ESCAPE if search && !self.view.search.text().is_empty() => self.view.search.set_text(""),
                VK_ESCAPE => self.focus_window(),
                VK_RETURN if task => self.add_task(),
                _ => return false,
            }
            return true;
        }
        if due {
            match self.view.due.key(key, alt) {
                FieldKey::Ignored if key == VK_RETURN => self.add_task(),
                FieldKey::Ignored => {}
                FieldKey::Open => self.open_popup(Owner::TaskDue),
                FieldKey::Moved | FieldKey::Changed => self.invalidate(self.view.inputs()),
            }
            if key != VK_ESCAPE && !matches!(key, VK_PRIOR | VK_NEXT) {
                return !matches!(key.0, 0x30..=0x39 | 0x60..=0x69);
            }
        }
        if key == VK_ESCAPE && self.drag.is_some() {
            self.cancel_drag();
            return true;
        }
        let cell = match &self.pointer.focus {
            Some(Action::Cell(day) | Action::WeekHead(day)) => Some(*day),
            _ => None,
        };
        let day = |by| cell.unwrap_or(self.view.selected).add(by);
        let go = match key {
            VK_LEFT => day(-1),
            VK_RIGHT => day(1),
            VK_UP => day(-7),
            VK_DOWN => day(7),
            VK_T => self.view.today,
            VK_PRIOR | VK_NEXT => {
                self.page(if key == VK_PRIOR { -1 } else { 1 });
                if cell.is_some() {
                    self.pointer.focus = Some(self.date_action(self.view.selected));
                }
                return true;
            }
            VK_N => {
                self.open_new(self.view.selected);
                return true;
            }
            VK_W => {
                self.open_screen(Screen::Upcoming);
                return true;
            }
            VK_D => {
                self.open_screen(Screen::Diary);
                return true;
            }
            VK_OEM_2 | VK_DIVIDE => {
                self.view.search.focus(false);
                return true;
            }
            VK_ESCAPE => {
                self.pointer.focus = None;
                self.invalidate_all();
                return true;
            }
            VK_RETURN | VK_SPACE => {
                match self.pointer.focus.clone() {
                    Some(Action::Cell(day) | Action::WeekHead(day)) => self.act(Action::CellAdd(day)),
                    Some(action) => self.act(action),
                    None if key == VK_RETURN => self.open_new(self.view.selected),
                    None => return false,
                }
                return true;
            }
            _ => return false,
        };
        // Moving with the keys takes the focus along when it is on a date.
        self.pointer.focus = cell.map(|_| self.date_action(go));
        self.jump(go);
        true
    }

    /// How a date is reached with the keyboard.
    fn date_action(&self, day: Day) -> Action {
        if self.view.week {
            Action::WeekHead(day)
        } else {
            Action::Cell(day)
        }
    }

    /// A typed character that no text box took.
    pub fn typed(&mut self, c: char) {
        if self.popup.is_some() {
            return;
        }
        match self.pointer.focus {
            Some(Action::TaskDue) => {
                if self.view.due.typed(c) {
                    self.invalidate(self.view.inputs());
                }
            }
            Some(Action::Control(i)) if i != CLOSE => {
                let control = self.dialogs.last_mut().and_then(|d| d.controls.get_mut(i));
                let taken = if let Some(Control::Parts(parts)) = control { parts.typed(c) } else { false };
                if taken {
                    self.changed(i);
                }
            }
            _ => {}
        }
    }

    // ---- Lists that drop down ----
    fn open_popup(&mut self, owner: Owner) {
        let (area, s) = (self.view.area, self.s);
        self.popup = match owner {
            Owner::TaskDue => Some(Popup::for_parts(owner, &self.view.due, self.view.due_field(), area, s)),
            Owner::Control(i) | Owner::Chip(i) => {
                let Some(d) = self.dialogs.last_mut() else { return };
                d.reveal(&Action::Control(i));
                let anchor = d.control_rect(i);
                match &d.controls[i] {
                    Control::Parts(parts) => Some(Popup::for_parts(owner, parts, anchor, area, s)),
                    Control::Select(options, at) => {
                        let labels = options.iter().map(|o| o.1.clone()).collect();
                        Some(Popup::options(owner, labels, *at, anchor, area, s))
                    }
                    Control::Chip { label, .. } => Some(Popup::options(owner, vec![format!("‘{label}’ 분류 삭제")], 0, anchor, area, s)),
                    _ => None,
                }
            }
        };
        self.invalidate_all();
    }

    fn pick(&mut self, pick: Pick) {
        let Some(popup) = &self.popup else { return };
        let owner = popup.owner;
        match pick {
            Pick::Nothing => return,
            Pick::Redraw => return self.invalidate(popup.rect.grown(px(3.0, self.s))),
            Pick::Close => {}
            Pick::Value(value) => match owner {
                Owner::TaskDue => self.view.due.set(&value),
                Owner::Control(i) | Owner::Chip(i) => {
                    if let Some(d) = self.dialogs.last_mut() {
                        d.set(i, &value);
                    }
                    self.changed(i);
                }
            },
            Pick::Option(at) => match owner {
                Owner::Control(i) => {
                    if let Some(Control::Select(_, chosen)) = self.dialogs.last_mut().map(|d| &mut d.controls[i]) {
                        *chosen = at;
                    }
                    self.changed(i);
                }
                Owner::Chip(i) => {
                    self.popup = None;
                    if let Some(Control::Chip { key, .. }) = self.dialogs.last().map(|d| &d.controls[i]) {
                        let key = key.clone();
                        self.delete_category(key);
                    }
                }
                Owner::TaskDue => {}
            },
        }
        self.popup = None;
        self.invalidate_all();
    }

    // ---- Pointer ----
    pub fn hit(&self, x: i32, y: i32) -> Option<&Hit> {
        self.hits.iter().rev().find(|h| h.rect.has(x, y))
    }

    fn repaint_hit(&self, action: Option<&Action>) {
        if let Some(h) = action.and_then(|a| self.hits.iter().rev().find(|h| h.action == *a)) {
            self.invalidate(h.repaint.grown(px(6.0, self.s)));
        }
    }

    fn bars(&mut self) -> Vec<(Bar, &mut Scroll)> {
        if let Some(d) = self.dialogs.last_mut() {
            return vec![(Bar::Dialog, &mut d.scroll)];
        }
        self.view.scrolls.iter_mut().enumerate().map(|(i, s)| (Bar::List(i), s)).collect()
    }

    pub fn moved(&mut self, x: i32, y: i32) {
        let s = self.s;
        if self.pointer_at != (x, y) {
            self.pointer_at = (x, y);
            self.clear_hint();
        }
        if self.drag.is_some() {
            self.drag_to(x, y);
            if self.drag.as_ref().is_some_and(|d| d.active) {
                return;
            }
        }
        if let Some(bar) = self.dragging {
            let mut area = None;
            for (b, scroll) in self.bars() {
                if b == bar {
                    scroll.drag(y, s);
                    area = Some(scroll.area);
                }
            }
            return area.into_iter().for_each(|a| self.invalidate(a));
        }
        if let Some(popup) = &mut self.popup {
            if popup.moved(x, y) {
                let r = popup.rect;
                self.invalidate(r);
            }
            return;
        }
        let mut tracks = Vec::new();
        let mut over = false;
        for (_, scroll) in self.bars() {
            let hover = scroll.track(s).has(x, y);
            over |= hover;
            if std::mem::replace(&mut scroll.hover, hover) != hover {
                tracks.push(scroll.track(s));
            }
        }
        tracks.into_iter().for_each(|t| self.invalidate(t));
        let hover = if over { None } else { self.hit(x, y).map(|h| h.action.clone()) };
        self.hover(hover);
    }

    fn hover(&mut self, hover: Option<Action>) {
        if hover != self.pointer.hover {
            self.repaint_hit(self.pointer.hover.as_ref());
            self.repaint_hit(hover.as_ref());
            self.pointer.hover = hover;
        }
        if self.pointer.hover.is_some() && self.hint.is_none() {
            self.timer(TIMER_HINT, 600);
        }
    }

    fn clear_hint(&mut self) {
        self.stop_timer(TIMER_HINT);
        if self.hint.take().is_some() {
            self.invalidate_all();
        }
    }

    /// Explains what is under the pointer.
    pub fn hint_for(&self, action: &Action) -> Option<String> {
        let week = self.view.week;
        let words = match action {
            Action::Window(WindowButton::Close) => "트레이로 숨기기",
            Action::Window(WindowButton::Minimize) => "최소화",
            Action::Window(WindowButton::Maximize) if self.view.maximized => "이전 크기로",
            Action::Window(WindowButton::Maximize) => "최대화",
            Action::Open(Screen::Settings) => "설정 및 백업",
            Action::Open(Screen::Tour) => "퀵투어 다시 보기",
            Action::Open(Screen::Pets) => "고양이 부르기",
            Action::Open(Screen::Focus) => return Some(self.focus_hint()),
            Action::Open(Screen::Notes) => "스티커 메모",
            Action::Open(Screen::Overdue) => "지나간 미완료 일정을 오늘로 옮기거나 완료해요",
            Action::AddEvent => "일정 추가 (N)",
            Action::Page(by) => match (week, *by > 0) {
                (true, true) => "다음 주",
                (true, false) => "이전 주",
                (false, true) => "다음 달",
                (false, false) => "이전 달",
            },
            Action::Week(true) => "주간 보기 · 시간대별로 한 주 보기",
            Action::Week(false) => "월간 보기",
            Action::CellAdd(_) | Action::WeekStrip(_) => "일정 추가",
            Action::CellHoliday(day) => return self.view.holiday_hint(*day),
            Action::CellMore(_) => "이 날짜의 일정 모두 보기",
            Action::WeekHead(day) => return Some(self.view.holiday_hint(*day).unwrap_or_else(|| calendar::format_day(*day))),
            Action::DayAdd => "선택 날짜에 일정 추가",
            Action::TaskAdd => "할 일 추가",
            Action::Task { part: Part::Body, .. } => "달력으로 끌어 일정을 만들 수 있어요",
            Action::Event { place, id, start, part } => {
                let e = self.view.state.events.iter().find(|e| e.id == *id)?;
                match (part, place) {
                    (Part::Body, Place::Panel) => "끌어서 다른 날짜나 할 일로 옮길 수 있어요",
                    (Part::Body, Place::Search) => return None,
                    (Part::Body, _) if e.start_time.is_empty() => return Some(e.title.clone()),
                    (Part::Body, _) if e.end_time.is_empty() => return Some(format!("{} · {}", e.title, e.start_time)),
                    (Part::Body, _) => return Some(format!("{} · {}–{}", e.title, e.start_time, e.end_time)),
                    (Part::Check, _) if e.repeat == "none" => "일정 완료",
                    (Part::Check, _) => "이 회차만 완료",
                    (Part::Flag, _) if e.pinned && (e.repeat == "none" || e.pinned_date == *start) => "다시 누르면 D-day 선택 해제",
                    (Part::Flag, _) => "이 일정을 D-day로 선택",
                    (Part::Trash, _) => "일정 삭제",
                    (Part::Today, _) => "이 일정을 오늘로 옮기기",
                }
            }
            _ => return None,
        };
        Some(words.into())
    }

    fn focus_hint(&self) -> String {
        match crate::focus::left() {
            Some(left) => format!("집중 모드 · {left} 남음"),
            None => "집중 모드 · 펫이 낮잠을 자고 잡담을 쉬어요".into(),
        }
    }

    pub fn left(&mut self) {
        for (_, scroll) in self.bars() {
            scroll.hover = false;
        }
        self.clear_hint();
        self.hover(None);
        self.stop_timer(TIMER_HINT);
    }

    /// True when the pointer should be captured until the button is released.
    pub fn pressed(&mut self, x: i32, y: i32) -> bool {
        let s = self.s;
        self.clear_hint();
        if self.tip.take().is_some() {
            self.invalidate_all();
        }
        if let Some(popup) = &mut self.popup {
            let pick = if popup.rect.has(x, y) { popup.clicked(x, y) } else { Pick::Close };
            self.pick(pick);
            return false;
        }
        let mut grabbed = None;
        for (bar, scroll) in self.bars() {
            if scroll.track(s).has(x, y) {
                let thumb = scroll.thumb(s);
                if (y as f32) < thumb.y {
                    scroll.jump(scroll.offset - scroll.area.h);
                } else if y as f32 > thumb.y + thumb.h {
                    scroll.jump(scroll.offset + scroll.area.h);
                } else {
                    scroll.target = None;
                    scroll.grab = Some((y, scroll.offset));
                    grabbed = Some(bar);
                }
                let area = scroll.area;
                self.invalidate(area);
                self.dragging = grabbed;
                return grabbed.is_some();
            }
        }
        let action = self.hit(x, y).map(|h| h.action.clone());
        if self.pointer.cues || self.pointer.focus.is_some() {
            self.pointer.cues = false;
            self.pointer.focus = None;
            self.invalidate_all();
        }
        // Fields react when the button goes down, everything else when it comes up over the same thing.
        match &action {
            Some(Action::TaskDue | Action::TaskDueIcon) => {
                self.focus_window();
                self.pointer.focus = Some(Action::TaskDue);
                if self.view.due.click(self.view.due_field(), x, s, true) {
                    self.open_popup(Owner::TaskDue);
                }
                self.invalidate(self.view.inputs());
            }
            Some(Action::Control(i) | Action::ControlIcon(i)) if *i != CLOSE => {
                let i = *i;
                let Some(d) = self.dialogs.last_mut().filter(|d| d.enabled(i)) else { return false };
                let r = d.control_rect(i);
                let opens = match &mut d.controls[i] {
                    Control::Parts(parts) => parts.click(r, x, s, false),
                    Control::Select(..) => true,
                    _ => false,
                };
                if !matches!(d.controls[i], Control::Edit(_)) {
                    self.focus_control(i);
                }
                if opens {
                    self.open_popup(Owner::Control(i));
                }
            }
            Some(Action::Window(_) | Action::ToastAction(_) | Action::ToastClose(_) | Action::ToastBody(_)) => {}
            _ if self.dialogs.is_empty() => self.focus_window(),
            _ => {}
        }
        self.repaint_hit(action.as_ref());
        if let Some(action) = &action {
            self.hold(action, x, y);
        }
        self.pointer.press = action;
        self.pointer.press.is_some() && self.popup.is_none()
    }

    pub fn released(&mut self, x: i32, y: i32) {
        if self.dragging.take().is_some() {
            for (_, scroll) in self.bars() {
                scroll.grab = None;
            }
            return self.invalidate_all();
        }
        let slot = self.drag.as_ref().and_then(|d| if let Held::Hours(day, from) = d.held { Some((day, from)) } else { None });
        if self.dropped() {
            return self.moved(x, y);
        }
        let Some(pressed) = self.pointer.press.take() else { return };
        self.repaint_hit(Some(&pressed));
        if self.popup.is_none() && self.hit(x, y).is_some_and(|h| h.action == pressed) {
            // The second click on an empty hour adds an hour there.
            if let Some((day, from)) = slot.filter(|(day, _)| *day == self.view.selected) {
                return self.open_filled(day, day, Some((snap(from), snap(from) + 60)), "");
            }
            self.act(pressed);
        }
    }

    pub fn cursor(&self, x: i32, y: i32) -> PCWSTR {
        if self.popup.as_ref().is_some_and(|p| p.rect.has(x, y)) {
            return IDC_HAND;
        }
        match self.hit(x, y).map(|h| &h.action) {
            Some(Action::SearchBox | Action::TaskBox) => IDC_IBEAM,
            Some(Action::Control(i)) => match self.dialogs.last().and_then(|d| d.controls.get(*i)) {
                Some(Control::Edit(_)) => IDC_IBEAM,
                Some(Control::Parts(_)) => IDC_ARROW,
                _ => IDC_HAND,
            },
            Some(Action::ToastBody(_) | Action::Task { part: Part::Body, .. }) | None => IDC_ARROW,
            Some(_) => IDC_HAND,
        }
    }

    pub fn menu(&mut self, x: i32, y: i32) {
        let Some(Action::Control(i)) = self.hit(x, y).map(|h| h.action.clone()) else { return };
        if self.dialogs.last().is_some_and(|d| matches!(d.controls.get(i), Some(Control::Chip { .. }))) {
            self.open_popup(Owner::Chip(i));
        }
    }

    pub fn wheel(&mut self, x: i32, y: i32, delta: i32) {
        if let Some(popup) = &mut self.popup {
            if popup.rect.has(x, y) {
                popup.wheel(x, y, delta);
                let r = popup.rect;
                self.invalidate(r);
            }
            return;
        }
        let pixels = -f64::from(delta) / 120.0 * 100.0 * f64::from(self.s);
        let moving = self.bars().into_iter().any(|(_, scroll)| scroll.area.has(x, y) && scroll.glide(pixels));
        if moving && self.glide.is_none() {
            self.glide = Some(Instant::now());
            self.timer(TIMER_GLIDE, 10);
        }
    }

    fn step_glide(&mut self) {
        let Some(last) = self.glide.replace(Instant::now()) else { return };
        let ms = last.elapsed().as_secs_f64() * 1000.0;
        let (mut moving, mut areas) = (false, Vec::new());
        for (_, scroll) in self.bars() {
            if scroll.target.is_some() {
                moving |= scroll.step(ms);
                areas.push(scroll.area);
            }
        }
        areas.into_iter().for_each(|a| self.invalidate(a));
        if !moving {
            self.glide = None;
            self.stop_timer(TIMER_GLIDE);
        }
    }

    // ---- Notifications ----
    pub fn ticked(&mut self, id: usize) {
        match id {
            TIMER_CLOCK => self.tick_clock(),
            TIMER_GLIDE => self.step_glide(),
            TIMER_SEARCH => {
                self.stop_timer(id);
                self.apply_search();
            }
            TIMER_DRAFT => self.store_draft(),
            TIMER_BACKUP => self.check_backup(),
            TIMER_HINT => {
                self.stop_timer(id);
                let words = self.pointer.hover.as_ref().filter(|_| self.popup.is_none()).and_then(|a| self.hint_for(a));
                if let Some(words) = words {
                    self.hint = Some((words, self.pointer_at));
                    self.invalidate_all();
                }
            }
            TIMER_TIP => {
                self.stop_timer(id);
                self.tip = None;
                self.invalidate_all();
            }
            _ => self.close_toast((id - TIMER_TOAST.min(id)) as u64),
        }
    }

    /// The text in one of our boxes changed.
    pub fn text_changed(&mut self, edit: HWND) {
        if edit == self.view.search.hwnd {
            if self.view.state.events.len() >= 1000 {
                self.timer(TIMER_SEARCH, 120);
            } else {
                self.apply_search();
            }
        } else if let Some(d) = self.dialogs.last_mut().filter(|d| d.edits().any(|e| e.hwnd == edit)) {
            if let Kind::Page(Page::Dday { .. }) = d.kind {
                d.scroll.jump(0);
                d.sync_page(&self.view);
                return self.arrange();
            }
            let minutes = d.settings_form().and_then(|f| d.edit(f.minutes)).is_some_and(|e| e.hwnd == edit);
            if let Some(f) = d.settings_form_mut() {
                f.speech_dirty |= minutes;
                return;
            }
            self.timer(TIMER_DRAFT, 300);
            // A note grows with its text.
            if self.dialogs.last().is_some_and(|d| d.edits().any(|e| e.hwnd == edit && e.multiline)) {
                let before = self.dialogs.last().map(Dialog::rect);
                let (area, s) = (self.view.area, self.s);
                if let Some(d) = self.dialogs.last_mut() {
                    d.layout(area, s);
                }
                if before != self.dialogs.last().map(Dialog::rect) {
                    self.invalidate_all();
                } else if let Some(r) = before {
                    self.invalidate(r);
                }
            }
        }
    }

    /// Whether something drawn, not a text box, has the keyboard.
    pub fn has_focus(&self) -> bool {
        self.pointer.focus.is_some()
    }
    pub fn text_focused(&mut self) {
        if self.pointer.focus.take().is_some() {
            self.invalidate_all();
        }
    }

    /// For tests: what is shown.
    pub fn describe(&self) -> Value {
        let mut origin = POINT::default();
        let _ = unsafe { windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut origin) };
        let grid = self.view.grid().moved(origin.x, origin.y);
        let dialogs: Vec<Value> = self
            .dialogs
            .iter()
            .map(|d| match (&d.kind, d.form()) {
                (_, Some(f)) => {
                    let time = |i| if d.checked(f.all_day) { String::new() } else { d.value(i) };
                    json!({"kind": "event", "heading": d.heading, "title": d.value(f.title), "start": d.value(f.start),
                        "end": d.value(f.end), "startTime": time(f.start_time), "endTime": time(f.end_time)})
                }
                (Kind::Page(page), _) => {
                    json!({"kind": page.name(), "heading": d.heading, "texts": d.texts(), "controls": d.describe_controls(),
                        "scroll": d.scroll.offset, "scrollMaximum": d.scroll.max()})
                }
                _ => json!({"kind": "ask", "heading": d.heading, "texts": d.texts()}),
            })
            .collect();
        let target =
            |h: &Hit| json!({"action": format!("{:?}", h.action), "x": h.rect.x, "y": h.rect.y, "width": h.rect.w, "height": h.rect.h});
        json!({
            "targets": self.hits.iter().map(target).collect::<Vec<_>>(), "popup": self.popup.as_ref().map(|p| [p.rect.x, p.rect.y, p.rect.w, p.rect.h]),
            "selected": self.view.selected.key(), "month": self.view.month.key()[..7], "weekView": self.view.week,
            "searchFocused": self.view.search.focused(), "searchText": self.view.search.text(),
            "rows": self.view.cells().len() / 7,
            "grid": {"x": grid.x, "y": grid.y, "width": grid.w, "height": grid.h},
            "dialogs": dialogs, "events": self.view.state.events.len(), "tasks": self.view.state.tasks.len(),
            "toasts": self.toasts.iter().map(|t| &t.title).collect::<Vec<_>>(),
            "toastDetails": self.toasts.iter().map(|t| &t.detail).collect::<Vec<_>>(), "scale": self.s,
            "focus": self.pointer.focus.as_ref().map(|a| format!("{a:?}")), "focusMode": self.view.focus_on,
        })
    }

    /// The part of the picture 4.x captures: everything inside the paper margin.
    pub fn capture_area(&self) -> Rect {
        let (w, h) = self.canvas.size();
        Rect::new(0, 0, w, h).grown(-px(MARGIN, self.s))
    }
}

/// The next place in a ring of `count`; without a current one, the first or last.
fn step(count: usize, now: Option<usize>, by: i32) -> usize {
    match now {
        Some(i) => (i as i32 + by).rem_euclid(count.max(1) as i32) as usize,
        None if by > 0 => 0,
        None => count.saturating_sub(1),
    }
}

//! The desktop widget: a small month, the D-day and one day's schedules.
use crate::app::Goto;
use crate::canvas::{Align, Area, Color, Rect, WHITE};
use crate::host;
use crate::menu::Menu;
use crate::panel::{self, point, pt, resize_edge, small_button, Face, Panel};
use crate::shell;
use crate::text;
use crate::theme::*;
use crate::timer::Timer;
use crate::ui::{Action, Painter};
use petcalendar_core::alarms::backup;
use petcalendar_core::calendar::{self, compare_titles, format_day, month_range, Filter, WEEKDAYS};
use petcalendar_core::date::Day;
use petcalendar_core::model::{Occurrence, State};
use petcalendar_core::rules::{self, done};
use petcalendar_core::store::{to_json, write_atomic};
use petcalendar_core::{zone, AppError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const MIN: (i32, i32) = (340, 480);
const MOST_ROWS: usize = 200;
const TITLE: &str = "펫 캘린더 · 바탕화면 위젯";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub enabled: bool,
    pub topmost: bool,
    pub locked: bool,
    pub show_dday: bool,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { enabled: false, topmost: false, locked: false, show_dday: true, x: -1, y: -1, width: 380, height: 590 }
    }
}

struct Widget {
    panel: Panel,
    path: PathBuf,
    settings: Settings,
    selected: Day,
    month: Day,
    today: Day,
    scroll: Scroll,
    glide: Option<(Timer, Instant)>,
    save: Option<Timer>,
    _clock: Timer,
    menu_open: bool,
}

thread_local! {
    static WIDGET: RefCell<Option<Widget>> = const { RefCell::new(None) };
}

fn with<T>(work: impl FnOnce(&mut Widget) -> T) -> Option<T> {
    WIDGET.with(|w| w.try_borrow_mut().ok()?.as_mut().map(work))
}

/// The parts of the widget from top to bottom.
struct Places {
    header: Rect,
    grid: Rect,
    dday: Rect,
    day: Rect,
    agenda: Rect,
}

/// Schedules of a day, what is still to be done first.
fn rows(state: &State, day: Day) -> Vec<Occurrence> {
    let key = day.key();
    let mut rows = rules::occurrences_unsorted(&state.events, &key, &key);
    let end = |o: &Occurrence| if o.event.end_time.is_empty() { "99:99".to_owned() } else { o.event.end_time.clone() };
    let order = |o: &Occurrence| (done(&o.event, &o.start_date), o.event.start_time.is_empty(), o.event.start_time.clone(), end(o));
    rows.sort_by(|a, b| {
        let titles = || compare_titles(&a.event.title, &b.event.title);
        order(a).cmp(&order(b)).then_with(titles).then_with(|| a.start_date.cmp(&b.start_date))
    });
    rows
}

impl Widget {
    fn weeks(&self) -> i32 {
        month_range(self.month).1 / 7
    }

    fn places(&self) -> Places {
        let (size, s) = (self.panel.size(), self.panel.s);
        let p = |v: f32| px(v, s);
        let inner = size.grown(-p(12.0));
        let dday = if self.settings.show_dday { p(54.0) } else { 0 };
        let weeks = self.weeks() as f32;
        let free = inner.h - p(40.0) - dday - p(42.0) - p(64.0);
        let grid = p(26.0 + weeks * 28.0).max(p(26.0 + weeks * 34.0).min(free));
        let mut y = inner.y;
        let mut take = |h: i32| {
            let r = Rect::new(inner.x, y, inner.w, h);
            y += h;
            r
        };
        let (header, grid, dday, day) = (take(p(40.0)), take(grid), take(dday), take(p(42.0)));
        let agenda = Rect::ltrb(inner.x, day.bottom(), inner.right(), inner.bottom());
        let grid = Rect::ltrb(grid.x, grid.y + p(4.0), grid.right(), grid.bottom() - p(6.0));
        let dday = if dday.h == 0 { dday } else { Rect::ltrb(dday.x, dday.y + p(3.0), dday.right(), dday.bottom() - p(3.0)) };
        Places { header, grid, dday, day, agenda }
    }

    /// Dates of the grid with their cells.
    fn cells(&self, grid: Rect) -> Vec<(Day, Rect)> {
        let (first, count) = month_range(self.month);
        let top = grid.y + px(24.0, self.panel.s);
        let weeks = count / 7;
        let x = |i: i32| grid.x + grid.w * i / 7;
        let y = |i: i32| top + (grid.bottom() - top) * i / weeks;
        (0..count).map(|i| (first.add(i), Rect::ltrb(x(i % 7), y(i / 7), x(i % 7 + 1), y(i / 7 + 1)))).collect()
    }

    fn paint(&mut self) {
        let state = shell::state();
        let (places, rows) = (self.places(), rows(&state, self.selected));
        let cells = self.cells(places.grid);
        let (month, selected, today) = (self.month, self.selected, self.today);
        let s = self.panel.s;
        let p = |v: f32| px(v, s);
        let content =
            if rows.is_empty() { 0 } else { rows.len().min(MOST_ROWS) as i32 * p(71.0) + if rows.len() > MOST_ROWS { p(34.0) } else { 0 } };
        self.scroll.place(places.agenda, content);
        let scroll = self.scroll;
        self.panel.paint(&state.settings, |g, size| {
            Panel::paper(g, size, 14.0);
            // Header.
            let h = places.header;
            let mut x = h.right();
            let icon = |name| Face::Icon(name);
            let buttons = [
                (32.0, icon("close"), "close"),
                (32.0, icon("settings"), "settings"),
                (32.0, icon("plus"), "memo"),
                (34.0, icon("right"), "next"),
                (48.0, Face::Words("오늘"), "today"),
                (34.0, icon("left"), "prev"),
            ];
            for (w, face, name) in buttons {
                x -= p(w);
                small_button(g, Action::Item(name), face, Rect::new(x + p(2.0), h.y + p(3.0), p(w) - p(4.0), h.h - p(6.0)));
            }
            let title = format!("{}년 {}월", month.year(), month.month());
            g.g.label(&title, pt(s, 15.0, 700, &title), Rect::ltrb(h.x, h.y, x, h.bottom()), INK, Align::Left);
            paint_grid(g, &state, &cells, places.grid, (month, selected, today));
            if places.dday.h > 0 {
                paint_dday(g, &state, places.dday, today);
            }
            let d = places.day;
            let add = Rect::new(d.right() - p(84.0), d.y + p(3.0), p(82.0), d.h - p(6.0));
            let day = format_day(selected);
            g.g.label(&day, pt(s, 10.0, 700, &day), Rect::ltrb(d.x, d.y, add.x - p(4.0), d.bottom()), INK, Align::Left);
            small_button(g, Action::Item("add"), Face::Main("일정"), add);
            paint_agenda(g, &rows, &scroll);
        });
    }

    fn select(&mut self, day: Day) {
        if self.selected != day {
            self.scroll.jump(0);
        }
        self.selected = day;
        self.month = day.first_of_month();
        self.panel.invalidate();
    }

    fn persist(&mut self) {
        self.save = None;
        let r = self.panel.rect();
        (self.settings.x, self.settings.y, self.settings.width, self.settings.height) = (r.x, r.y, r.w, r.h);
        self.write();
    }
    fn write(&self) {
        let old = self.path.exists().then(|| backup(&self.path));
        if let Err(e) = write_atomic(&self.path, &to_json(&self.settings), old.as_deref()) {
            shell::log(&format!("widget.json: {e}"));
        }
    }

    /// Where the saved size and place fit now.
    fn restored(&self) -> Rect {
        let (v, s) = (&self.settings, self.panel.s);
        if v.x == -1 && v.y == -1 {
            let area = panel::primary_area();
            let (w, h) = (px(380.0, s).min(area.w), px(590.0, s).min(area.h));
            return fit(Rect::new(area.right() - w - px(20.0, s), area.y + px(24.0, s), w, h), area, s);
        }
        let r = Rect::new(v.x, v.y, v.width, v.height);
        fit(r, panel::area_of(r).unwrap_or_else(panel::primary_area), s)
    }

    fn show_now(&mut self) {
        let r = self.restored();
        self.panel.place(r);
        self.panel.sync_scale();
        self.panel.shape(14.0);
        self.pin();
        let _ = unsafe { ShowWindow(self.panel.hwnd, SW_SHOWNOACTIVATE) };
        self.panel.invalidate();
    }

    fn pin(&self) {
        let after = if self.settings.topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let _ = unsafe { SetWindowPos(self.panel.hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }

    fn inspect(&self) -> Value {
        let r = self.panel.rect();
        let row = |o: &Occurrence| json!({"id": o.event.id, "key": o.key, "title": o.event.title, "done": done(&o.event, &o.start_date)});
        let rows: Vec<Value> = rows(&shell::state(), self.selected).iter().map(row).collect();
        json!({"settingsMenuVisible": self.menu_open, "enabled": self.settings.enabled, "visible": self.panel.visible(),
            "showDday": self.settings.show_dday, "topmost": self.settings.topmost, "locked": self.settings.locked,
            "x": r.x, "y": r.y, "width": r.w, "height": r.h, "selected": self.selected.key(), "month": self.month.key()[..7],
            "rows": rows, "window": self.panel.hwnd.0 as i64})
    }

    fn layout(&self) -> Value {
        let (origin, s) = (self.panel.rect(), self.panel.s);
        let cell = |(day, r): &(Day, Rect)| json!({"date": day.key(), "x": r.x, "y": r.y, "width": r.w, "height": r.h});
        let control = |h: &crate::ui::Hit| {
            let name = if let Action::Item(name) = h.action { name.to_owned() } else { format!("{:?}", h.action) };
            json!({"name": name, "x": h.rect.x, "y": h.rect.y, "width": h.rect.w, "height": h.rect.h,
                "screenX": h.rect.x + origin.x, "screenY": h.rect.y + origin.y})
        };
        let cells: Vec<Value> = self.cells(self.places().grid).iter().map(cell).collect();
        json!({"dpi": (s * 96.0) as i32, "weeks": self.weeks(), "scrollOffset": self.scroll.offset,
            "scrollMaximum": self.scroll.max(), "calendar": cells, "controls": self.panel.hits.iter().map(control).collect::<Vec<_>>(),
            "horizontalScroll": false})
    }

    fn tip(&self, action: &Action) -> Option<String> {
        let state = shell::state();
        Some(match action {
            Action::Item(name) => match *name {
                "prev" => "이전 달".into(),
                "today" => "오늘로 이동".into(),
                "next" => "다음 달".into(),
                "memo" => "스티커 메모 추가".into(),
                "settings" => "위젯 설정".into(),
                "close" => "위젯 닫기".into(),
                "add" => "선택 날짜에 일정 추가".into(),
                "empty" => "빈 공간을 더블클릭하면 전체 캘린더가 열립니다.".into(),
                "dday" => calendar::dday_target(&state, self.today).map_or("눌러서 D-day 일정을 선택하세요.".into(), |o| {
                    format!("{} · {}", rules::dday(&o.start_date, &self.today.key()), o.event.title)
                }),
                _ => return None,
            },
            Action::Row(i) => {
                let rows = rows(&state, self.selected);
                let e = &rows.get(*i)?.event;
                let time = match (e.start_time.is_empty(), e.end_time.is_empty()) {
                    (true, _) => "종일".to_owned(),
                    (_, true) => e.start_time.clone(),
                    _ => format!("{} – {}", e.start_time, e.end_time),
                };
                format!("{time} · {}", e.title)
            }
            _ => return None,
        })
    }

    fn step(&mut self) {
        let Some((_, last)) = &mut self.glide else { return };
        let ms = last.elapsed().as_secs_f64() * 1000.0;
        *last = Instant::now();
        if !self.scroll.step(ms) {
            self.glide = None;
        }
        self.panel.invalidate();
    }
}

/// Keeps a widget within a working area and at least as large as it has to be, if there is room.
fn fit(r: Rect, area: Rect, s: f32) -> Rect {
    let w = r.w.clamp(px(MIN.0 as f32, s), px(1000.0, s)).min(area.w);
    let h = r.h.clamp(px(MIN.1 as f32, s), px(1400.0, s)).min(area.h);
    Rect::new(r.x.clamp(area.x, area.right() - w), r.y.clamp(area.y, area.bottom() - h), w, h)
}

fn paint_grid(p: &mut Painter, state: &State, cells: &[(Day, Rect)], grid: Rect, (month, selected, today): (Day, Day, Day)) {
    let s = p.s;
    let days = calendar::index(state, &Filter::default(), cells[0].0, cells.len() as i32);
    for (i, name) in WEEKDAYS.iter().enumerate() {
        let r = Rect::new(cells[i].1.x, grid.y, cells[i].1.w, px(22.0, s));
        let color = match i {
            0 => SUNDAY,
            6 => SATURDAY,
            _ => MUTED,
        };
        p.g.text(name, pt(s, 9.0, 400, ""), r, color, Align::Center);
    }
    p.g.rect(Rect::new(grid.x, grid.y + px(23.0, s), grid.w, px(1.0, s)), LINE);
    for ((day, r), events) in cells.iter().zip(&days) {
        let action = Action::Cell(*day);
        let a = r.f().grown(-s);
        if *day == selected {
            p.g.boxed(a, 7.0 * s, Color(0xfff1d1), if *day == today { ORANGE } else { Color(0xe6b259) }, s);
        } else if p.hover(&action) {
            p.g.fill(a, 7.0 * s, Color(0xf9f3e7));
        }
        let outside = day.first_of_month() != month;
        let mut ink = if outside { Color(0xb7ad9c) } else { weekday_color(day.weekday()) };
        let dot = !events.is_empty();
        let label = day.day().to_string();
        let up = if dot { px(4.0, s) } else { 0 };
        let number = Rect::new(r.x, r.y, r.w, r.h - up);
        if *day == today {
            let d = (23.0 * s).min(number.h as f32 - 4.0 * s);
            let circle = Area::new(r.x as f32 + (r.w as f32 - d) / 2.0, number.y as f32 + (number.h as f32 - d) / 2.0, d, d);
            p.g.ellipse(circle, ORANGE);
            ink = WHITE;
        }
        p.g.text(&label, pt(s, 9.0, if *day == today { 700 } else { 400 }, ""), number, ink, Align::Center);
        if dot {
            let d = 3.0 * s;
            let at = Area::new(r.x as f32 + (r.w as f32 - d) / 2.0, r.bottom() as f32 - 6.0 * s, d, d);
            p.g.ellipse(at, if outside { Color(0xd8cbb4) } else { p.category(&events[0].event.category) });
        }
        p.hit(action, *r);
    }
}

fn paint_dday(p: &mut Painter, state: &State, r: Rect, today: Day) {
    let (s, action) = (p.s, Action::Item("dday"));
    let hover = p.hover(&action);
    let target = calendar::dday_target(state, today);
    let (fill, border) = match (&target, hover) {
        (Some(_), true) => (0xffe4eb, 0xe5adbc),
        (Some(_), false) => (0xffedf2, 0xe5adbc),
        (None, true) => (0xf9ecd6, LINE.0),
        (None, false) => (0xfff9ee, LINE.0),
    };
    p.boxed(r, 8.0, Color(fill), Color(border));
    let (badge, words) = match &target {
        Some(o) => (rules::dday(&o.start_date, &today.key()), o.event.title.clone()),
        None => ("D-DAY".into(), "눌러서 중요한 일정 선택".into()),
    };
    let f = pt(s, 11.0, 700, &badge);
    let w = text::width(&badge, f);
    p.g.text(&badge, f, Rect::new(r.x + px(12.0, s), r.y, w + 2, r.h), Color(0x9e4f68), Align::Left);
    let rest = Rect::ltrb(r.x + px(24.0, s) + w, r.y, r.right() - px(10.0, s), r.bottom());
    p.g.label(&words, pt(s, 10.0, 400, &words), rest, if target.is_some() { INK } else { MUTED }, Align::Left);
    p.ring(&action, r.f().grown(-3.0 * s), 6.0 * s);
    p.hit(action, r);
}

fn paint_agenda(p: &mut Painter, rows: &[Occurrence], scroll: &Scroll) {
    let (s, area) = (p.s, scroll.area);
    let q = |v: f32| px(v, s);
    p.hit(Action::Item("empty"), area);
    if rows.is_empty() {
        let words = "아직은 비어 있는 하루\n새로운 계획을 하나 적어볼까요?";
        let f = pt(s, 10.0, 400, "");
        let r = Rect::new(area.x, area.y + (area.h - q(12.0) - 2 * f.height) / 2, area.w, 0);
        p.g.paragraph(words, f, r, f.height as f32, MUTED, Align::Center);
        return;
    }
    p.push(area, -scroll.offset);
    let w = area.w - if scroll.needed() { q(18.0) } else { 0 } - q(3.0);
    for (i, o) in rows.iter().take(MOST_ROWS).enumerate() {
        let e = &*o.event;
        let r = Rect::new(area.x, area.y + i as i32 * q(71.0), w, q(64.0));
        if !p.g.shows(r) {
            continue;
        }
        let (body, check) = (Action::Row(i), Action::RowCheck(i));
        let (finished, hover) = (done(e, &o.start_date), p.hover(&body) || p.hover(&check));
        let fill = match (finished, hover) {
            (true, true) => Color(0xe3eadc),
            (true, false) => Color(0xedf1e8),
            (false, true) => Color(0xfff8e9),
            (false, false) => CARD,
        };
        let color = p.category(&e.category);
        p.boxed(r, 8.0, fill, LINE);
        p.push(Rect::new(r.x, r.y, q(4.0), r.h), 0);
        p.g.corners(r.f(), [8.0 * s; 4], color);
        p.g.corners(Area::new(r.x as f32 + 3.0 * s, r.y as f32 + s, r.w as f32, r.h as f32 - 2.0 * s), [3.0 * s, 0.0, 0.0, 3.0 * s], fill);
        p.pop();
        let tick = Rect::new(r.x + q(11.0), r.y + q(20.0), q(24.0), q(24.0));
        let square = Area::new(tick.x as f32 + 4.0 * s, tick.y as f32 + 4.0 * s, 16.0 * s, 16.0 * s);
        check_box(p.g, square, 5.0 * s, finished, p.hover(&check), s);
        let time = match (e.start_time.is_empty(), e.end_time.is_empty()) {
            (true, _) => "종일".to_owned(),
            (_, true) => e.start_time.clone(),
            _ => format!("{} – {}", e.start_time, e.end_time),
        };
        let name = calendar::category_name(&shell::state().settings, &e.category).to_owned();
        let small = pt(s, 9.0, 400, "");
        let name_w = text::width(&name, small).min(q(90.0));
        let line = Rect::new(r.x + q(40.0), r.y + q(7.0), r.w - q(56.0) - name_w, q(18.0));
        p.g.label(&time, small, line, MUTED, Align::Left);
        p.g.label(&name, small, Rect::new(r.right() - q(10.0) - name_w, line.y, name_w, line.h), color, Align::Right);
        let title = text::font(s, 12.0, 700, text::Face::Ui, finished, &e.title);
        let at = Rect::new(r.x + q(40.0), r.y + q(29.0), r.w - q(50.0), q(24.0));
        p.g.label(&e.title, title, at, if finished { Color(0x7b7060) } else { INK }, Align::Left);
        p.ring(&body, r.f().grown(-3.0 * s), 6.0 * s);
        p.ring(&check, square, 5.0 * s);
        p.hit(body, r);
        p.hit(check, tick);
    }
    if rows.len() > MOST_ROWS {
        let r = Rect::new(area.x, area.y + MOST_ROWS as i32 * q(71.0), w, q(34.0));
        let action = Action::Item("more");
        p.boxed(r, 8.0, if p.hover(&action) { HOVER } else { CARD }, INK);
        p.g.text(&format!("전체 {}개 일정 보기", rows.len()), pt(s, 10.0, 400, ""), r, INK, Align::Center);
        p.hit(action, r);
    }
    p.pop();
    scroll.paint(p.g, s);
}

// ---- What it does ----
fn open(to: Goto) {
    host::run_soon(move || {
        host::show();
        host::send(move |app| app.go_to(to));
    });
}

fn act(action: Action, twice: bool) {
    match action {
        Action::Cell(day) => {
            if with(|w| std::mem::replace(&mut w.selected, day) == day && twice) == Some(true) {
                open(Goto::New(day.key()));
            }
            with(|w| w.select(day));
        }
        Action::Row(i) => {
            if let Some(o) = with(|w| rows(&shell::state(), w.selected).into_iter().nth(i)).flatten() {
                open(Goto::Event(o.event.id.clone(), o.start_date.clone()));
            }
        }
        Action::RowCheck(i) => {
            if let Some(o) = with(|w| rows(&shell::state(), w.selected).into_iter().nth(i)).flatten() {
                complete(&o);
            }
        }
        Action::Item(name) => click(name, twice),
        _ => {}
    }
}

fn click(name: &str, twice: bool) {
    let day = with(|w| w.selected).unwrap_or_else(zone::today);
    let page = |by| {
        with(|w| {
            let month = w.month.add_months(by);
            w.select(month);
        });
    };
    match name {
        "prev" => page(-1),
        "next" => page(1),
        "today" => {
            with(|w| w.select(zone::today()));
        }
        "close" => hide(),
        "memo" => {
            let near = with(|w| w.panel.rect());
            crate::notes::request(near);
        }
        "settings" => settings_menu(),
        "add" => open(Goto::New(day.key())),
        "dday" => open(match calendar::dday_target(&shell::state(), zone::today()) {
            Some(o) => Goto::Event(o.event.id.clone(), o.start_date.clone()),
            None => Goto::Dday,
        }),
        "more" => open(Goto::Day(day.key())),
        "empty" if twice => open(Goto::Day(day.key())),
        _ => {}
    }
}

fn settings_menu() {
    let Some((at, now)) = with(|w| {
        w.menu_open = true;
        let r = w.panel.rect();
        let button = w.panel.hits.iter().find(|h| h.action == Action::Item("settings")).map(|h| h.rect).unwrap_or_default();
        ((r.x + button.x, r.y + button.bottom()), w.settings.clone())
    }) else {
        return;
    };
    Menu::new()
        .check("항상 위에", now.topmost, move || configure(Some(!now.topmost), None, None))
        .check("위치 고정", now.locked, move || configure(None, Some(!now.locked), None))
        .check("D-day 표시", now.show_dday, move || configure(None, None, Some(!now.show_dday)))
        .show(with(|w| w.panel.hwnd), at, false);
    with(|w| w.menu_open = false);
}

/// Marks a schedule as done, or not. A failure is told here when the calendar cannot show it.
fn complete(o: &Occurrence) {
    let (id, day) = (o.event.id.clone(), o.start_date.clone());
    host::send(move |app| {
        app.toggle_then(id, day, |app, saved| {
            let error = app.last_error();
            if !saved && !app.on_screen() {
                app.later(move || {
                    panel::message_box(&format!("완료 상태를 저장하지 못했습니다.\n{error}"), TITLE, MB_OK | MB_ICONWARNING);
                });
            }
        });
    });
}

fn notify() {
    host::send(|app| app.outside_changed());
}

pub fn start(dir: &Path) {
    let path = dir.join("widget.json");
    let settings = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_else(|e| {
            shell::log(&format!("widget.json: {e}"));
            Settings::default()
        }),
        Err(_) => Settings::default(),
    };
    let ex = WS_EX_TOOLWINDOW;
    let panel = Panel::new(w!("PetCalendarWidget"), TITLE, ex, proc);
    let today = zone::today();
    let clock = Timer::every(30_000, || {
        with(|w| {
            let day = zone::today();
            if day != w.today {
                let was_today = w.selected == w.today;
                w.today = day;
                if was_today {
                    w.select(day);
                }
                w.panel.invalidate();
            }
        });
    });
    let widget = Widget {
        panel,
        path,
        settings,
        selected: today,
        month: today.first_of_month(),
        today,
        scroll: Scroll::default(),
        glide: None,
        save: None,
        _clock: clock,
        menu_open: false,
    };
    WIDGET.with(|w| w.replace(Some(widget)));
    if self::settings().enabled {
        show();
    }
}

pub fn stop() {
    let widget = WIDGET.with(|w| w.try_borrow_mut().ok().and_then(|mut w| w.take()));
    if let Some(mut widget) = widget {
        if widget.panel.visible() {
            widget.persist();
        }
    }
}

pub fn place() -> Option<Rect> {
    with(|w| w.panel.rect())
}

pub fn settings() -> Settings {
    with(|w| w.settings.clone()).unwrap_or_default()
}

pub fn show() {
    with(|w| {
        w.settings.enabled = true;
        w.show_now();
        w.persist();
    });
    notify();
}
pub fn hide() {
    panel::hide_tip();
    with(|w| {
        if w.panel.visible() {
            w.persist();
        }
        w.settings.enabled = false;
        let _ = unsafe { ShowWindow(w.panel.hwnd, SW_HIDE) };
        w.write();
    });
    notify();
}
pub fn toggle() {
    if settings().enabled {
        hide()
    } else {
        show()
    }
}

/// None leaves a setting as it is.
pub fn configure(topmost: Option<bool>, locked: Option<bool>, dday: Option<bool>) {
    with(|w| {
        w.settings.topmost = topmost.unwrap_or(w.settings.topmost);
        w.settings.locked = locked.unwrap_or(w.settings.locked);
        w.settings.show_dday = dday.unwrap_or(w.settings.show_dday);
        w.pin();
        if w.panel.visible() {
            w.persist()
        } else {
            w.write()
        }
        w.panel.invalidate();
    });
    notify();
}

/// The calendar, its settings or the fonts changed.
pub fn changed() {
    with(|w| w.panel.invalidate());
}

pub fn backup_settings() -> Settings {
    with(|w| {
        if w.panel.visible() {
            w.persist();
        }
        w.settings.clone()
    })
    .unwrap_or_default()
}

pub fn check_backup(value: &Value) -> Result<Settings> {
    let bad = || AppError::new(400, "위젯 백업 설정을 확인해 주세요.");
    let s: Settings = serde_json::from_value(value.clone()).map_err(|_| bad())?;
    let fine = (200..=10_000).contains(&s.width) && (200..=10_000).contains(&s.height) && s.x.abs() <= 100_000 && s.y.abs() <= 100_000;
    if fine {
        Ok(s)
    } else {
        Err(bad())
    }
}

pub fn restore(settings: Settings) {
    let enabled = settings.enabled;
    with(|w| w.settings = settings);
    if enabled {
        show()
    } else {
        hide()
    }
}

pub fn inspect() -> Value {
    with(|w| w.inspect()).unwrap_or_default()
}

/// Commands of the tests.
pub fn command(request: &Value) -> Result<Value> {
    let number = |key: &str| request[key].as_i64().unwrap_or(0) as i32;
    let text = |key: &str| request[key].as_str().unwrap_or("");
    match request["command"].as_str().unwrap_or("inspect") {
        "select" => {
            let day = Day::parse(text("date")).ok_or_else(|| AppError::new(400, "날짜를 확인해 주세요."))?;
            with(|w| w.select(day));
        }
        "complete" => {
            let rows = with(|w| rows(&shell::state(), w.selected)).unwrap_or_default();
            if let Some(o) = rows.iter().find(|o| o.key == text("key")) {
                complete(o);
            }
        }
        "bounds" => {
            with(|w| w.panel.place(Rect::new(number("x"), number("y"), number("width"), number("height"))));
        }
        "close" => hide(),
        "click" => {
            draw();
            let name = text("name");
            let known = with(|w| w.panel.hits.iter().any(|h| matches!(h.action, Action::Item(n) if n == name)));
            match name {
                "topmost" => configure(Some(!settings().topmost), None, None),
                "locked" => configure(None, Some(!settings().locked), None),
                "show-dday" => configure(None, None, Some(!settings().show_dday)),
                _ if known == Some(true) => click(name, false),
                _ => return Err(AppError::new(404, "위젯 버튼을 찾지 못했습니다.")),
            }
        }
        "pointer" => {
            draw();
            let (x, y, twice) = (number("x"), number("y"), request["twice"].as_bool().unwrap_or(false));
            if let Some(action) = with(|w| w.panel.hit(x, y).cloned()).flatten() {
                act(action.clone(), false);
                if twice {
                    act(action, true);
                }
            }
        }
        "wheel" => {
            with(|w| w.scroll.jump(w.scroll.offset + number("by")));
        }
        "capture" => {
            draw();
            with(|w| w.panel.capture(text("path"))).unwrap_or(Ok(()))?;
        }
        "layout" => {
            draw();
            return Ok(json!({"layout": with(|w| w.layout())}));
        }
        _ => {}
    }
    Ok(json!({"widget": inspect()}))
}

/// Brings the picture and the places of its parts up to date without waiting for Windows to ask.
fn draw() {
    with(|w| w.paint());
}

extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let zero = LRESULT(0);
    let default = || unsafe { DefWindowProcW(hwnd, msg, w, l) };
    let (x, y) = point(l);
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => with(|w| w.paint()).map_or_else(default, |()| zero),
        WM_NCHITTEST => {
            let hit = with(|w| {
                if w.settings.locked {
                    return HTCLIENT;
                }
                let (r, s) = (w.panel.rect(), w.panel.s);
                let at = (x - r.x, y - r.y);
                if let Some(edge) = resize_edge(r, at.0, at.1, px(5.0, s).max(5)) {
                    return edge;
                }
                let header = w.places().header;
                if header.has(at.0, at.1) && w.panel.hit(at.0, at.1).is_none() {
                    HTCAPTION
                } else {
                    HTCLIENT
                }
            });
            LRESULT(hit.unwrap_or(HTCLIENT) as isize)
        }
        WM_GETMINMAXINFO => {
            let s = with(|w| w.panel.s).unwrap_or(1.0);
            let info = unsafe { &mut *(l.0 as *mut MINMAXINFO) };
            info.ptMinTrackSize = POINT { x: px(MIN.0 as f32, s), y: px(MIN.1 as f32, s) };
            zero
        }
        WM_MOVE | WM_SIZE => {
            with(|w| {
                if msg == WM_SIZE {
                    w.panel.shape(14.0);
                    w.panel.invalidate();
                }
                if w.panel.visible() {
                    w.save = Some(Timer::once(400, || {
                        with(|w| w.persist());
                    }));
                }
            });
            zero
        }
        WM_DPICHANGED => {
            let r = unsafe { *(l.0 as *const RECT) };
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = unsafe { SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags) };
            with(|w| w.panel.invalidate());
            zero
        }
        WM_MOUSEMOVE => {
            let words = with(|w| {
                if w.scroll.grab.is_some() {
                    w.scroll.drag(y, w.panel.s);
                    w.panel.invalidate();
                    return None;
                }
                let over = w.scroll.track(w.panel.s).has(x, y);
                if std::mem::replace(&mut w.scroll.hover, over) != over {
                    w.panel.invalidate();
                }
                let changed = w.panel.moved(x, y);
                changed.then(|| w.panel.pointer.hover.clone().and_then(|a| w.tip(&a)))
            });
            if let Some(words) = words.flatten() {
                panel::tip(words);
            }
            zero
        }
        WM_MOUSELEAVE => {
            with(|w| {
                w.scroll.hover = false;
                w.panel.left();
            });
            zero
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let again = with(|w| {
                let s = w.panel.s;
                if w.scroll.track(s).has(x, y) {
                    let thumb = w.scroll.thumb(s);
                    if (y as f32) < thumb.y {
                        w.scroll.jump(w.scroll.offset - w.scroll.area.h);
                    } else if y as f32 > thumb.y + thumb.h {
                        w.scroll.jump(w.scroll.offset + w.scroll.area.h);
                    } else {
                        w.scroll.grab = Some((y, w.scroll.offset));
                    }
                    w.panel.invalidate();
                    return None;
                }
                w.panel.press(x, y)
            });
            unsafe { SetCapture(hwnd) };
            // The second press of a double click opens things; the first already chose the date.
            if let Some(Some(action)) = again.filter(|_| msg == WM_LBUTTONDBLCLK) {
                if matches!(action, Action::Cell(_) | Action::Item("empty")) {
                    with(|w| w.panel.pointer.press = None);
                    act(action, true);
                }
            }
            zero
        }
        WM_LBUTTONUP => {
            let _ = unsafe { ReleaseCapture() };
            let clicked = with(|w| {
                if w.scroll.grab.take().is_some() {
                    w.panel.invalidate();
                    return None;
                }
                w.panel.release(x, y)
            });
            if let Some(Some(action)) = clicked {
                act(action, false);
            }
            zero
        }
        WM_MOUSEWHEEL => {
            wheel(i32::from((w.0 >> 16) as i16));
            zero
        }
        WM_KEYDOWN => {
            key(VIRTUAL_KEY(w.0 as u16));
            zero
        }
        WM_SETCURSOR if (l.0 & 0xffff) as u32 == HTCLIENT => {
            let hand = with(|w| w.panel.pointer.hover.as_ref().is_some_and(|a| *a != Action::Item("empty"))) == Some(true);
            unsafe { SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).ok()) };
            LRESULT(1)
        }
        WM_CLOSE => {
            hide();
            zero
        }
        _ => default(),
    }
}

fn wheel(delta: i32) {
    with(|w| {
        let pixels = -f64::from(delta) / 120.0 * 48.0 * f64::from(w.panel.s);
        if w.scroll.glide(pixels) && w.glide.is_none() {
            let timer = Timer::every(10, || {
                with(|w| w.step());
            });
            w.glide = Some((timer, Instant::now()));
        }
    });
}

fn key(key: VIRTUAL_KEY) {
    let day = with(|w| w.selected).unwrap_or_else(zone::today);
    let focus = with(|w| w.panel.pointer.focus.clone()).flatten();
    let by = match key {
        VK_LEFT => -1,
        VK_RIGHT => 1,
        VK_UP => -7,
        VK_DOWN => 7,
        VK_TAB => {
            let back = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
            with(|w| w.panel.tab(if back { -1 } else { 1 }));
            return;
        }
        VK_RETURN | VK_SPACE => {
            return match focus {
                Some(action) if !matches!(action, Action::Cell(_)) => act(action, false),
                _ if key == VK_RETURN => open(Goto::New(day.key())),
                _ => {}
            };
        }
        _ => return,
    };
    with(|w| w.select(day.add(by)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_place_is_brought_back_onto_the_screen() {
        let area = Rect::new(0, 0, 1920, 1040);
        assert_eq!(fit(Rect::new(3000, -50, 380, 590), area, 1.0), Rect::new(1540, 0, 380, 590));
        assert_eq!(fit(Rect::new(10, 10, 100, 5000), area, 1.0), Rect::new(10, 0, 340, 1040));
        let small = Rect::new(0, 0, 300, 400);
        assert_eq!(fit(Rect::new(10, 10, 380, 590), small, 1.0), small);
    }

    #[test]
    fn backups_are_checked_and_old_files_read() {
        assert!(check_backup(&json!({"width": 380, "height": 590})).is_ok_and(|s| s.show_dday && s.x == -1));
        assert!(check_backup(&json!({"width": 100, "height": 590})).is_err());
        assert!(check_backup(&json!("x")).is_err());
        let written: Value = serde_json::from_str(&to_json(&Settings::default())).unwrap();
        assert_eq!(written["showDday"], true);
    }
}

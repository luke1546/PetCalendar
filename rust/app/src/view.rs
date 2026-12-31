//! The calendar surface: header, month grid, day list and tasks. Sizes follow 4.x, given in logical
//! pixels and scaled with `p`.
use crate::canvas::{Align, Area, Canvas, Color, Rect, BLACK, WHITE};
use crate::edit::Edit;
use crate::fields::{FieldLook, Parts};
use crate::text::{self, css, Face, Font};
use crate::theme::*;
use crate::ui::*;
use petcalendar_core::calendar::{self, Filter, WEEKDAYS};
use petcalendar_core::date::Day;
use petcalendar_core::model::{Event, Occurrence, State, Task};
use petcalendar_core::rules::{self, done};
use petcalendar_core::zone;
use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use windows::Win32::Foundation::HWND;

mod week;
pub use week::{clock, snap, WEEK};

/// Paper around the calendar, inside the window frame.
pub const MARGIN: f32 = 6.0;
const SOFT: Color = Color(0x79694f);
const DONE: Color = Color(0x7b7060);
const DONE_BACK: Color = Color(0xedf1e8);
const DONE_HOVER: Color = Color(0xe3eadc);

pub const PAGE_SEARCH: usize = 100;
pub const PAGE_DAY: usize = 80;
pub const PAGE_TASKS: usize = 100;

fn holidays() -> &'static HashMap<Day, String> {
    static HOLIDAYS: OnceLock<HashMap<Day, String>> = OnceLock::new();
    HOLIDAYS.get_or_init(|| {
        let text = include_str!("../../../desktop/ui/holidays.json");
        let all: HashMap<String, String> = serde_json::from_str(text).expect("holidays.json is a list of names");
        all.into_iter().filter_map(|(key, name)| Some((Day::parse(&key)?, name))).collect()
    })
}

pub fn holiday_name(day: Day) -> Option<&'static str> {
    holidays().get(&day).map(String::as_str)
}

/// Sizes that depend on how large the window is.
struct Metrics {
    short: bool,
    narrow: bool,
    shell: (f32, f32, f32),
    mast: (f32, f32),
    brand: f32,
    h1: f32,
    gap: f32,
    side: f32,
    toolbar: (f32, f32, f32),
    month: f32,
    month_gap: f32,
    add_margin: f32,
    add_pad: f32,
    chip_pad: f32,
    search: f32,
    week_pad: f32,
    cell: f32,
    day: f32,
    day_css: f32,
    side_gap: f32,
    section: (f32, f32, f32),
    empty: (f32, f32, f32, f32, f32),
    notice: (f32, f32),
    foot: (f32, f32),
}

impl Metrics {
    fn new(w: f32, h: f32) -> Metrics {
        let (tight, short, narrow, wide) = (w < 1000.0, h <= 760.0, w <= 1250.0, w >= 1600.0);
        let pick = |on: bool, a: f32, b: f32| if on { a } else { b };
        Metrics {
            short,
            narrow,
            shell: (pick(short, 12.0, 18.0), pick(tight, 16.0, 28.0), pick(short, 8.0, 10.0)),
            mast: (pick(short, 8.0, 13.0), pick(short, 11.0, 16.0)),
            brand: pick(short, 34.0, 40.0),
            h1: pick(short, 22.0, 24.0),
            gap: pick(tight, 14.0, 20.0),
            side: pick(wide, 330.0, pick(tight, 250.0, pick(narrow, 280.0, 310.0))),
            toolbar: (pick(short, 10.0, 15.0), pick(short, 14.0, 18.0), pick(short, 8.0, 12.0)),
            month: pick(narrow, 23.0, 26.0),
            month_gap: pick(narrow, 8.0, 12.0),
            add_margin: pick(narrow, 4.0, 9.0),
            add_pad: pick(narrow, 10.0, 14.0),
            chip_pad: pick(narrow, 6.0, 8.0),
            search: pick(tight, 128.0, pick(narrow, 158.0, 195.0)),
            week_pad: pick(short, 7.0, 9.0),
            cell: pick(short, 4.0, 5.0),
            day: pick(short, 20.0, 23.0),
            day_css: pick(short, 11.0, 12.0),
            side_gap: pick(short, 10.0, 14.0),
            section: (pick(short, 10.0, 14.0), pick(short, 14.0, 16.0), pick(short, 8.0, 11.0)),
            empty: (
                pick(short, 7.0, 14.0),
                pick(short, 9.0, 16.0),
                pick(short, 33.0, 49.0),
                pick(short, 20.0, 25.0),
                pick(short, 8.0, 12.0),
            ),
            notice: (pick(short, 9.0, 11.0), pick(short, 12.0, 14.0)),
            foot: (pick(short, 8.0, 13.0), pick(short, 20.0, 25.0)),
        }
    }
}

/// The month title and the calendar buttons share a row while both fit; otherwise the buttons move
/// under the title.
#[derive(Default)]
struct Toolbar {
    label: String,
    css: f32,
    title: i32,
    english: Option<&'static str>,
    add: i32,
    add_side: i32,
    cap: i32,
    today: i32,
    switch: i32,
    two_rows: bool,
    compact: bool,
}

const MIN_TITLE: f32 = 18.0;
const MONTHS: [&str; 12] =
    ["JANUARY", "FEBRUARY", "MARCH", "APRIL", "MAY", "JUNE", "JULY", "AUGUST", "SEPTEMBER", "OCTOBER", "NOVEMBER", "DECEMBER"];

#[derive(Default)]
struct Layout {
    masthead: Rect,
    banner: Rect,
    calendar: Rect,
    toolbar: Rect,
    filters: Rect,
    search_box: Rect,
    weekdays: Rect,
    grid: Rect,
    results: Rect,
    bottom: Rect,
    day: Rect,
    day_list: Rect,
    tasks: Rect,
    entry: Rect,
    due: Rect,
    progress: Rect,
    task_list: Rect,
    notice: Rect,
    footer: Rect,
}

/// A schedule or task being dragged.
#[derive(Debug, Clone, PartialEq)]
pub struct Dragged {
    pub id: String,
    /// The occurrence of a schedule; empty for a task.
    pub start: String,
    pub day: Option<Day>,
    pub title: String,
    pub color: Color,
}

/// Where it would be dropped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    Day(Day),
    Tasks,
}

pub struct View {
    pub s: f32,
    m: Metrics,
    l: Layout,
    bar: Toolbar,
    pub area: Rect,
    pub state: Arc<State>,
    pub selected: Day,
    pub month: Day,
    pub today: Day,
    pub clock: String,
    pub filter: Filter,
    pub limits: [usize; 3],
    pub banner: Option<String>,
    pub status: String,
    pub failed: bool,
    pub maximized: bool,
    pub saving: bool,
    pub search: Rc<Edit>,
    pub task_title: Rc<Edit>,
    pub due: Parts,
    pub scrolls: [Scroll; 4],
    pub week: bool,
    /// The week view was just opened and picks the hours to show.
    pub week_fresh: bool,
    pub dragged: Option<Dragged>,
    pub drop: Option<Target>,
    /// Dates, or hours of a date, marked by dragging over them.
    pub range: Option<(Day, Day)>,
    pub slot: Option<(Day, i32, i32)>,
    pub focus_on: bool,
    /// The first date shown.
    pub from: Day,
    rows: Vec<Vec<Occurrence>>,
    day_rows: Vec<Occurrence>,
    tasks: Vec<Task>,
    found: Vec<Arc<Event>>,
    dday: Option<Occurrence>,
    overdue: usize,
}

impl View {
    pub fn new(parent: HWND, state: Arc<State>) -> View {
        let today = zone::today();
        let saved = state.updated_at.as_deref().and_then(|t| Day::parse(t.get(..10)?));
        let status = match saved.map(Day::ymd) {
            Some((y, m, d)) => format!("이 PC에 저장됨 · {y}. {m}. {d}."),
            None => "이 PC에 자동 저장".into(),
        };
        let mut view = View {
            s: 1.0,
            m: Metrics::new(1.0, 1.0),
            l: Layout::default(),
            bar: Toolbar::default(),
            area: Rect::default(),
            state,
            selected: today,
            month: today.first_of_month(),
            today,
            clock: zone::now_local().hhmm(),
            filter: Filter::default(),
            limits: [PAGE_SEARCH, PAGE_DAY, PAGE_TASKS],
            banner: None,
            status,
            failed: false,
            maximized: false,
            saving: false,
            search: Rc::new(Edit::new(parent, false, 200, SEARCH, "일정 검색")),
            task_title: Rc::new(Edit::new(parent, false, 200, Color(0xfffaf0), "작은 일부터 적어보세요")),
            due: Parts::new(false),
            scrolls: [Scroll::default(); 4],
            week: false,
            week_fresh: true,
            dragged: None,
            drop: None,
            range: None,
            slot: None,
            focus_on: false,
            from: today,
            rows: Vec::new(),
            day_rows: Vec::new(),
            tasks: Vec::new(),
            found: Vec::new(),
            dday: None,
            overdue: 0,
        };
        view.search.name("일정 제목과 메모 검색");
        view.task_title.name("새 할 일");
        view.refresh();
        view
    }

    /// Works out the shown rows again after the state, the month or a filter changed.
    pub fn refresh(&mut self) {
        text::configure(&self.state.settings);
        let (from, days) = if self.week { (week::week_start(self.selected), 7) } else { calendar::month_range(self.month) };
        self.from = from;
        self.rows = calendar::index(&self.state, &self.filter, from, days);
        self.day_rows = self.rows_for(self.selected);
        self.tasks = calendar::task_rows(&self.state);
        self.dday = calendar::dday_target(&self.state, self.today);
        self.overdue = calendar::overdue(&self.state, self.today).len();
        self.found.clear();
        if !self.filter.search.is_empty() {
            self.found = self.state.events.iter().filter(|e| self.filter.matches(e)).cloned().collect();
            self.found.sort_by(|a, b| a.start_date.cmp(&b.start_date));
        }
        self.layout();
    }

    pub fn rows_for(&self, day: Day) -> Vec<Occurrence> {
        let at = day.0 - self.from.0;
        if let Some(rows) = usize::try_from(at).ok().and_then(|i| self.rows.get(i)) {
            return rows.clone();
        }
        calendar::index(&self.state, &self.filter, day, 1).remove(0)
    }

    pub fn holiday_hint(&self, day: Day) -> Option<String> {
        let guess = if day.year() > 2027 { " (예상 공휴일)" } else { "" };
        holidays().get(&day).map(|name| format!("{name}{guess}"))
    }

    pub fn is_dday(&self, o: &Occurrence) -> bool {
        self.dday.as_ref().is_some_and(|d| d.event.id == o.event.id && d.start_date == o.start_date)
    }

    fn p(&self, value: f32) -> i32 {
        px(value, self.s)
    }
    fn f(&self, css: f32, weight: i32, sample: &str) -> Font {
        font(self.s, css, weight, sample)
    }
    fn lh(&self, css: f32) -> f32 {
        self.f(css, 400, "").line
    }
    fn mono(&self, css: f32) -> Font {
        mono(self.s, css)
    }
    fn cap_width(&self, label: &str, css: f32) -> i32 {
        self.p(if css < 10.0 { 15.0 } else { 19.0 }).max(text::width(label, self.mono(css)) + self.p(10.0))
    }

    // ---- Layout ----
    pub fn resize(&mut self, w: i32, h: i32, s: f32) {
        self.s = s;
        let margin = self.p(MARGIN);
        self.area = Rect::new(0, 0, w, h).grown(-margin);
        self.layout();
    }

    fn layout(&mut self) {
        let (s, a) = (self.s, self.area);
        if a.empty() {
            return;
        }
        let p = |v: f32| px(v, s);
        self.m = Metrics::new(a.w as f32 / s, a.h as f32 / s);
        let m = &self.m;
        let width = a.w.min(p(1540.0));
        let shell = Rect::new(a.x + (a.w - width) / 2 + p(m.shell.1), a.y + p(m.shell.0), width - 2 * p(m.shell.1), 0);
        let stamp = self.lh(12.0) + 4.0 * s + self.mono(20.0).line;
        let content = (m.brand * s).max(css(m.h1) * 1.3 * s).max(stamp).max(36.0 * s).ceil() as i32;
        let mut l = Layout { masthead: Rect::new(shell.x, shell.y, shell.w, content + p(m.mast.0) + p(2.0)), ..Layout::default() };
        let mut y = l.masthead.bottom() + p(m.mast.1);
        if self.banner.is_some() {
            let h = (self.lh(12.0).max(36.0 * s) + 27.0 * s).ceil() as i32;
            l.banner = Rect::new(shell.x, y, shell.w, h);
            y = l.banner.bottom() + p(12.0);
        }
        let foot = ((p(m.foot.1) - p(m.foot.0)) as f32).max(self.lh(10.0)).ceil() as i32 + p(m.foot.0);
        let (side, gap) = (p(m.side), p(m.gap));
        let cal_w = shell.w - side - gap;
        let bar = self.plan_toolbar(cal_w - p(2.0));
        let toolbar_h = p(m.toolbar.0) + self.title_row() + if bar.two_rows { p(8.0) + p(38.0) } else { 0 } + p(m.toolbar.2);
        let filter_h = (30.0 * s).max(self.lh(11.0) + 16.0 * s).ceil() as i32 + p(m.toolbar.2);
        let week_h = self.lh(11.0).ceil() as i32 + 2 * p(m.week_pad) + p(2.0);
        let bottom_h = self.lh(11.0).ceil() as i32 + 2 * p(9.0) + p(1.0);
        let height = p(200.0).max(a.bottom() - p(m.shell.2) - foot - y);
        let mut grid_h = height - p(2.0) - toolbar_h - filter_h - week_h - bottom_h;
        let mut results_h = 0;
        if !self.filter.search.is_empty() {
            results_h = self.results_height().min((height as f32 * 0.28) as i32);
            grid_h -= results_h;
        }
        l.calendar = Rect::new(shell.x, y, cal_w, height);
        let (x, inner) = (shell.x + p(1.0), cal_w - p(2.0));
        let mut top = y + p(1.0);
        let mut row = |h: i32| {
            top += h;
            Rect::new(x, top - h, inner, h)
        };
        l.toolbar = row(toolbar_h);
        l.filters = row(filter_h);
        l.weekdays = row(week_h);
        l.grid = row(grid_h);
        l.results = row(results_h);
        l.bottom = row(bottom_h);
        let search_h = (self.lh(11.0) + 16.0 * s).ceil() as i32;
        let search_w = p(m.search);
        let above = (filter_h - p(m.toolbar.2) - search_h) / 2;
        l.search_box = Rect::new(l.filters.right() - p(m.toolbar.1) - search_w, l.filters.y + above, search_w, search_h);

        // Side column.
        let sx = l.calendar.right() + gap;
        let notice_h = self.notice_height();
        let between = p(m.side_gap);
        let room = height - notice_h - 2 * between;
        let day_h = p(110.0).max((room as f32 / 2.1) as i32);
        l.day = Rect::new(sx, y, side, day_h);
        l.tasks = Rect::new(sx, l.day.bottom() + between, side, p(155.0).max(room - day_h));
        l.notice = Rect::new(sx, l.tasks.bottom() + between, side, notice_h);
        l.footer = Rect::new(shell.x, y + height, shell.w, foot);
        let head = self.section_height();
        let below = |r: Rect, top: i32| Rect::ltrb(r.x + p(1.0), top, r.right() - p(1.0), (r.bottom() - p(1.0)).max(top));
        l.day_list = below(l.day, l.day.y + p(1.0) + head);
        let entry_h = ((24.0 * s).max(self.lh(11.0)) + 16.0 * s).ceil() as i32;
        l.entry = Rect::new(l.tasks.x + p(17.0), l.tasks.y + p(1.0) + head, l.tasks.w - p(34.0), entry_h);
        let due_h = (self.lh(9.0).max(20.0 * s) + 18.0 * s).ceil() as i32;
        l.due = Rect::new(l.entry.x, l.entry.bottom(), l.entry.w, due_h);
        l.progress = Rect::new(l.entry.x, l.due.bottom() + p(2.0), l.entry.w, p(4.0));
        l.task_list = below(l.tasks, l.due.bottom() + p(6.0));

        // Lists: a scrollbar takes its room from the rows, which may make them taller.
        let (wide, narrow) = (side - p(34.0), side - p(46.0));
        let fit = |area: Rect, height: &dyn Fn(i32) -> i32| {
            let whole = height(wide);
            if whole > area.h + 1 {
                height(narrow)
            } else {
                whole
            }
        };
        let day = fit(l.day_list, &|w| self.day_height(w) + p(12.0));
        let tasks = fit(l.task_list, &|w| self.tasks_height(w) + p(18.0));
        let results = self.results_height();
        self.scrolls[List::Search as usize].place(l.results, results);
        self.scrolls[List::Day as usize].place(l.day_list, day);
        self.scrolls[List::Tasks as usize].place(l.task_list, tasks);
        (self.l, self.bar) = (l, bar);
        self.place_week();
    }

    fn title_row(&self) -> i32 {
        (38.0 * self.s).max(css(self.m.month) * 1.33 * self.s).ceil() as i32
    }

    fn title(&self) -> String {
        format!("{}년 {}월", self.month.year(), self.month.month())
    }

    fn plan_toolbar(&self, width: i32) -> Toolbar {
        let (m, s, p) = (&self.m, self.s, |v: f32| self.p(v));
        let mut label = if self.week { week::week_label(self.selected) } else { self.title() };
        let (x, right) = (p(m.toolbar.1), width - p(m.toolbar.1));
        let mut t = Toolbar { css: m.month, ..Toolbar::default() };
        t.cap = if m.narrow { 0 } else { self.cap_width("N", 10.0) };
        let cap_side = if m.narrow { 0 } else { p(7.0) + t.cap };
        t.add_side = p(m.add_pad) + (p(3.0) + p(20.0) + p(7.0)).max(cap_side);
        let full = t.add_side * 2 + text::width("일정 추가", self.f(13.0, 700, ""));
        let compact = p(38.0);
        t.today = text::width("오늘", self.f(12.0, 700, "")) + p(27.0);
        t.switch = p(2.0) + 2 * p(36.0).max(text::width("주간", self.f(11.0, 700, "")) + p(18.0));
        let controls = |add: i32| add + p(2.0) + p(m.add_margin) + 3 * p(6.0) + 2 * p(36.0) + t.today + p(10.0) + t.switch;
        let room = |add: i32| (right - controls(add) - p(12.0) - x) as f32;
        let measure = |label: &str, css: f32| text::spaced_width(label, self.f(css, 700, label), -s);
        if self.week && measure(&label, t.css) > room(compact) {
            label = week::week_label_short(self.selected);
        }
        let title = |css: f32| measure(&label, css);
        let mut width = title(t.css);
        t.add = full;
        if width > room(full) {
            t.add = compact;
        }
        while width > room(t.add) && t.css > MIN_TITLE {
            t.css -= 1.0;
            width = title(t.css);
        }
        if width > room(t.add) {
            t.two_rows = true;
            t.add = if controls(full) <= right - x { full } else { compact };
            t.css = m.month;
            width = title(t.css);
            while width > (right - x) as f32 && t.css > MIN_TITLE {
                t.css -= 1.0;
                width = title(t.css);
            }
        }
        t.compact = t.add == compact;
        t.title = width.ceil() as i32;
        if !m.narrow && !self.week {
            let name = MONTHS[self.month.month() as usize - 1];
            let end = (x + t.title + p(m.month_gap) + p(12.0)) as f32 + text::spaced_width(name, self.mono(10.0), s);
            let limit = if t.two_rows { right } else { right - controls(t.add) };
            t.english = (end <= limit as f32).then_some(name);
        }
        t.label = label;
        t
    }

    fn notice_height(&self) -> i32 {
        let (s, on) = (self.s, self.state.settings.desktop_popups);
        let words = css(11.0) * 1.33 * s + if on { 0.0 } else { 4.0 * s + self.lh(11.0) };
        let pad = if on { 10.0 } else { self.m.notice.0 };
        (words.max(20.0 * s) + 2.0 * pad * s + 2.0 * s).ceil() as i32
    }

    fn section_height(&self) -> i32 {
        let (m, s) = (&self.m, self.s);
        let kicker = if m.short { 0.0 } else { self.lh(8.0) + 6.0 * s };
        ((kicker + self.lh(17.0)).max(30.0 * s) + (m.section.0 + m.section.2) * s).ceil() as i32
    }

    fn chip_height(&self) -> i32 {
        (self.lh(10.0).max(12.0 * self.s) + 3.0 * self.s).ceil() as i32
    }
    fn small_row(&self, extra: f32) -> i32 {
        self.lh(10.0).ceil() as i32 + self.p(extra)
    }
    fn more_height(&self) -> i32 {
        (self.lh(12.0) + 22.0 * self.s).ceil() as i32
    }

    /// Weeks share the height evenly; ones with too many schedules borrow from ones with room, which
    /// keep at least three quarters.
    fn week_heights(&self) -> Vec<i32> {
        let weeks = self.rows.len() / 7;
        let header = self.p(3.0) + self.p(self.m.day) + self.p(2.0) + self.p(3.0);
        let (stride, holiday, overflow) = (self.chip_height() + self.p(2.0), self.small_row(2.0), self.small_row(3.0));
        let natural = |week: usize| {
            let day = |i: usize| {
                let count = self.rows[i].len() as i32;
                let named = if holidays().contains_key(&self.from.add(i as i32)) { holiday } else { 0 };
                header + named + count.min(5) * stride + if count > 5 { overflow } else { 0 }
            };
            (week * 7..week * 7 + 7).map(day).max().unwrap_or(header)
        };
        let (total, n) = (self.l.grid.h, weeks as i32);
        let mut heights: Vec<i32> = (0..n).map(|w| total * (w + 1) / n - total * w / n).collect();
        let needs: Vec<i32> = (0..weeks).map(natural).collect();
        let spare: Vec<i32> = heights.iter().zip(&needs).map(|(h, n)| (h - (*n).max(h * 3 / 4)).max(0)).collect();
        let short: Vec<i32> = heights.iter().zip(&needs).map(|(h, n)| (n - h).max(0)).collect();
        let (give, want) = (spare.iter().sum::<i32>(), short.iter().sum::<i32>());
        let moved = give.min(want);
        if moved > 0 {
            let (mut given, mut got, mut before) = (0, 0, 0);
            for week in 0..weeks {
                given += spare[week];
                got += short[week];
                let change = got * moved / want - given * moved / give;
                heights[week] += change - before;
                before = change;
            }
        }
        heights
    }

    /// The shown dates and their cells.
    pub fn cells(&self) -> Vec<(Day, Rect)> {
        let grid = self.l.grid;
        if self.week {
            return self.week_heads();
        }
        let mut cells = Vec::with_capacity(self.rows.len());
        let mut y = grid.y;
        for (week, h) in self.week_heights().into_iter().enumerate() {
            for d in 0..7 {
                let (left, right) = (grid.x + grid.w * d / 7, grid.x + grid.w * (d + 1) / 7);
                cells.push((self.from.add(week as i32 * 7 + d), Rect::new(left, y, right - left, h)));
            }
            y += h;
        }
        cells
    }

    pub fn grid(&self) -> Rect {
        self.l.grid
    }
    pub fn tasks_panel(&self) -> Rect {
        self.l.tasks
    }
    pub fn masthead(&self) -> Rect {
        self.l.masthead
    }
    pub fn footer(&self) -> Rect {
        self.l.footer
    }
    /// The parts that react to where the text caret is.
    pub fn inputs(&self) -> Rect {
        self.l.search_box.union(Rect::default()).union(self.l.entry).union(self.l.due)
    }
    /// Empty paper moves the window when dragged.
    pub fn drags(&self, x: i32, y: i32) -> bool {
        let l = &self.l;
        l.masthead.has(x, y) || ![l.banner, l.calendar, l.day, l.tasks, l.notice].iter().any(|r| r.has(x, y))
    }

    /// Pales the thing being dragged.
    fn fade(&self, p: &Painter, id: &str, start: &str, r: Rect) {
        if self.dragged.as_ref().is_some_and(|d| d.id == id && d.start == start) {
            p.g.tint(r, CARD, 0.55);
        }
    }

    // ---- Painting ----
    pub fn paint(&self, p: &mut Painter) {
        self.paint_masthead(p);
        self.paint_banner(p);
        self.paint_calendar(p);
        self.paint_grid(p);
        self.paint_results(p);
        self.paint_day(p);
        self.paint_tasks(p);
        self.paint_notice(p);
        self.paint_footer(p);
    }

    fn icon_button(&self, p: &mut Painter, action: Action, r: Rect, icon: &str, size: f32) {
        self.button(p, &action, r, CARD, Color(0x9d8d73));
        let (dx, dy, size) = ((r.w as f32 - size * self.s) / 2.0, (r.h as f32 - size * self.s) / 2.0, size * self.s);
        p.g.icon(icon, Area::new(r.x as f32 + dx, r.y as f32 + dy, size, size), INK, 1.8);
        p.hit_in(action, r, r);
    }

    fn button(&self, p: &Painter, action: &Action, r: Rect, fill: Color, border: Color) {
        let s = self.s;
        let a = if p.pressed(action) { r.f().moved(s, s) } else { r.f() };
        p.g.boxed(a, 9.0 * s, if p.hover(action) { HOVER } else { fill }, border, 1.5 * s);
        p.ring(action, r.f(), 9.0 * s);
    }

    fn paint_masthead(&self, p: &mut Painter) {
        let (s, m, r) = (self.s, &self.m, self.l.masthead);
        let cy = r.y + (r.h - self.p(m.mast.0) - self.p(2.0)) / 2;
        let size = m.brand * s;
        brand(p.g, Area::new(r.x as f32, cy as f32 - size / 2.0, size, size));
        let title = "펫 캘린더";
        let (tall, spacing) = (css(m.h1) * s, -1.2 * s);
        let line = (tall * 1.3).ceil() as i32;
        let (x, y) = (r.x + size.ceil() as i32 + self.p(13.0), cy - line / 2);
        let f = self.f(m.h1, 800, title);
        p.g.spaced(title, f, x as f32, Rect::new(x, y, self.p(300.0), line), INK, spacing);
        let paw_size = tall * 0.78;
        let paw_x = x as f32 + text::spaced_width(title, f, spacing) + spacing + tall * 0.08 + text::width(" ", f) as f32;
        paw(p.g, Area::new(paw_x, y as f32 + (line as f32 - paw_size) / 2.0 - tall * 0.02, paw_size, paw_size));

        // From right to left.
        let (bw, bh) = (self.p(30.0), self.p(32.0));
        let mut x = r.right();
        for (i, which) in [WindowButton::Close, WindowButton::Maximize, WindowButton::Minimize].into_iter().enumerate() {
            x -= bw;
            let (b, action) = (Rect::new(x, cy - bh / 2, bw, bh), Action::Window(which));
            let (hover, press, close) = (p.hover(&action), p.pressed(&action), i == 0);
            if hover {
                let fill = if press {
                    0xe8d7b7
                } else if close {
                    0xffd5ca
                } else {
                    0xf1e2c8
                };
                p.fill(b, 6.0, Color(fill));
            }
            let icon = match which {
                WindowButton::Close => "close",
                WindowButton::Minimize => "minimize",
                WindowButton::Maximize if self.maximized => "restore",
                WindowButton::Maximize => "maximize",
            };
            let ink = if close && hover { Color(0xa44130) } else { INK };
            p.g.icon(icon, Area::new(b.x as f32 + 7.0 * s, b.y as f32 + 8.0 * s, 16.0 * s, 16.0 * s), ink, 1.7);
            p.hit(action, b);
            x -= if i < 2 { self.p(2.0) } else { 0 };
        }
        x -= self.p(8.0);
        p.g.rect(Rect::new(x, cy - bh / 2, self.p(1.0), bh), LINE);
        let side = self.p(36.0);
        for (screen, icon) in [(Screen::Settings, "settings"), (Screen::Tour, "?"), (Screen::Pets, "paw"), (Screen::Focus, "sleep")] {
            x -= self.p(16.0) + side;
            let (b, action) = (Rect::new(x, cy - side / 2, side, side), Action::Open(screen));
            match icon {
                "sleep" if self.focus_on => {
                    self.button(p, &action, b, Color(0xffe1b8), ORANGE);
                    p.g.icon(icon, b.f().grown(-8.0 * s), Color(0xc85029), 1.8);
                    p.hit(action, b);
                }
                "?" => {
                    self.button(p, &action, b, CARD, Color(0x9d8d73));
                    p.g.text("?", self.f(16.0, 800, "?"), b, INK, Align::Center);
                    p.hit(action, b);
                }
                "paw" => {
                    self.button(p, &action, b, CARD, Color(0x9d8d73));
                    paw(p.g, Area::new(b.x as f32 + 9.0 * s, b.y as f32 + 8.0 * s, 18.0 * s, 18.0 * s));
                    p.hit(action, b);
                }
                _ => self.icon_button(p, action, b, icon, 20.0),
            }
        }
        let f = self.f(11.0, 700, "메모");
        let w = text::width("메모", f) + self.p(37.0);
        x -= self.p(12.0) + w;
        let (b, action) = (Rect::new(x, cy - side / 2, w, side), Action::Open(Screen::Notes));
        self.button(p, &action, b, CARD, Color(0x9d8d73));
        p.g.icon("note", Area::new(b.x as f32 + 9.0 * s, b.y as f32 + 9.0 * s, 18.0 * s, 18.0 * s), INK, 1.8);
        p.g.text("메모", f, Rect::new(x + self.p(30.0), b.y, w - self.p(34.0), side), INK, Align::Left);
        p.hit(action, b);

        x -= self.p(16.0);
        let date = calendar::format_full(self.today);
        let (df, cf) = (self.f(12.0, 400, &date), self.mono(20.0));
        let (dh, ch) = (df.line.ceil() as i32, cf.line.ceil() as i32);
        let top = cy - (dh + self.p(4.0) + ch) / 2;
        let dw = text::width(&date, df);
        let cw = text::spaced_width(&self.clock, cf, 1.5 * s) + 1.5 * s;
        if x as f32 - cw.max(dw as f32) >= paw_x + paw_size + 12.0 * s {
            p.g.text(&date, df, Rect::new(x - dw, top, dw, dh), Color(0x71644f), Align::Left);
            let at = Rect::new(x - cw as i32, top + dh + self.p(4.0), cw as i32 + 1, ch);
            p.g.spaced(&self.clock, cf, x as f32 - cw, at, INK, 1.5 * s);
        }
        p.g.rect(Rect::new(r.x, r.bottom() - self.p(2.0), r.w, self.p(2.0)), INK);
    }

    fn paint_banner(&self, p: &mut Painter) {
        let Some(message) = &self.banner else { return };
        let (s, r) = (self.s, self.l.banner);
        p.g.boxed(r.f(), 9.0 * s, Color(0xfff0e9), Color(0xc05b46), 1.5 * s);
        let (pad, f) = (self.p(15.5), self.f(20.0, 400, "×"));
        let w = text::width("×", f);
        let close = Rect::new(r.right() - pad - w, r.y, w, r.h);
        let ink = if p.hover(&Action::BannerClose) { HOT } else { Color(0xa44130) };
        p.g.text("×", f, close, ink, Align::Left);
        p.hit(Action::BannerClose, close.grown(self.p(6.0)));
        let (label, action) = ("최신 내용 불러오기", Action::Reload);
        let f = self.f(12.0, 700, label);
        let (w, h) = (text::width(label, f) + self.p(27.0), self.p(36.0));
        let again = Rect::new(close.x - self.p(14.0) - w, r.y + (r.h - h) / 2, w, h);
        self.button(p, &action, again, CARD, Color(0x9d8d73));
        p.g.text(label, f, again, INK, Align::Center);
        p.hit(action, again);
        let room = Rect::ltrb(r.x + pad, r.y, again.x - self.p(14.0), r.bottom());
        p.g.label(message, self.f(12.0, 400, message), room, Color(0xa44130), Align::Left);
    }

    fn panel(&self, p: &Painter, r: Rect) {
        let s = self.s;
        p.g.fill_under(r.f().moved(2.0 * s, 2.0 * s), 16.0 * s, Color(0xd8c9ae), r.f(), 16.0 * s);
        p.g.boxed(r.f(), 16.0 * s, CARD, FRAME, s);
    }

    fn paint_calendar(&self, p: &mut Painter) {
        let (s, m, l, t) = (self.s, &self.m, &self.l, &self.bar);
        self.panel(p, l.calendar);
        let r = l.toolbar;
        let (x, right) = (r.x + self.p(m.toolbar.1), r.right() - self.p(m.toolbar.1));
        let row = self.title_row();
        let title_y = r.y + self.p(m.toolbar.0) + row / 2;
        let cy = if t.two_rows { r.y + self.p(m.toolbar.0) + row + self.p(8.0) + self.p(19.0) } else { title_y };
        let label = &t.label;
        let f = self.f(t.css, 700, label);
        let h = f.line.ceil() as i32;
        p.g.spaced(label, f, x as f32, Rect::new(x, title_y - h / 2, t.title, h), INK, -s);
        if let Some(name) = t.english {
            let ef = self.mono(10.0);
            let top = (title_y as f32 - h as f32 / 2.0 + f.ascent - ef.ascent) as i32;
            let left = x + t.title + self.p(m.month_gap);
            p.g.spaced(name, ef, left as f32, Rect::new(left, top, self.p(200.0), ef.line.ceil() as i32), MUTED, s);
        }

        // Add button.
        let add = Rect::new(right - t.add - self.p(2.0), cy - self.p(19.0), t.add, self.p(38.0));
        let action = Action::AddEvent;
        let (hover, press) = (p.hover(&action), p.pressed(&action));
        let (lift, shadow) = if press {
            (2.0, 0.0)
        } else if hover {
            (-1.0, 3.0)
        } else {
            (0.0, 2.0)
        };
        let a = add.f().moved(lift * s, lift * s);
        if shadow > 0.0 {
            p.g.fill(a.moved(shadow * s, shadow * s), 9.0 * s, RIM);
        }
        p.g.boxed(a, 9.0 * s, if hover { Color(0xff865f) } else { ORANGE }, RIM, 1.5 * s);
        let b = add.moved(self.p(lift), self.p(lift)).moved(self.p(lift), 0).moved(-self.p(lift), 0);
        let icon_x = if t.compact { b.x + (b.w - self.p(20.0)) / 2 } else { b.x + self.p(m.add_pad) - self.p(5.0) };
        p.g.icon("plus", Area::new(icon_x as f32, b.y as f32 + 9.0 * s, 20.0 * s, 20.0 * s), INK, 1.8);
        if !t.compact {
            let words = Rect::new(b.x + t.add_side, b.y, b.w - 2 * t.add_side, b.h);
            p.g.text("일정 추가", self.f(13.0, 700, ""), words, INK, Align::Center);
            if t.cap > 0 {
                let h = self.p(19.0).max((self.mono(10.0).line + 4.0 * s).ceil() as i32);
                let cap = Rect::new(b.right() - self.p(m.add_pad) - t.cap, b.y + (b.h - h) / 2, t.cap, h);
                key_cap(p.g, "N", cap, 10.0, true, s);
            }
        }
        p.ring(&action, add.f(), 9.0 * s);
        p.hit_in(action, add, add.grown(self.p(3.0)));

        let side = self.p(36.0);
        let mut bx = add.x - self.p(m.add_margin) - self.p(6.0) - side;
        self.icon_button(p, Action::Page(1), Rect::new(bx, cy - side / 2, side, side), "right", 20.0);
        bx -= self.p(6.0) + t.today;
        let b = Rect::new(bx, cy - side / 2, t.today, side);
        self.button(p, &Action::Today, b, CARD, Color(0x9d8d73));
        p.g.text("오늘", self.f(12.0, 700, ""), b, INK, Align::Center);
        p.hit(Action::Today, b);
        bx -= self.p(6.0) + side;
        self.icon_button(p, Action::Page(-1), Rect::new(bx, cy - side / 2, side, side), "left", 20.0);
        bx -= self.p(10.0) + t.switch;
        let switch = Rect::new(bx, cy - side / 2, t.switch, side);
        p.boxed(switch, 8.0, SEARCH, Color(0xcdbfa5));
        let half = (switch.w - self.p(2.0)) / 2;
        for (i, label) in ["월간", "주간"].into_iter().enumerate() {
            let b = Rect::new(switch.x + self.p(1.0) + i as i32 * half, switch.y + self.p(1.0), half, switch.h - self.p(2.0));
            let (chosen, action) = ((i == 1) == self.week, Action::Week(i == 1));
            if chosen {
                p.boxed(b.grown(-self.p(2.0)), 6.0, CARD, Color(0x9d8d73));
            } else {
                if p.hover(&action) {
                    p.fill(b.grown(-self.p(2.0)), 6.0, Color(0xefe5d1));
                }
                p.ring(&action, b.f(), 6.0 * s);
                p.hit(action, b);
            }
            let ink = if chosen { INK } else { Color(0x7d6f58) };
            p.g.text(label, self.f(11.0, if chosen { 700 } else { 400 }, label), b, ink, Align::Center);
        }
        self.paint_filters(p);
        self.paint_weekdays(p);

        let r = l.bottom;
        p.g.rect(Rect::new(r.x, r.y, r.w, self.p(1.0)), Color(0xded2bb));
        let (row, x, ink) = (Rect::new(r.x, r.y + self.p(1.0), r.w, r.h - self.p(1.0)), r.x + self.p(14.0), Color(0x99886c));
        dot(p.g, x, row, 5.0 * s, ORANGE);
        let (count, f) = if self.week {
            let count = self.week_count();
            let f = text::font(s, 9.0, 400, Face::Mono, false, "");
            (count, f)
        } else {
            (self.count(), self.mono(9.0))
        };
        let w = text::width(&count, f);
        let end = r.right() - self.p(14.0);
        p.g.text(&count, f, Rect::new(end - w, row.y, w, row.h), ink, Align::Left);
        let hint = Rect::ltrb(x + self.p(10.0), row.y, end - w - self.p(16.0), row.bottom());
        if hint.w >= self.p(90.0) {
            let words = if self.week {
                "빈 시간을 누르거나 위아래로 끌어 일정 추가 · 날짜는 끌어서 옮기기"
            } else {
                "날짜 선택 · 한 번 더 누르면 일정 추가 · 여러 날짜를 끌면 기간 일정"
            };
            p.g.label(words, self.f(11.0, 400, ""), hint, ink, Align::Left);
        }
    }

    fn count(&self) -> String {
        let count = calendar::count_in_month(&self.rows, self.from, self.month);
        let year = self.month.year();
        let note = if !(2020..=2050).contains(&year) {
            " · 공휴일 자료 없음"
        } else if year > 2027 {
            " · 공휴일 예상"
        } else {
            ""
        };
        format!("{:02}월 · {count}개 일정{note}", self.month.month())
    }

    fn paint_filters(&self, p: &mut Painter) {
        let (s, m, r, sb) = (self.s, &self.m, self.l.filters, self.l.search_box);
        let room = r.h - self.p(m.toolbar.2);
        let h = self.p(30.0).max((self.lh(11.0) + 14.0 * s).ceil() as i32);
        let mut x = r.x + self.p(m.toolbar.1);
        for key in std::iter::once("all".to_owned()).chain(calendar::categories(&self.state.settings)) {
            let all = key == "all";
            let name = if all { "전체" } else { calendar::category_name(&self.state.settings, &key) };
            let active = self.filter.category == key;
            let f = self.f(11.0, if active { 700 } else { 400 }, name);
            let dot_w = if all { 0 } else { self.p(14.0) };
            let w = text::width(name, f) + 2 * self.p(m.chip_pad) + self.p(2.0) + dot_w;
            let chip = Rect::new(x, r.y + (room - h) / 2, w, h);
            // Categories that would run into the search box are left out.
            if chip.right() > sb.x - self.p(8.0) {
                break;
            }
            let action = Action::Filter(key.clone());
            if active {
                p.boxed(chip, 6.0, Color(0xf2ead9), INK);
            } else if p.hover(&action) {
                p.fill(chip, 6.0, Color(0xf4eddc));
            }
            let mut tx = chip.x + self.p(m.chip_pad) + self.p(1.0);
            if !all {
                dot(p.g, tx, chip, 8.0 * s, self.category(&key));
                tx += dot_w;
            }
            let ink = if active { INK } else { Color(0x716653) };
            p.g.text(name, f, Rect::new(tx, chip.y, chip.right() - tx, h), ink, Align::Left);
            p.ring(&action, chip.f(), 6.0 * s);
            p.hit(action, chip);
            x = chip.right() + self.p(5.0);
        }
        p.boxed(sb, 7.0, SEARCH, if self.search.focused() { INK } else { Color(0xdfd4bf) });
        let icon = Area::new((sb.x + self.p(10.0)) as f32, sb.y as f32 + (sb.h as f32 - 15.0 * s) / 2.0, 15.0 * s, 15.0 * s);
        p.g.icon("search", icon, Color(0x978b76), 1.8);
        let (cw, ch) = (self.cap_width("/", 9.0), self.p(16.0).max((self.mono(9.0).line + 2.0 * s).ceil() as i32));
        let cap = Rect::new(sb.right() - self.p(10.0) - cw, sb.y + (sb.h - ch) / 2, cw, ch);
        key_cap(p.g, "/", cap, 9.0, false, s);
        p.hit(Action::SearchBox, sb);
        let f = self.f(11.0, 400, "");
        let left = sb.x + self.p(10.0) + self.p(15.0) + self.p(6.0);
        let text_box = Rect::ltrb(left, sb.y + (sb.h - f.height) / 2, cap.x - self.p(6.0), 0);
        p.edit(&self.search, Rect::new(left, text_box.y, text_box.w.max(1), f.height), f);
    }

    fn paint_weekdays(&self, p: &mut Painter) {
        let r = self.l.weekdays;
        let back = Color(0xf9f3e7);
        p.g.rect(r, back);
        p.g.rect(Rect::new(r.x, r.y, r.w, self.p(1.0)), INK);
        p.g.rect(Rect::new(r.x, r.bottom() - self.p(1.0), r.w, self.p(1.0)), Color(0xd5c9b1));
        if self.week {
            return self.paint_week_header(p);
        }
        let (f, small) = (self.f(11.0, 700, ""), text::font(self.s, 8.0, 400, Face::Consolas, false, ""));
        for (d, english) in ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"].into_iter().enumerate() {
            let x = r.x + r.w * d as i32 / 7 + self.p(12.0);
            let ink = weekday_color(d as u32);
            let w = text::width(WEEKDAYS[d], f);
            p.g.text(WEEKDAYS[d], f, Rect::new(x, r.y, w, r.h), ink, Align::Left);
            p.g.text(english, small, Rect::new(x + w + self.p(5.0), r.y, self.p(40.0), r.h), ink.over(back, 0.55), Align::Left);
        }
    }

    pub fn category(&self, id: &str) -> Color {
        Color::parse(calendar::category_color(&self.state.settings, id))
    }

    fn paint_grid(&self, p: &mut Painter) {
        if self.week {
            return self.paint_week(p);
        }
        let last = self.rows.len().saturating_sub(7);
        for (i, (day, cell)) in self.cells().into_iter().enumerate() {
            self.paint_cell(p, day, cell, &self.rows[i], (i % 7 < 6, i < last));
        }
    }

    fn paint_cell(&self, p: &mut Painter, day: Day, cell: Rect, items: &[Occurrence], (line_right, line_below): (bool, bool)) {
        let (s, m) = (self.s, &self.m);
        let (this_month, today, chosen) = (day.first_of_month() == self.month, day == self.today, day == self.selected);
        let hover = p.pointer.hover.as_ref().and_then(Action::cell) == Some(day);
        let holiday = holidays().get(&day);
        let marked = self.drop == Some(Target::Day(day)) || self.range.is_some_and(|(a, b)| (a..=b).contains(&day));
        let back = match () {
            _ if chosen || marked => Color(0xfff1d1),
            _ if hover => Color(0xfff8e9),
            _ if !this_month => Color(0xf8f4eb),
            _ => CARD,
        };
        p.g.rect(cell, back);
        let one = self.p(1.0);
        if line_right {
            p.g.rect(Rect::new(cell.right() - one, cell.y, one, cell.h), LINE);
        }
        if line_below {
            p.g.rect(Rect::new(cell.x, cell.bottom() - one, cell.w, one), LINE);
        }
        if chosen {
            p.g.outline(cell.f(), 0.0, if today { ORANGE } else { Color(0xe6b259) }, 2.0 * s);
        }
        p.hit(Action::Cell(day), cell);
        p.push(cell, 0);
        let (x, w) = (cell.x + self.p(m.cell), cell.w - 2 * self.p(m.cell));
        let top = Rect::new(x + self.p(4.0), cell.y + self.p(3.0), w - self.p(8.0), self.p(m.day));
        p.hit_in(Action::CellTop(day), top, cell);
        let number = day.day().to_string();
        let f = self.f(m.day_css, if today { 800 } else { 600 }, &number);
        let mut circle = Rect::new(top.x, top.y, top.h, top.h);
        circle.w = circle.w.max(text::width(&number, f) + self.p(4.0));
        let mut ink = if holiday.is_some() { SUNDAY } else { weekday_color(day.weekday()) };
        if today {
            ink = WHITE;
            p.g.ellipse(circle.f(), ORANGE);
            let label = Rect::new(circle.right() + self.p(4.0), top.y, self.p(60.0), top.h);
            p.g.text("TODAY", self.f(8.0, 700, "TODAY"), label, Color(0xc85029), Align::Left);
        } else if !this_month {
            ink = ink.over(back, 0.36);
        }
        p.g.text(&number, f, circle, ink, Align::Center);
        let add = Rect::new(top.right() - self.p(21.0), top.y + (top.h - self.p(22.0)) / 2, self.p(21.0), self.p(22.0));
        if hover || chosen || (p.pointer.cues && p.focused(&Action::Cell(day))) {
            p.g.icon("plus", Area::new(add.x as f32 + 4.0 * s, add.y as f32 + 4.5 * s, 13.0 * s, 13.0 * s), Color(0xb8a88b), 1.8);
        }
        p.hit_in(Action::CellAdd(day), add, cell);
        let mut y = top.bottom() + self.p(2.0);
        if let Some(name) = holiday {
            let h = self.small_row(0.0);
            let label = Rect::new(x + self.p(3.0), y + one, w - self.p(6.0), h);
            p.g.label(name, self.f(10.0, 400, name), label, Color(0xc35149), Align::Left);
            p.hit_in(Action::CellHoliday(day), Rect::new(x, y, w, h + self.p(2.0)), cell);
            y += h + self.p(2.0);
        }
        let room = (cell.bottom() - self.p(3.0) - y).max(0);
        let (chip, stride) = (self.chip_height(), self.chip_height() + self.p(2.0));
        let mut slots = items.len();
        if slots as i32 > room / stride {
            slots = slots.min(((room - self.small_row(3.0)) / stride).max(0) as usize);
        }
        for o in &items[..slots] {
            y += self.p(2.0);
            self.paint_chip(p, o, day, Rect::new(x, y, w, chip));
            y += chip;
        }
        if items.len() > slots {
            let label = if slots > 0 { format!("+{}개 더 보기", items.len() - slots) } else { format!("일정 {}개", items.len()) };
            let f = self.f(10.0, 400, &label);
            let r = Rect::new(x, y, w.min(text::width(&label, f) + self.p(10.0)), self.small_row(3.0));
            let action = Action::CellMore(day);
            let ink = if p.hover(&action) { HOT } else { Color(0x8c7450) };
            p.g.text(&label, f, Rect::new(r.x + self.p(5.0), r.y + self.p(3.0), r.w, r.h - self.p(3.0)), ink, Align::Left);
            p.hit_in(action, r, cell);
        }
        p.pop();
        if p.pointer.cues && p.focused(&Action::Cell(day)) {
            p.g.outline(cell.f().grown(-2.0 * s), 0.0, ORANGE, 3.0 * s);
        }
    }

    fn paint_chip(&self, p: &mut Painter, o: &Occurrence, day: Day, r: Rect) {
        let (s, e) = (self.s, &*o.event);
        let action = |part| Action::Event { place: Place::Cell(day), id: e.id.clone(), start: o.start_date.clone(), part };
        let (body, check) = (action(Part::Body), action(Part::Check));
        let (over_check, finished) = (p.hover(&check), done(e, &o.start_date));
        let hover = over_check || p.hover(&body);
        let color = self.category(&e.category);
        let back = match (finished, hover) {
            (true, true) => DONE_HOVER,
            (true, false) => DONE_BACK,
            (false, true) => category_light(&e.category, color).mix(BLACK, 0.04),
            (false, false) => category_light(&e.category, color),
        };
        p.fill(r, 3.0, color);
        let inner = Area::new(r.x as f32 + 3.0 * s, r.y as f32, r.w as f32 - 3.0 * s, r.h as f32);
        p.g.corners(inner, [0.0, 3.0 * s, 3.0 * s, 0.0], back);
        let mut x = r.x + self.p(3.0) + self.p(4.0);
        let tick = Area::new(x as f32, r.y as f32 + ((r.h as f32 - 12.0 * s) / 2.0).floor(), 12.0 * s, 12.0 * s);
        check_box(p.g, tick, 4.0 * s, finished, over_check, s);
        let split = (tick.x + 14.0 * s).ceil() as i32;
        x += self.p(16.0);
        let mut right = r.right() - self.p(4.0);
        let mut mark = |icon: &str, size: f32, ink: Color| {
            right -= self.p(size);
            let y = r.y as f32 + (r.h as f32 - size * s) / 2.0;
            p.g.icon(icon, Area::new(right as f32, y, size * s, size * s), ink, 1.8);
            right -= self.p(4.0);
        };
        let ink = if finished { DONE } else { INK };
        if e.repeat != "none" {
            mark("repeat", 12.0, ink.over(back, 0.6));
        }
        if self.is_dday(o) {
            mark("flag", 11.0, Color(0xbd5169));
        }
        let key = day.key();
        if !e.start_time.is_empty() && o.start_date == key {
            let f = text::font(s, 10.0, 400, Face::Ui, finished, "");
            let w = text::width(&e.start_time, f);
            let ink = if finished { DONE } else { Color(0x766951) };
            p.g.text(&e.start_time, f, Rect::new(x, r.y, w, r.h), ink, Align::Left);
            x += w + self.p(4.0);
        }
        let continued = o.start_date < key;
        let title = if continued { format!("↳ {}", e.title) } else { e.title.clone() };
        let f = text::font(s, 10.0, 600, Face::Ui, finished, &title);
        p.g.label(&title, f, Rect::new(x, r.y, right - x, r.h), ink, Align::Left);
        self.fade(p, &e.id, &o.start_date, r);
        p.ring(&check, tick, 3.0 * s);
        p.ring(&body, r.f().grown(-2.0 * s), 3.0 * s);
        p.hit_in(body, Rect::ltrb(split, r.y, r.right(), r.bottom()), r);
        p.hit_in(check, Rect::ltrb(r.x, r.y, split, r.bottom()), r);
    }

    // ---- Search results ----
    fn result_row(&self) -> i32 {
        (self.lh(12.0) + 23.0 * self.s).ceil() as i32
    }

    fn results_height(&self) -> i32 {
        let (n, p) = (self.found.len().min(self.limits[List::Search as usize]) as i32, |v: f32| self.p(v));
        let head = p(1.0) + p(16.0) + self.lh(12.0).ceil() as i32 + p(12.0) + p(8.0);
        let none = if n == 0 { (css(11.0) * 1.8 * self.s).ceil() as i32 + p(28.0) } else { 0 };
        let more = if self.found.len() as i32 > n { self.more_height() + p(12.0) } else { 0 };
        head + n * self.result_row() + none + more
    }

    fn paint_results(&self, p: &mut Painter) {
        let (r, s) = (self.l.results, self.s);
        if r.empty() {
            return;
        }
        p.g.rect(Rect::new(r.x, r.y, r.w, self.p(1.0)), LINE);
        let scroll = self.scrolls[List::Search as usize];
        p.push(Rect::new(r.x, r.y + self.p(1.0), r.w, r.h - self.p(1.0)), -scroll.offset);
        let w = r.w - self.p(40.0) - if scroll.needed() { self.p(12.0) } else { 0 };
        let (x, mut y) = (r.x + self.p(20.0), r.y + self.p(17.0));
        let head = format!("전체 기간 검색 결과 · {}건", self.found.len());
        let f = self.f(12.0, 700, &head);
        let h = f.line.ceil() as i32;
        p.g.text(&head, f, Rect::new(x, y, w, h), Color(0x897451), Align::Left);
        y += h + self.p(12.0);
        if self.found.is_empty() {
            let line = Rect::new(x, y + self.p(14.0), w, (css(11.0) * 1.8 * s).ceil() as i32);
            p.g.text("제목이나 메모에 맞는 일정이 없어요.", self.f(11.0, 400, ""), line, Color(0xa29276), Align::Center);
        }
        let limit = self.limits[List::Search as usize];
        for e in self.found.iter().take(limit) {
            let row = Rect::new(x, y, w, self.result_row());
            y += row.h;
            let action = Action::Event { place: Place::Search, id: e.id.clone(), start: e.start_date.clone(), part: Part::Body };
            if p.g.shows(row) {
                if p.hover(&action) {
                    p.g.rect(row, Color(0xfff3dc));
                }
                p.g.dashes(Rect::new(row.x, row.bottom() - self.p(1.0), row.w, self.p(1.0)), LINE);
                dot(p.g, row.x + self.p(4.0), row, 8.0 * s, self.category(&e.category));
                let date = format!("{}{}", e.start_date, if e.repeat == "none" { "" } else { " · 반복" });
                let df = self.f(10.0, 400, &date);
                let dw = text::width(&date, df);
                p.g.text(&date, df, Rect::new(row.right() - self.p(4.0) - dw, row.y, dw, row.h), Color(0x8c7a5e), Align::Left);
                let title = Rect::ltrb(row.x + self.p(22.0), row.y, row.right() - self.p(14.0) - dw, row.bottom());
                p.g.label(&e.title, self.f(12.0, 700, &e.title), title, INK, Align::Left);
                p.ring(&action, row.f(), 4.0 * s);
            }
            p.hit(action, row);
        }
        if self.found.len() > limit {
            self.paint_more(p, List::Search, self.found.len(), Rect::new(x, y + self.p(6.0), w, self.more_height()));
        }
        p.pop();
        scroll.paint(p.g, s);
    }

    fn paint_more(&self, p: &mut Painter, list: List, total: usize, r: Rect) {
        let action = Action::More(list);
        p.boxed(r, 9.0, if p.hover(&action) { HOVER } else { Color(0xfff9ee) }, LINE);
        let label = format!("더 보기 · {} / {total}개", self.limits[list as usize]);
        p.g.text(&label, self.f(12.0, 400, &label), r, SOFT, Align::Center);
        p.ring(&action, r.f(), 9.0 * self.s);
        p.hit(action, r);
    }

    // ---- Day panel ----
    /// Draws a panel heading; returns its middle and where the title ends.
    fn heading(&self, p: &Painter, panel: Rect, kicker: Option<&str>, title: &str, chip: Option<String>) -> (i32, i32) {
        let (s, m) = (self.s, &self.m);
        let x = panel.x + self.p(1.0) + self.p(m.section.1);
        let top = panel.y + self.p(1.0) + self.p(m.section.0);
        let cy = top + (self.section_height() - self.p(m.section.0) - self.p(m.section.2)) / 2;
        let (kf, f) = (self.f(8.0, 700, kicker.unwrap_or("")), self.f(17.0, 700, title));
        let kicker = kicker.filter(|_| !m.short);
        let (kh, h) = (if kicker.is_some() { kf.line.ceil() as i32 + self.p(6.0) } else { 0 }, f.line.ceil() as i32);
        let y = cy - (kh + h) / 2;
        if let Some(words) = kicker {
            p.g.spaced(words, kf, x as f32, Rect::new(x, y, panel.w, kh - self.p(6.0)), Color(0x9c8c72), 1.1 * s);
        }
        p.g.spaced(title, f, x as f32, Rect::new(x, y + kh, panel.w, h), INK, -0.6 * s);
        let end = x + text::spaced_width(title, f, -0.6 * s) as i32;
        if let Some(label) = chip {
            let f = text::font(s, 10.0, 400, Face::Consolas, false, "");
            let ch = (f.line + 6.0 * s).ceil() as i32;
            let r = Rect::new(end + self.p(6.0), y + kh + (h - ch) / 2, text::width(&label, f) + self.p(12.0), ch);
            p.boxed(r, 5.0, Color(0xf1eadb), Color(0xdfd4bd));
            p.g.text(&label, f, r, Color(0x8e7b5b), Align::Center);
        }
        (cy, end)
    }

    fn paint_day(&self, p: &mut Painter) {
        let (s, panel) = (self.s, self.l.day);
        self.panel(p, panel);
        let kicker = if self.selected == self.today { "오늘의 계획" } else { "선택한 날짜" };
        let (cy, end) = self.heading(p, panel, Some(kicker), &calendar::format_day(self.selected), None);
        let side = self.p(30.0);
        let add = Rect::new(panel.right() - self.p(1.0) - self.p(self.m.section.1) - side, cy - side / 2, side, side);
        self.button(p, &Action::DayAdd, add, Color(0xfff2d6), Color(0xceba96));
        p.g.icon("plus", add.f().grown(-7.5 * s), INK, 1.8);
        p.hit(Action::DayAdd, add);
        if self.overdue > 0 {
            // Shorter words in a narrow column, so the pill never covers the date.
            let n = self.overdue;
            let words = [format!("놓친 일정 {n}"), format!("놓친 {n}"), n.to_string()];
            let width = |t: &String| text::width(t, self.f(10.0, 700, t)) + self.p(16.0);
            let room = add.x - self.p(16.0) - end;
            let label = words.iter().find(|t| width(t) <= room).unwrap_or(&words[2]);
            let pill = Rect::new(add.x - self.p(8.0) - width(label), cy - self.p(12.0), width(label), self.p(24.0));
            let action = Action::Open(Screen::Overdue);
            p.boxed(pill, 12.0, Color(if p.hover(&action) { 0xffd9c9 } else { 0xffeadf }), Color(0xe8a58a));
            p.g.text(label, self.f(10.0, 700, label), pill, Color(0xb04a2a), Align::Center);
            p.ring(&action, pill.f(), 12.0 * s);
            p.hit(action, pill);
        }
        let (list, scroll) = (self.l.day_list, self.scrolls[List::Day as usize]);
        let w = list.w - self.p(32.0) - if scroll.needed() { self.p(12.0) } else { 0 };
        p.push(list, -scroll.offset);
        let mut y = list.y;
        if self.day_rows.is_empty() {
            self.paint_empty_day(p, Rect::new(list.x + self.p(16.0), y, w, 0));
        }
        let limit = self.limits[List::Day as usize];
        for o in self.day_rows.iter().take(limit) {
            let card = Rect::new(list.x + self.p(16.0), y, w, self.card_height(o, w));
            self.paint_card(p, o, card);
            y = card.bottom() + self.p(8.0);
        }
        if self.day_rows.len() > limit {
            let r = Rect::new(list.x + self.p(16.0), y - self.p(2.0), w, self.more_height());
            self.paint_more(p, List::Day, self.day_rows.len(), r);
        }
        p.pop();
        scroll.paint(p.g, s);
    }

    fn day_height(&self, w: i32) -> i32 {
        let s = self.s;
        if self.day_rows.is_empty() {
            let (top, bottom, art, _, below) = self.m.empty;
            let words = self.lh(12.0) + 6.0 * s + css(10.0) * 3.6 * s + self.lh(11.0) + 10.0 * s;
            return ((top + art + below + bottom) * s + words).ceil() as i32;
        }
        let limit = self.limits[List::Day as usize];
        let cards: i32 = self.day_rows.iter().take(limit).map(|o| self.card_height(o, w) + self.p(8.0)).sum();
        let more = if self.day_rows.len() > limit { self.more_height() + self.p(12.0) } else { 0 };
        cards - self.p(8.0) + more
    }

    fn card_text_width(&self, w: i32) -> i32 {
        w - self.p(4.0) - self.p(1.0) - self.p(36.0) - self.p(12.0) - self.p(34.0) - self.p(1.0)
    }

    fn card_height(&self, o: &Occurrence, w: i32) -> i32 {
        let (s, e, w) = (self.s, &*o.event, self.card_text_width(w));
        let lines = |text: &str, css: f32, weight| text::wrap(text, self.f(css, weight, text), w).len() as f32;
        let mut h = 31.0 * s + css(11.0) * 1.5 * s + lines(&e.title, 12.0, 700) * css(12.0) * 1.6 * s;
        if !e.note.is_empty() {
            h += 5.0 * s + lines(&e.note, 10.0, 400) * css(10.0) * 1.7 * s;
        }
        if o.start_date != o.end_date || e.repeat != "none" {
            h += 6.0 * s + css(11.0) * 1.7 * s;
        }
        h.max(62.0 * s).ceil() as i32
    }

    fn paint_card(&self, p: &mut Painter, o: &Occurrence, card: Rect) {
        let (s, e, finished) = (self.s, &*o.event, done(&o.event, &o.start_date));
        let action = |part| Action::Event { place: Place::Panel, id: e.id.clone(), start: o.start_date.clone(), part };
        let [body, check, flag, trash] = [Part::Body, Part::Check, Part::Flag, Part::Trash].map(action);
        let hover = [&body, &check, &flag, &trash].iter().any(|a| p.hover(a));
        let color = self.category(&e.category);
        let back = match (finished, hover) {
            (true, true) => DONE_HOVER,
            (true, false) => DONE_BACK,
            (false, true) => category_light(&e.category, color),
            (false, false) => Color(0xfffdf8),
        };
        let mut x = card.x + self.p(14.0);
        let size = 16.0 * s;
        let tick = Area::new(x as f32, (card.y as f32 + (card.h as f32 - size) / 2.0).floor(), size, size);
        let actions = card.right() - self.p(34.0);
        let split = (tick.x + size) as i32 + self.p(6.0);
        if p.g.shows(card.grown(self.p(4.0))) {
            // A card with a thick colored left edge.
            p.g.fill(card.f(), 8.0 * s, Color(0xe5dac7));
            p.push(Rect::new(card.x, card.y, self.p(8.0), card.h), 0);
            p.g.fill(card.f(), 8.0 * s, color);
            p.pop();
            let inner = Area::new(card.x as f32 + 4.0 * s, card.y as f32 + s, card.w as f32 - 5.0 * s, card.h as f32 - 2.0 * s);
            p.g.corners(inner, [4.0 * s, 7.0 * s, 7.0 * s, 4.0 * s], back);
            check_box(p.g, tick, 5.0 * s, finished, p.hover(&check), s);
            x += self.p(26.0);
            let w = actions - self.p(12.0) - x;
            let mut y = card.y + self.p(12.0);
            let time = match (e.start_time.is_empty(), e.end_time.is_empty()) {
                (true, _) => "종일".to_owned(),
                (_, true) => e.start_time.clone(),
                _ => format!("{} – {}", e.start_time, e.end_time),
            };
            let name = calendar::category_name(&self.state.settings, &e.category);
            let tag = if self.is_dday(o) { " · D-day" } else { "" };
            let (f, h) = (self.f(11.0, 400, ""), (css(11.0) * 1.5 * s).round() as i32);
            // The category name is cut first, so the time and the D-day tag keep their place.
            let (time_w, tag_w, name_w) = (text::width(&time, f), text::width(tag, f), text::width(name, f));
            let name_room = name_w.min(w - time_w - self.p(8.0) - tag_w);
            p.g.label(&time, f, Rect::new(x, y, w - tag_w, h), SOFT, Align::Left);
            p.g.text(tag, f, Rect::new(x + w - tag_w, y, tag_w, h), SOFT, Align::Left);
            if name_room == name_w || name_room >= self.p(24.0) {
                p.g.label(name, f, Rect::new(x + w - tag_w - name_room, y, name_room, h), SOFT, Align::Left);
            }
            y += h + self.p(5.0);
            let title = text::font(s, 12.0, 700, Face::Ui, finished, &e.title);
            let ink = if finished { DONE } else { INK };
            y += p.g.paragraph(&e.title, title, Rect::new(x, y, w, 0), css(12.0) * 1.6 * s, ink, Align::Left);
            if !e.note.is_empty() {
                y += self.p(5.0);
                let f = self.f(10.0, 400, &e.note);
                y += p.g.paragraph(&e.note, f, Rect::new(x, y, w, 0), css(10.0) * 1.7 * s, Color(0x93836a), Align::Left);
            }
            y += self.p(6.0);
            let h = (css(11.0) * 1.7 * s).round() as i32;
            if o.start_date != o.end_date {
                let [from, to] = [&o.start_date, &o.end_date].map(|k| calendar::format_short(rules::date(k)));
                let span = format!("{from} – {to}");
                p.g.text(&span, f, Rect::new(x, y, w, h), SOFT, Align::Left);
                x += text::width(&span, f);
            }
            if e.repeat != "none" {
                let space = text::width(" ", f);
                x += space;
                p.g.icon("repeat", Area::new(x as f32, y as f32 + (h as f32 - 12.0 * s) / 2.0, 12.0 * s, 12.0 * s), SOFT, 1.8);
                x += self.p(12.0) + space;
                p.g.text(&calendar::repeat_label(&e.repeat), f, Rect::new(x, y, w, h), SOFT, Align::Left);
            }
        }
        let (side, chosen) = (self.p(26.0), self.is_dday(o));
        let at = Rect::new(card.right() - self.p(6.0) - side, card.y + (card.h - self.p(54.0)) / 2, side, side);
        let below = at.moved(0, self.p(28.0));
        let (over_flag, over_trash) = (p.hover(&flag), p.hover(&trash));
        if over_flag || chosen {
            p.boxed(at, 6.0, ROSE, Color(0xe5adbc));
        }
        if over_trash {
            p.boxed(below, 6.0, Color(0xffe8dd), Color(0xedc3ae));
        }
        p.g.icon("flag", at.f().grown(-6.0 * s), Color(if over_flag || chosen { 0xa13e58 } else { 0xae9d7f }), 1.8);
        p.g.icon("trash", below.f().grown(-6.0 * s), Color(if over_trash { 0xb34d35 } else { 0xae9d7f }), 1.8);
        self.fade(p, &e.id, &o.start_date, card);
        p.ring(&check, tick, 5.0 * s);
        p.ring(&flag, at.f().grown(-3.0 * s), 6.0 * s);
        p.ring(&trash, below.f().grown(-3.0 * s), 6.0 * s);
        p.ring(&body, card.f().grown(-3.0 * s), 8.0 * s);
        p.hit_in(body, Rect::ltrb(split, card.y, actions, card.bottom()), card);
        p.hit_in(check, Rect::ltrb(card.x, card.y, split, card.bottom()), card);
        p.hit_in(flag, at, card);
        p.hit_in(trash, below, card);
    }

    fn paint_empty_day(&self, p: &mut Painter, r: Rect) {
        let (s, (top, _, art, icon, below)) = (self.s, self.m.empty);
        let filtered = self.filter != Filter::default();
        let (size, cx) = (art * s, r.x as f32 + r.w as f32 / 2.0);
        let mut y = r.y + self.p(top);
        let a = Area::new(cx - size / 2.0, y as f32, size, size);
        let frame = crate::svg::round(art - 1.5, art - 1.5, 12.0, 0.75);
        p.g.shape(&frame, a, art, -5.0, Color(0xfbf3e2));
        p.g.dashed_shape(&frame, a, art, -5.0, 1.5, Color(0xc8b793));
        p.g.icon("calendar", a.grown((icon * s - size) / 2.0), Color(0xb79960), 1.8);
        y += size as i32 + self.p(below);
        let (title, hint) = if filtered {
            ("조건에 맞는 일정이 없어요", "다른 분류나 검색어를 확인해 보세요.")
        } else {
            ("아직은 비어 있는 하루", "새로운 계획을 하나 적어볼까요?")
        };
        let f = self.f(12.0, 600, title);
        let h = f.line.ceil() as i32;
        p.g.text(title, f, Rect::new(r.x, y, r.w, h), Color(0x89795d), Align::Center);
        y += h + self.p(6.0);
        let small = self.f(10.0, 400, hint);
        y += p.g.paragraph(hint, small, Rect::new(r.x, y, r.w, 0), css(10.0) * 1.8 * s, Color(0xad9e85), Align::Center);
        let label = "+ 일정 추가하기";
        let f = self.f(11.0, 700, label);
        let w = text::width(label, f) + self.p(10.0);
        let b = Rect::new(cx as i32 - w / 2, y, w, f.line.ceil() as i32 + self.p(10.0));
        let ink = if p.hover(&Action::EmptyAdd) { HOT } else { Color(0xb96936) };
        p.g.text(label, f, Rect::new(b.x, b.y + self.p(10.0), b.w, b.h - self.p(10.0)), ink, Align::Center);
        p.ring(&Action::EmptyAdd, b.f(), 6.0 * s);
        p.hit(Action::EmptyAdd, b);
    }

    // ---- Tasks ----
    fn task_height(&self, t: &Task, w: i32) -> i32 {
        let (s, line) = (self.s, css(11.0) * 1.7 * self.s);
        let lines = text::wrap(&t.title, self.f(11.0, 400, &t.title), w - self.p(48.0)).len() as f32;
        let due = if t.due_date.is_empty() { 0.0 } else { 3.0 * s + line };
        (25.0 * s + lines * line + due).ceil() as i32
    }

    fn tasks_height(&self, w: i32) -> i32 {
        if self.tasks.is_empty() {
            return (28.0 * self.s + css(11.0) * 1.8 * self.s).ceil() as i32;
        }
        let limit = self.limits[List::Tasks as usize];
        let more = if self.tasks.len() > limit { self.more_height() + self.p(12.0) } else { 0 };
        self.tasks.iter().take(limit).map(|t| self.task_height(t, w)).sum::<i32>() + more
    }

    /// Where the due date of a new task is edited.
    pub fn due_field(&self) -> Rect {
        let r = self.l.due;
        let x = r.x + text::width("마감일", self.f(9.0, 400, "")) + self.p(3.0);
        let h = Parts::height(self.s, true);
        Rect::new(x, r.y + (r.h - h) / 2, self.due.compact_width(self.s), h)
    }

    fn paint_tasks(&self, p: &mut Painter) {
        let (s, l, panel) = (self.s, &self.l, self.l.tasks);
        self.panel(p, panel);
        if self.drop == Some(Target::Tasks) {
            let a = panel.f().grown(-4.0 * s);
            p.g.fill(a, 13.0 * s, Color(0xf3f8ee));
            let path = crate::svg::round(a.w - 2.0 * s, a.h - 2.0 * s, 12.0 * s, s);
            p.g.dashed_shape(&path, a, a.w, 0.0, 2.0 * s, Color(0x92b576));
        }
        let (all, finished) = (self.state.tasks.len(), self.state.tasks.iter().filter(|t| t.done).count());
        let (cy, _) = self.heading(p, panel, None, "할 일", Some(format!("{finished}/{all}")));
        let f = self.f(31.0, 400, "✿");
        let (w, h) = (text::width("✿", f), f.line.ceil() as i32);
        let flower = Rect::new(panel.right() - self.p(1.0) - self.p(self.m.section.1) - w, cy - h / 2, w, h);
        p.g.text("✿", f, flower, Color(0xb3c995), Align::Left);

        let e = l.entry;
        p.boxed(e, 7.0, Color(0xfffaf0), if self.task_title.focused() { ORANGE } else { Color(0xd9ccb3) });
        p.hit(Action::TaskBox, e);
        let side = self.p(24.0);
        let add = Rect::new(e.right() - self.p(9.0) - side, e.y + (e.h - side) / 2, side, side);
        let green = Color(0xc5e5b6);
        p.boxed(add, 6.0, if p.hover(&Action::TaskAdd) { green.mix(BLACK, 0.04) } else { green }, INK);
        p.g.icon("plus", add.f().grown(-2.6 * s), INK, 2.0);
        p.ring(&Action::TaskAdd, add.f(), 6.0 * s);
        p.hit(Action::TaskAdd, add);
        let f = self.f(11.0, 400, "");
        let left = e.x + self.p(9.0);
        let r = Rect::new(left, e.y + (e.h - f.height) / 2, (add.x - self.p(8.0) - left).max(1), f.height);
        p.edit(&self.task_title, r, f);

        let (r, f, ink) = (l.due, self.f(9.0, 400, ""), Color(0x9d8a6a));
        p.g.text("마감일", f, r, ink, Align::Left);
        let due = self.due_field();
        let look = FieldLook { compact: true, focused: p.focused(&Action::TaskDue), icon_hover: p.hover(&Action::TaskDueIcon) };
        self.due.paint(p.g, due, look, s);
        p.hit(Action::TaskDue, due);
        p.hit_in(Action::TaskDueIcon, self.due.icon(due, s, true).grown(self.p(4.0)), due);
        let (label, w) = ("완료 숨기기", text::width("완료 숨기기", f));
        let hide = Rect::new(r.right() - w - self.p(14.0), r.y, w + self.p(14.0), r.h);
        let tick = Area::new(hide.x as f32, r.y as f32 + (r.h as f32 - 11.0 * s) / 2.0, 11.0 * s, 11.0 * s);
        let action = Action::HideCompleted;
        check_box(p.g, tick, 5.0 * s, self.state.settings.hide_completed, p.hover(&action), s);
        p.g.text(label, f, Rect::new(hide.x + self.p(14.0), r.y, w, r.h), ink, Align::Left);
        p.ring(&action, tick, 5.0 * s);
        p.hit(action, hide);

        p.fill(l.progress, 3.0, Color(0xf0e9d9));
        if finished > 0 {
            let part = l.progress.w * finished as i32 / all as i32;
            p.push(Rect::new(l.progress.x, l.progress.y, part, l.progress.h), 0);
            p.fill(l.progress, 3.0, Color(0x92b576));
            p.pop();
        }
        let (list, scroll) = (l.task_list, self.scrolls[List::Tasks as usize]);
        let w = list.w - self.p(32.0) - if scroll.needed() { self.p(12.0) } else { 0 };
        p.push(list, -scroll.offset);
        self.paint_task_rows(p, Rect::new(list.x + self.p(16.0), list.y + self.p(5.0), w, 0));
        p.pop();
        scroll.paint(p.g, s);
    }

    fn paint_task_rows(&self, p: &mut Painter, area: Rect) {
        let (s, line) = (self.s, css(11.0) * 1.7 * self.s);
        if self.tasks.is_empty() {
            let all = !self.state.tasks.is_empty();
            let words =
                if all { "오늘도 하나씩, 모두 해냈어요. ✓" } else { "머릿속 할 일을 여기에 내려놓으세요." };
            let r = Rect::new(area.x, area.y + self.p(14.0), area.w, 0);
            p.g.paragraph(words, self.f(11.0, 400, words), r, css(11.0) * 1.8 * s, Color(0xa29276), Align::Center);
            return;
        }
        let limit = self.limits[List::Tasks as usize];
        let shown = self.tasks.len().min(limit);
        let mut y = area.y;
        for (i, t) in self.tasks.iter().take(limit).enumerate() {
            let row = Rect::new(area.x, y, area.w, self.task_height(t, area.w));
            y += row.h;
            let action = |part| Action::Task { id: t.id.clone(), part };
            let (check, trash) = (action(Part::Check), action(Part::Trash));
            p.hit(action(Part::Body), row);
            let tick = Area::new(row.x as f32, (row.y as f32 + 12.0 * s + (line - 16.0 * s) / 2.0).floor(), 16.0 * s, 16.0 * s);
            let del = Rect::new(row.right() - self.p(16.0), row.y + self.p(14.0), self.p(16.0), self.p(16.0));
            if p.g.shows(row) {
                if t.done {
                    p.g.rect(row, DONE_BACK);
                }
                if i + 1 < shown || self.tasks.len() > shown {
                    p.g.dashes(Rect::new(row.x, row.bottom() - self.p(1.0), row.w, self.p(1.0)), Color(0xe1d6c1));
                }
                check_box(p.g, tick, 5.0 * s, t.done, p.hover(&check), s);
                let f = text::font(s, 11.0, 400, Face::Ui, t.done, &t.title);
                let ink = if t.done { DONE } else { INK };
                let words = Rect::new(row.x + self.p(24.0), row.y + self.p(12.0), row.w - self.p(48.0), 0);
                let h = p.g.paragraph(&t.title, f, words, line, ink, Align::Left);
                if !t.due_date.is_empty() {
                    let today = self.today.key();
                    let late = !t.done && t.due_date < today;
                    let mut label = calendar::format_short(rules::date(&t.due_date));
                    if late {
                        label.push_str(" · 기한 지남");
                    } else if !t.done {
                        let _ = write!(label, " · {}", rules::dday(&t.due_date, &today));
                    }
                    let r = Rect::new(words.x, words.y + h + self.p(3.0), words.w, line.round() as i32);
                    p.g.text(&label, self.f(11.0, 400, &label), r, if late { Color(0xc05b46) } else { SOFT }, Align::Left);
                }
                let ink = Color(if p.hover(&trash) { 0xb34736 } else { 0xc6bba6 });
                p.g.icon("trash", Area::new(del.x as f32 + 3.0 * s, del.y as f32 + 1.5 * s, 13.0 * s, 13.0 * s), ink, 1.8);
                self.fade(p, &t.id, "", row);
            }
            p.ring(&check, tick, 5.0 * s);
            p.ring(&trash, del.f(), 4.0 * s);
            p.hit_in(check, Rect::new(row.x, row.y, self.p(24.0), row.h), row);
            p.hit_in(trash, del.grown(self.p(3.0)), row);
        }
        if self.tasks.len() > shown {
            let r = Rect::new(area.x, y + self.p(6.0), area.w, self.more_height());
            self.paint_more(p, List::Tasks, self.tasks.len(), r);
        }
    }

    fn paint_notice(&self, p: &mut Painter) {
        let (s, r, on) = (self.s, self.l.notice, self.state.settings.desktop_popups);
        let action = Action::Open(Screen::Notifications);
        p.boxed(r, 13.0, Color(if p.hover(&action) { 0xffe7b0 } else { 0xffedc5 }), LINE);
        let pad = self.p(if on { 12.0 } else { self.m.notice.1 });
        let (mut x, cy) = (r.x + pad + self.p(1.0), r.center_y());
        p.g.icon("bell", Area::new(x as f32, cy as f32 - 10.0 * s, 20.0 * s, 20.0 * s), Color(0xb88c42), 1.8);
        x += self.p(31.0);
        let title = if on { "데스크톱 알림이 켜져 있어요" } else { "일정 알림을 켜둘까요?" };
        let (f, h) = (self.f(11.0, 700, title), (css(11.0) * 1.33 * s).ceil() as i32);
        let w = r.right() - pad - self.p(25.0) - x;
        if on {
            p.g.label(title, f, Rect::new(x, cy - h / 2, w, h), INK, Align::Left);
        } else {
            let (words, sf) = ("실행 중인 동안, 놓치지 않도록.", self.f(11.0, 400, ""));
            let sh = sf.line.ceil() as i32;
            let top = cy - (h + self.p(4.0) + sh) / 2;
            p.g.label(title, f, Rect::new(x, top, w, h), INK, Align::Left);
            p.g.label(words, sf, Rect::new(x, top + h + self.p(4.0), w, sh), SOFT, Align::Left);
        }
        let arrow = Area::new((r.right() - pad - self.p(15.0)) as f32, cy as f32 - 7.0 * s, 14.0 * s, 14.0 * s);
        p.g.icon("right", arrow, INK, 1.8);
        p.ring(&action, r.f(), 13.0 * s);
        p.hit(action, r);
    }

    fn paint_footer(&self, p: &mut Painter) {
        let (s, r) = (self.s, self.l.footer);
        let y = r.y + self.p(self.m.foot.0);
        let row = Rect::new(r.x, y, r.w, r.bottom() - y);
        let (mark, ink) = if self.failed { (0xc05b46, 0xc05b46) } else { (0x72a464, 0xa18d6c) };
        dot(p.g, r.x + self.p(1.0), row, 5.0 * s, Color(mark));
        let words = Rect::new(r.x + self.p(12.0), y, r.w / 2, row.h);
        p.g.text(&self.status, self.f(9.0, 400, &self.status), words, Color(ink), Align::Left);
        let version = concat!("v", env!("CARGO_PKG_VERSION"));
        let vf = self.mono(9.0);
        let x = r.right() - text::width(version, vf);
        p.g.text(version, vf, Rect::new(x, y, r.right() - x, row.h), Color(0x7e6c4d), Align::Left);
        let (f, help) = (self.f(10.0, 400, ""), "사용법 · 단축키 ");
        let (hw, aw) = (text::width(help, f), text::width("↗", f));
        let link = Rect::new(x - self.p(19.0) - hw - aw, y, hw + aw, row.h);
        let action = Action::Open(Screen::Help);
        let (ink, arrow) = if p.hover(&action) { (HOT, HOT) } else { (Color(0x7e6c4d), Color(0xc48140)) };
        p.g.text(help, f, link, ink, Align::Left);
        p.g.text("↗", f, Rect::new(link.x + hw, y, aw, row.h), arrow, Align::Left);
        p.ring(&action, link.f(), 4.0 * s);
        p.hit(action, link);
    }
}

/// A round dot, vertically in the middle of `row`.
fn dot(g: &Canvas, x: i32, row: Rect, size: f32, color: Color) {
    g.ellipse(Area::new(x as f32, row.y as f32 + ((row.h as f32 - size) / 2.0).floor(), size, size), color);
}

/// The calendar with a tick from the app icon.
fn brand(g: &Canvas, a: Area) {
    let ink = Color(0x26201a);
    let front = "M14 4h30a12 12 0 0 1 12 12v28a12 12 0 0 1-12 12H14a12 12 0 0 1-12-12V16a12 12 0 0 1 12-12Z";
    let back = "M16 8h30a12 12 0 0 1 12 12v28a12 12 0 0 1-12 12H16a12 12 0 0 1-12-12V20a12 12 0 0 1 12-12Z";
    g.shape(back, a, 64.0, -5.0, ink);
    g.shape(front, a, 64.0, -5.0, Color(0xff7447));
    g.shape_line(front, a, 64.0, -5.0, 3.0, ink);
    g.shape_line("M3 22h52M17 2v11M40 2v11", a, 64.0, -5.0, 4.0, ink);
    g.shape_line("M17 37l8 8 15-16", a, 64.0, -5.0, 5.0, CARD);
}

/// Four toes and a pad.
fn paw(g: &Canvas, a: Area) {
    static PATH: OnceLock<String> = OnceLock::new();
    let path = PATH.get_or_init(|| {
        let mut path = String::from(
            "M12.5 10c-3.1 0-3.8 2.3-6 4.2-2.1 1.8-1.5 5.3 1.2 5.8 1.7.3 3-.8 4.8-.8s3.1 1.1 4.8.8c2.7-.5 3.3-4 1.2-5.8-2.2-1.9-2.9-4.2-6-4.2Z",
        );
        for (x, y, turn) in [(5.0f32, 8.0f32, -25.0f32), (10.0, 4.5, -8.0), (15.0, 4.5, 8.0), (20.0, 8.0, 25.0)] {
            let (dx, dy) = (3.0 * turn.to_radians().sin(), -3.0 * turn.to_radians().cos());
            let (x1, y1, x2, y2) = (x + dx, y + dy, x - dx, y - dy);
            let _ = write!(path, "M{x1} {y1}A2.2 3 {turn} 1 1 {x2} {y2}A2.2 3 {turn} 1 1 {x1} {y1}Z");
        }
        path
    });
    g.shape(path, a, 24.0, -12.0, Color(0x8b5a3c));
}

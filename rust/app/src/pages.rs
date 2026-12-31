//! Dialogs that show something: a day's schedules, the coming week, missed ones, the D-day picker,
//! the pet diary, help and the quick tour.
use crate::canvas::{Align, Area, Color, Rect, WHITE};
use crate::dialog::{Content, Dialog, Item, Kind, Spot};
use crate::text::{self, css, Face};
use crate::theme::*;
use crate::ui::{Action, Do, Painter, Part, Place};
use crate::view::View;
use petcalendar_core::calendar;
use petcalendar_core::calendar::compare_titles;
use petcalendar_core::date::Day;
use petcalendar_core::model::{Occurrence, Settings};
use petcalendar_core::rules::{self, done};
use std::rc::Rc;
use windows::Win32::Foundation::HWND;

/// How many schedules the D-day picker shows at first and adds with each "더 보기".
const PAGE_DDAY: usize = 60;
const NOTE: Color = Color(0x93836a);
const PALE: Color = Color(0xa29276);
const HEAD: Color = Color(0x8c7450);
const SOFT: Color = Color(0x79694f);

pub enum Page {
    Day(Day),
    Upcoming,
    Overdue,
    Dday { search: usize, limit: usize, clear: usize, open: usize },
    Diary,
    Help,
    Tour { step: usize, back: usize, next: usize, pet: usize, blocks: [usize; 4] },
    Settings(Box<crate::settings::SettingsForm>),
}

impl Page {
    /// For tests.
    pub fn name(&self) -> &'static str {
        match self {
            Page::Day(_) => "day",
            Page::Upcoming => "upcoming",
            Page::Overdue => "overdue",
            Page::Dday { .. } => "dday",
            Page::Diary => "diary",
            Page::Help => "help",
            Page::Tour { .. } => "tour",
            Page::Settings(_) => "settings",
        }
    }
}

fn high(line: f32) -> i32 {
    line.ceil() as i32
}

/// A message where a list would be.
fn empty_height(s: f32) -> i32 {
    high(css(11.0) * 1.8 * s + 36.0 * s)
}
fn paint_empty(p: &Painter, r: Rect, words: &str) {
    let s = p.s;
    let at = Rect::new(r.x + px(4.0, s), r.y + px(18.0, s), r.w - px(8.0, s), 0);
    p.g.paragraph(words, font(s, 11.0, 400, words), at, css(11.0) * 1.8 * s, PALE, Align::Center);
}

// ---- Schedules as cards ----
pub struct Row {
    id: String,
    start: String,
    /// Shown above the first card of a date.
    header: Option<String>,
    time: String,
    tags: String,
    title: String,
    note: String,
    color: Color,
    light: Color,
    done: bool,
}

pub struct Rows {
    rows: Vec<Row>,
    /// Each card offers to move its schedule to today.
    movable: bool,
    empty: &'static str,
}

fn short(day: &str) -> String {
    calendar::format_short(rules::date(day))
}

fn row(view: &View, o: &Occurrence, header: Option<String>) -> Row {
    let (e, settings) = (&*o.event, &view.state.settings);
    let mut time = match (e.start_time.is_empty(), e.end_time.is_empty()) {
        (true, _) => "종일".to_owned(),
        (_, true) => e.start_time.clone(),
        _ => format!("{} – {}", e.start_time, e.end_time),
    };
    if o.start_date != o.end_date {
        time = format!("{time} · {} – {}", short(&o.start_date), short(&o.end_date));
    }
    let repeats = if e.repeat == "none" { "" } else { " · 반복" };
    let dday = if view.is_dday(o) { " · D-day" } else { "" };
    let color = view.category(&e.category);
    Row {
        id: e.id.clone(),
        start: o.start_date.clone(),
        header,
        time,
        tags: format!("{}{repeats}{dday}", calendar::category_name(settings, &e.category)),
        title: e.title.clone(),
        note: e.note.clone(),
        color,
        light: category_light(&e.category, color),
        done: done(e, &o.start_date),
    }
}

/// `12월 30일 (수) · 오늘`
fn day_header(day: Day, today: Day) -> String {
    let when = match today.0 - day.0 {
        0 => " · 오늘".into(),
        -1 => " · 내일".into(),
        1 => " · 어제".into(),
        ago if ago > 1 => format!(" · {ago}일 전"),
        _ => String::new(),
    };
    calendar::format_day(day) + &when
}

impl Rows {
    fn dates(view: &View, days: &[Day], empty: &'static str) -> Rows {
        let mut rows = Vec::new();
        for day in days {
            for (i, o) in view.rows_for(*day).iter().enumerate() {
                rows.push(row(view, o, (days.len() > 1 && i == 0).then(|| day_header(*day, view.today))));
            }
        }
        Rows { rows, movable: false, empty }
    }

    fn overdue(view: &View) -> Rows {
        let mut last = String::new();
        let missed = calendar::overdue(&view.state, view.today);
        let rows = missed.iter().map(|o| {
            let new = std::mem::replace(&mut last, o.start_date.clone()) != o.start_date;
            row(view, o, new.then(|| day_header(rules::date(&o.start_date), view.today)))
        });
        Rows { rows: rows.collect(), movable: true, empty: "놓친 일정이 없어요. 모두 챙기셨네요! 🎉" }
    }

    fn text_width(&self, w: i32, s: f32) -> i32 {
        w - px(66.0 + if self.movable { 70.0 } else { 0.0 }, s)
    }

    fn note_lines(&self, r: &Row, w: i32, s: f32) -> Vec<String> {
        if r.note.is_empty() {
            return Vec::new();
        }
        let lines = text::wrap(&r.note, font(s, 11.0, 400, &r.note), self.text_width(w, s));
        let mut shown: Vec<String> = lines.iter().take(2).cloned().collect();
        if lines.len() > 2 {
            shown[1].push('…');
        }
        shown
    }

    fn height(&self, r: &Row, w: i32, s: f32) -> i32 {
        let lines = text::wrap(&r.title, font(s, 13.0, 700, &r.title), self.text_width(w, s)).len() as f32;
        let notes = self.note_lines(r, w, s).len() as f32;
        let h = 28.0 * s + css(11.0) * 1.5 * s + lines * css(13.0) * 1.55 * s + notes * css(11.0) * 1.6 * s;
        high(h.max(56.0 * s))
    }

    /// Each row with its card.
    fn cards(&self, w: i32, s: f32) -> Vec<(&Row, Rect)> {
        let mut y = px(4.0, s);
        let mut place = |r: &Row| {
            y += if r.header.is_some() { px(30.0, s) } else { 0 };
            let card = Rect::new(px(2.0, s), y, w - px(4.0, s), self.height(r, w, s));
            y = card.bottom() + px(7.0, s);
            card
        };
        self.rows.iter().map(|r| (r, place(r))).collect()
    }

    fn tick(card: Rect, s: f32) -> Area {
        Area::new(card.x as f32 + 16.0 * s, card.y as f32 + (card.h as f32 - 16.0 * s) / 2.0, 16.0 * s, 16.0 * s)
    }

    fn move_button(card: Rect, s: f32) -> Rect {
        let w = text::width("오늘로", font(s, 11.0, 700, "")) + px(18.0, s);
        Rect::new(card.right() - w - px(10.0, s), card.y + px(10.0, s), w, px(24.0, s))
    }
}

fn part(r: &Row, part: Part) -> Action {
    Action::Event { place: Place::List, id: r.id.clone(), start: r.start.clone(), part }
}

impl Content for Rows {
    fn measure(&self, w: i32, s: f32, spots: &mut Vec<(Action, Rect)>) -> i32 {
        if self.rows.is_empty() {
            return empty_height(s);
        }
        let mut end = 0;
        for (r, card) in self.cards(w, s) {
            let tick = Self::tick(card, s).grown(6.0 * s);
            spots.push((part(r, Part::Body), card));
            spots.push((part(r, Part::Check), Rect::new(tick.x as i32, tick.y as i32, tick.w as i32, tick.h as i32)));
            if self.movable {
                spots.push((part(r, Part::Today), Self::move_button(card, s)));
            }
            end = card.bottom();
        }
        end + px(7.0, s)
    }

    fn paint(&self, p: &mut Painter, at: Rect) {
        if self.rows.is_empty() {
            return paint_empty(p, at, self.empty);
        }
        let s = p.s;
        for (r, card) in self.cards(at.w, s) {
            let card = card.moved(at.x, at.y);
            if !p.g.shows(card.grown(px(34.0, s))) {
                continue;
            }
            if let Some(header) = &r.header {
                let line = Rect::new(at.x + px(4.0, s), card.y - px(30.0, s), at.w, px(26.0, s));
                p.g.text(header, font(s, 12.0, 700, header), line, HEAD, Align::Left);
            }
            let [body, check, today] = [Part::Body, Part::Check, Part::Today].map(|x| part(r, x));
            let hover = [&body, &check, &today].iter().any(|a| p.hover(a));
            let back = match (r.done, hover) {
                (true, true) => Color(0xe3eadc),
                (true, false) => Color(0xedf1e8),
                (false, true) => r.light,
                (false, false) => Color(0xfffdf8),
            };
            p.edge_card(card, back, r.color);
            let tick = Self::tick(card, s);
            check_box(p.g, tick, 5.0 * s, r.done, p.hover(&check), s);
            let (x, w) = ((tick.x + tick.w + 12.0 * s) as i32, self.text_width(at.w, s));
            let (mut y, lh) = (card.y + px(12.0, s), (css(11.0) * 1.5 * s).round() as i32);
            let f = font(s, 11.0, 400, "");
            let tags = text::width(&r.tags, f);
            p.g.label(&r.time, f, Rect::new(x, y, w - tags - px(8.0, s), lh), SOFT, Align::Left);
            p.g.text(&r.tags, f, Rect::new(x + w - tags, y, tags, lh), SOFT, Align::Left);
            y += lh + px(4.0, s);
            let title = text::font(s, 13.0, 700, Face::Ui, r.done, &r.title);
            let ink = if r.done { Color(0x7b7060) } else { INK };
            y += p.g.paragraph(&r.title, title, Rect::new(x, y, w, 0), css(13.0) * 1.55 * s, ink, Align::Left);
            let line = (css(11.0) * 1.6 * s).round() as i32;
            for note in self.note_lines(r, at.w, s) {
                p.g.text(&note, font(s, 11.0, 400, &note), Rect::new(x, y, w + px(8.0, s), line), NOTE, Align::Left);
                y += line;
            }
            if self.movable {
                let b = Self::move_button(card, s);
                let on = p.hover(&today);
                p.boxed(b, 7.0, Color(if on { 0xffe1b8 } else { 0xfff6e6 }), if on { ORANGE } else { Color(0xe2cfae) });
                p.g.text("오늘로", font(s, 11.0, 700, ""), b, Color(if on { 0xa8431f } else { 0x8c7450 }), Align::Center);
                p.ring(&today, b.f().grown(-2.0 * s), 6.0 * s);
            }
            p.ring(&check, tick, 5.0 * s);
            p.ring(&body, card.f().grown(-3.0 * s), 8.0 * s);
        }
    }
}

// ---- D-day choices ----
struct Choice {
    id: String,
    start: String,
    title: String,
    small: String,
    dday: String,
    light: Color,
    chosen: bool,
}

pub struct Choices {
    rows: Vec<Choice>,
    total: usize,
    searching: bool,
}

impl Choices {
    fn new(view: &View, search: &str, limit: usize) -> Choices {
        let (search, today) = (search.trim().to_lowercase(), view.today.key());
        let target = calendar::dday_target(&view.state, view.today);
        let chosen = |o: &Occurrence| target.as_ref().is_some_and(|t| t.event.id == o.event.id);
        let found = view.state.events.iter().filter(|e| format!("{} {}", e.title, e.note).to_lowercase().contains(&search));
        let mut rows: Vec<Occurrence> = found.map(|e| rules::dday_occurrence(e, &today)).collect();
        // The chosen one, then what is ahead, then the past from the newest.
        rows.sort_by(|a, b| {
            let past = |o: &Occurrence| o.start_date < today;
            let dates = if past(a) { b.start_date.cmp(&a.start_date) } else { a.start_date.cmp(&b.start_date) };
            chosen(b).cmp(&chosen(a)).then(past(a).cmp(&past(b))).then(dates).then_with(|| compare_titles(&a.event.title, &b.event.title))
        });
        let total = rows.len();
        rows.truncate(limit);
        let rows = rows.iter().map(|o| {
            let e = &*o.event;
            let repeats = if e.repeat == "none" { "" } else { " · 반복" };
            let name = calendar::category_name(&view.state.settings, &e.category);
            Choice {
                id: e.id.clone(),
                start: o.start_date.clone(),
                title: e.title.clone(),
                small: format!("{} · {name}{repeats}", long_day(&o.start_date)),
                dday: rules::dday(&o.start_date, &today),
                light: category_light(&e.category, view.category(&e.category)),
                chosen: chosen(o) && target.as_ref().is_some_and(|t| t.start_date == o.start_date),
            }
        });
        Choices { rows: rows.collect(), total, searching: !search.is_empty() }
    }

    fn text_width(w: i32, s: f32) -> i32 {
        w - px(88.0, s) - text::width("D−999", font(s, 13.0, 700, ""))
    }
    fn places(&self, w: i32, s: f32) -> Vec<(&Choice, Rect)> {
        let mut y = px(4.0, s);
        let mut place = |c: &Choice| {
            let lines = text::wrap(&c.title, font(s, 13.0, 700, &c.title), Self::text_width(w, s)).len() as f32;
            let h = high(lines * css(13.0) * 1.6 * s + css(11.0) * 1.7 * s + 30.0 * s);
            let r = Rect::new(px(4.0, s), y, w - px(8.0, s), h);
            y = r.bottom() + px(7.0, s);
            r
        };
        self.rows.iter().map(|c| (c, place(c))).collect()
    }
}

/// `2026년 12월 30일 수`
fn long_day(key: &str) -> String {
    let day = rules::date(key);
    let (y, m, d) = day.ymd();
    format!("{y}년 {m}월 {d}일 {}", calendar::WEEKDAYS[day.weekday() as usize])
}

const MORE: Action = Action::Do(Do::MoreDday);

impl Content for Choices {
    fn measure(&self, w: i32, s: f32, spots: &mut Vec<(Action, Rect)>) -> i32 {
        if self.rows.is_empty() {
            return empty_height(s);
        }
        let mut end = 0;
        for (c, r) in self.places(w, s) {
            spots.push((Action::Choose { id: c.id.clone(), start: c.start.clone() }, r));
            end = r.bottom() + px(7.0, s);
        }
        if self.total > self.rows.len() {
            let h = high(font(s, 12.0, 400, "").line + 22.0 * s);
            spots.push((MORE, Rect::new(px(4.0, s), end, w - px(8.0, s), h)));
            end += h + px(7.0, s);
        }
        end
    }

    fn paint(&self, p: &mut Painter, at: Rect) {
        let s = p.s;
        if self.rows.is_empty() {
            let none = "아직 등록한 일정이 없어요. 달력에 일정을 추가한 뒤 골라주세요.";
            return paint_empty(p, at, if self.searching { "검색한 일정이 없어요." } else { none });
        }
        let mut end = 0;
        for (c, r) in self.places(at.w, s) {
            let r = r.moved(at.x, at.y);
            end = r.bottom() + px(7.0, s);
            if !p.g.shows(r) {
                continue;
            }
            let action = Action::Choose { id: c.id.clone(), start: c.start.clone() };
            let (back, border) = match (c.chosen, p.hover(&action)) {
                (true, _) => (Color(0xffedf2), Color(0xbe6d83)),
                (_, true) => (c.light, Color(0xe3d5bd)),
                _ => (FIELD, Color(0xe3d5bd)),
            };
            p.boxed(r, 8.0, back, border);
            let mut x = r.x + px(13.0, s);
            if c.chosen {
                p.g.text("✓", font(s, 13.0, 800, "✓"), Rect::new(x, r.y, px(20.0, s), r.h), Color(0xb84d6e), Align::Center);
            } else {
                let icon = Area::new(x as f32 + s, r.y as f32 + (r.h as f32 - 18.0 * s) / 2.0, 18.0 * s, 18.0 * s);
                p.g.icon("flag", icon, Color(0xaf8f70), 1.8);
            }
            x += px(32.0, s);
            let f = font(s, 13.0, 700, &c.dday);
            p.g.text(&c.dday, f, Rect::new(r.x, r.y, r.w - px(13.0, s), r.h), Color(0x9e4f68), Align::Right);
            let (w, y) = (Self::text_width(at.w, s), r.y + px(13.0, s));
            let h = p.g.paragraph(&c.title, font(s, 13.0, 700, &c.title), Rect::new(x, y, w, 0), css(13.0) * 1.6 * s, INK, Align::Left);
            let small = Rect::new(x, y + h + px(4.0, s), w, high(css(11.0) * 1.7 * s));
            p.g.label(&c.small, font(s, 11.0, 400, &c.small), small, SOFT, Align::Left);
            p.ring(&action, r.f().grown(-3.0 * s), 8.0 * s);
        }
        if self.total > self.rows.len() {
            let r = Rect::new(at.x + px(4.0, s), end, at.w - px(8.0, s), high(font(s, 12.0, 400, "").line + 22.0 * s));
            p.boxed(r, 9.0, if p.hover(&MORE) { HOVER } else { Color(0xfff9ee) }, LINE);
            let label = format!("더 보기 · {} / {}개", self.rows.len(), self.total);
            p.g.text(&label, font(s, 12.0, 400, ""), r, SOFT, Align::Center);
            p.ring(&MORE, r.f().grown(-3.0 * s), 9.0 * s);
        }
    }
}

// ---- Diary ----
pub struct Entries(pub Vec<petcalendar_core::pets::Diary>);

impl Entries {
    fn head(e: &petcalendar_core::pets::Diary) -> String {
        let date = Day::parse(&e.date).map_or_else(|| e.date.clone(), calendar::format_day);
        format!("{date} · {}", e.pet)
    }
    fn height(e: &petcalendar_core::pets::Diary, w: i32, s: f32) -> i32 {
        let lines = text::wrap(&e.text, font(s, 12.0, 400, &e.text), w - 2 * px(16.0, s)).len() as i32;
        2 * px(16.0, s) + high(css(12.0) * 1.5 * s) + px(6.0, s) + lines * (css(12.0) * 1.75 * s).round() as i32
    }
}

const NO_DIARY: &str = "아직 일기가 없어요. 펫이 정한 시간(기본 오후 5:50)이 지나면 그날 하루를 일기로 남겨요.";

impl Content for Entries {
    fn measure(&self, w: i32, s: f32, _: &mut Vec<(Action, Rect)>) -> i32 {
        if self.0.is_empty() {
            return high(css(12.0) * 3.8 * s);
        }
        self.0.iter().map(|e| Self::height(e, w, s) + px(10.0, s)).sum()
    }
    fn paint(&self, p: &mut Painter, at: Rect) {
        let s = p.s;
        if self.0.is_empty() {
            p.g.paragraph(NO_DIARY, font(s, 12.0, 400, NO_DIARY), at, css(12.0) * 1.9 * s, PALE, Align::Left);
        }
        let (mut y, pad) = (at.y, px(16.0, s));
        for e in &self.0 {
            let r = Rect::new(at.x, y, at.w, Self::height(e, at.w, s));
            y = r.bottom() + px(10.0, s);
            if !p.g.shows(r) {
                continue;
            }
            p.boxed(r, 10.0, FIELD, LINE);
            let (head, h) = (Self::head(e), high(css(12.0) * 1.5 * s));
            p.g.label(&head, font(s, 12.0, 700, &head), Rect::new(r.x + pad, r.y + pad, r.w - 2 * pad, h), HEAD, Align::Left);
            let words = Rect::new(r.x + pad, r.y + pad + h + px(6.0, s), r.w - 2 * pad, 0);
            p.g.paragraph(&e.text, font(s, 12.0, 400, &e.text), words, css(12.0) * 1.75 * s, INK, Align::Left);
        }
    }
}

// ---- Help ----
struct KeyList(Vec<(String, &'static str)>);

impl KeyList {
    fn row(s: f32) -> f32 {
        (css(12.0) * 1.33).max(css(10.0) + 6.0) * s
    }
}

impl Content for KeyList {
    fn measure(&self, _: i32, s: f32, _: &mut Vec<(Action, Rect)>) -> i32 {
        let n = self.0.len() as f32;
        high(38.0 * s + n * Self::row(s) + (n - 1.0) * 12.0 * s)
    }
    fn paint(&self, p: &mut Painter, at: Rect) {
        let (s, row) = (p.s, Self::row(p.s));
        for y in [at.y, at.bottom() - px(1.0, s)] {
            p.g.rect(Rect::new(at.x, y, at.w, px(1.0, s)), LINE);
        }
        let f = mono(s, 10.0);
        let mut y = at.y as f32 + 19.0 * s;
        for (keys, words) in &self.0 {
            let mut x = at.x;
            for key in keys.split('|') {
                let w = px(19.0, s).max(text::width(key, f) + px(10.0, s));
                let h = px(19.0, s).max((f.line + 4.0 * s) as i32);
                let r = Rect::new(x, (y + (row - h as f32) / 2.0) as i32, w, h);
                p.boxed(r, 4.0, CARD.mix(WHITE, 0.31), Color(0xd6c9b0));
                p.g.text(key, f, r, Color(0x6e604d), Align::Center);
                x += w + px(4.0, s);
            }
            let left = (at.x + px(87.0, s)).max(x + px(8.0, s));
            let r = Rect::new(left, y as i32, at.right() - left, high(row));
            p.g.label(words, font(s, 12.0, 400, words), r, Color(0x887354), Align::Left);
            y += row + 12.0 * s;
        }
    }
}

const HELP: [(&str, &[&str]); 8] = [
    (
        "일정",
        &[
            "선택한 날짜를 한 번 더 누르거나 + 일정 추가",
            "새 일정 창의 ‘자주 쓰는 일정’을 누르면 한 번에 입력",
            "W로 다가오는 7일 보기",
            "일정을 누르면 수정 · 복제 · 삭제",
            "끌어서 다른 날짜로 옮기기",
            "여러 날짜를 이어서 끌면 기간 일정 만들기",
            "‘+N개 더 보기’로 그날 일정 모두 보기",
            "일정 위에서 Ctrl+C, 다른 날짜를 골라 Ctrl+V로 복사",
        ],
    ),
    (
        "주간 보기",
        &[
            "달력 위 ‘월간 · 주간’으로 바꾸기",
            "빈 시간을 위아래로 끌거나 두 번 눌러 그 시간에 일정 추가",
            "일정 블록을 다른 요일로 끌어 옮기기",
        ],
    ),
    (
        "집중 · 놓친 일정",
        &[
            "시계 버튼(또는 트레이 메뉴)으로 집중 모드: 펫은 낮잠, 잡담은 쉬고 일정 알림만",
            "‘놓친 일정’ 표시를 누르면 지난 미완료 일정을 오늘로 옮기거나 완료",
            "반복: 매일 · 평일 · 매주 · 격주 · 매월 · 매년",
        ],
    ),
    (
        "스티커 메모 · 가져오기",
        &[
            "메모의 한 줄을 우클릭 → 일정 만들기 · 할 일로 보내기",
            "구글·아웃룩 일정(.ics) 가져오기·내보내기, 정기 백업은 설정 → 데이터 · 백업",
        ],
    ),
    ("할 일", &["일정을 할 일 칸에 놓으면 할 일로", "할 일을 달력 날짜에 놓으면 일정으로"]),
    (
        "D-day · 검색 · 분류",
        &[
            "깃발을 누르거나 트레이의 ‘중요한 일정 · D-day’에서 선택",
            "검색은 모든 기간의 제목과 메모에서",
            "분류 버튼을 한 번 더 누르면 전체 보기",
            "나만의 분류는 새 일정 창의 ‘+ 분류’로 만들기 (우클릭으로 삭제)",
        ],
    ),
    (
        "펫이 챙겨줘요",
        &[
            "아침 첫 안내: 오늘 일정과 마감 개수",
            "마감 전날: ‘내일 마감이에요’",
            "일요일 저녁: 이번 주 정리와 연속 달성",
            "퇴근 무렵(기본 오후 5:50): 그날의 펫 일기 (D로 보기)",
            "펫끼리 마주치면 인사하고, 밤엔 침대에서 자요",
            "펫 근처로 마우스를 가져가면 털실 공을 쫓아와요",
        ],
    ),
    (
        "호감도 · 간식",
        &[
            "할 일·일정을 끝내면 간식 1개 (펫 우클릭 → 간식 주기)",
            "간식은 펫마다 10분에 한 번",
            "이름표: 친구까지 🌟 · 단짝 💚 · 가족 💖",
            "‘가족’이 되면 설정의 호칭으로 불러요",
        ],
    ),
];

const HELP_KEYS: [(&str, &str); 12] = [
    ("N", "선택한 날짜에 새 일정"),
    ("/", "일정 검색"),
    ("T", "오늘로 이동"),
    ("W", "다가오는 7일 보기"),
    ("D", "펫 일기 보기"),
    ("←|→", "하루씩 이동 · ↑↓ 한 주씩"),
    ("Enter", "선택한 날짜에 새 일정"),
    ("PgUp|PgDn", "이전 · 다음 달 (주간 보기는 주)"),
    ("Ctrl|F", "일정 검색"),
    ("Ctrl|C", "일정 복사 · Ctrl+V 선택한 날짜에 붙여넣기"),
    ("Ctrl|Z", "실행 취소 · Ctrl+Y 다시 실행"),
    ("Esc", "입력창 닫기"),
];

// ---- Quick tour ----
const STEPS: [(&str, &str); 3] = [
    ("일정을 추가해 보세요", "날짜를 선택하고 ‘+ 일정 추가’를 눌러 제목과 시간을 입력한 뒤 저장하세요."),
    ("Alt + `로 빠르게", "다른 프로그램을 사용 중에도 캘린더를 숨기거나 다시 열 수 있어요.\n단축키는 설정에서 변경할 수 있어요."),
    ("함께할 펫을 골라보세요", "버튼을 누르면 고양이가 추가돼요. 설정 및 백업에서는 다른 펫도 고를 수 있어요."),
];

const ADD_PET: &str = "한 마리 추가";
/// The picture of the cat, and its distance from the button beside it.
const CAT: f32 = 100.0;
const CAT_GAP: f32 = 12.0;

struct Demo(usize);

impl Content for Demo {
    fn measure(&self, _: i32, s: f32, _: &mut Vec<(Action, Rect)>) -> i32 {
        px(120.0, s)
    }
    fn paint(&self, p: &mut Painter, r: Rect) {
        let s = p.s;
        p.boxed(r, 14.0, PAPER, LINE);
        let key = |label: &str, f: text::Font, b: Rect, fill: Color, drop: (i32, i32)| {
            p.fill(b.moved(drop.0, drop.1), 8.0, INK);
            p.boxed(b, 8.0, fill, INK);
            p.g.text(label, f, b, if fill == ORANGE { INK } else { Color(0x6e604d) }, Align::Center);
        };
        match self.0 {
            0 => {
                let label = "+ 일정 추가";
                let f = font(s, 14.0, 700, label);
                let (w, h) = (text::width(label, f) + px(38.0, s), high(f.line + 26.0 * s));
                let b = Rect::new(r.x + (r.w - w) / 2, r.center_y() - h / 2, w, h);
                key(label, f, b, ORANGE, (px(2.0, s), px(2.0, s)));
            }
            1 => {
                let (f, plus) = (mono(s, 24.0), font(s, 16.0, 400, ""));
                let size = |k: &str| text::width(k, f) + px(38.0, s);
                let (h, pw) = (high(f.line + 22.0 * s), text::width("+", plus));
                let mut x = r.x + (r.w - size("Alt") - size("`") - pw - px(24.0, s)) / 2;
                for label in ["Alt", "`"] {
                    if label == "`" {
                        p.g.text("+", plus, Rect::new(x, r.y, pw, r.h), INK, Align::Left);
                        x += pw + px(12.0, s);
                    }
                    key(label, f, Rect::new(x, r.center_y() - h / 2 - px(1.5, s), size(label), h), CARD, (0, px(3.0, s)));
                    x += size(label) + px(12.0, s);
                }
            }
            _ => {
                let side = px(CAT, s);
                let button = icon_button_size(ButtonKind::Primary, ADD_PET, "", s).0;
                let left = (r.w - px(CAT + CAT_GAP, s) - button) / 2;
                let at = Rect::new(r.x + left, r.center_y() - side / 2, side, side);
                crate::pets::art::portrait(p.g, "cat", at);
            }
        }
    }
}

/// The dots between the two buttons of the tour.
struct Dots(usize);

impl Content for Dots {
    fn measure(&self, _: i32, s: f32, _: &mut Vec<(Action, Rect)>) -> i32 {
        px(7.0, s)
    }
    fn paint(&self, p: &mut Painter, r: Rect) {
        let s = p.s;
        let mut x = r.x as f32 + r.w as f32 / 2.0 - 17.5 * s;
        for i in 0..3 {
            p.g.ellipse(Area::new(x, r.y as f32, 7.0 * s, 7.0 * s), if i == self.0 { ORANGE } else { LINE });
            x += 14.0 * s;
        }
    }
}

// ---- The dialogs ----
impl Dialog {
    fn page(page: Page, heading: &str, eyebrow: &'static str, width: f32) -> Dialog {
        let mut d = Dialog::new(Kind::Page(page), heading, eyebrow, width);
        d.closable = true;
        d
    }

    fn list(&mut self, top: f32) {
        self.main = self.block(Item::Custom(Rc::new(Rows { rows: Vec::new(), movable: false, empty: "" })), top, 0.0);
    }

    pub fn day(view: &View, day: Day) -> Dialog {
        let eyebrow = if day == view.today { "오늘의 계획" } else { "선택한 날짜" };
        let mut d = Dialog::page(Page::Day(day), &calendar::format_day(day), eyebrow, 460.0);
        d.list(4.0);
        let add = d.link_button(ButtonKind::Primary, "일정 추가", "plus", Do::AddHere);
        d.right = vec![add];
        d.sync_page(view);
        d
    }

    pub fn upcoming(view: &View) -> Dialog {
        let mut d = Dialog::page(Page::Upcoming, "다가오는 7일", "한눈에 보기", 480.0);
        d.list(4.0);
        let add = d.link_button(ButtonKind::Primary, "일정 추가", "plus", Do::AddHere);
        d.right = vec![add];
        d.sync_page(view);
        d
    }

    pub fn overdue(view: &View) -> Dialog {
        let mut d = Dialog::page(Page::Overdue, "놓친 일정", "지나간 미완료 일정", 500.0);
        d.hint("지난 60일 동안 완료하지 않은 일정이에요. 반복 일정은 최근 7일만 보여요.");
        d.list(8.0);
        let left = d.link_button(ButtonKind::Medium, "모두 오늘로 옮기기", "", Do::MoveAll);
        let right = d.link_button(ButtonKind::MediumPrimary, "모두 완료", "", Do::DoneAll);
        (d.left, d.right) = (vec![left], vec![right]);
        d.sync_page(view);
        d
    }

    pub fn dday(parent: HWND, view: &View) -> Dialog {
        let page = Page::Dday { search: 0, limit: PAGE_DDAY, clear: 0, open: 0 };
        let mut d = Dialog::page(page, "D-day 일정 선택", "중요한 날을 골라주세요", 500.0);
        d.hint("달력에 등록된 일정 중 하나를 골라주세요. 선택한 일정의 시작일을 기준으로 D-day가 표시됩니다.");
        let search = d.edit_box(parent, 200, 13.0, "중요한 일정 찾기");
        d.block(Item::Control(search), 16.0, 12.0);
        d.list(0.0);
        let clear = d.link_button(ButtonKind::Normal, "선택 해제", "", Do::ClearDday);
        let open = d.link_button(ButtonKind::Primary, "선택한 일정 열기", "", Do::OpenDday);
        (d.left, d.right, d.first) = (vec![clear], vec![open], search);
        d.kind = Kind::Page(Page::Dday { search, limit: PAGE_DDAY, clear, open });
        d.sync_page(view);
        d
    }

    pub fn diary(entries: Vec<petcalendar_core::pets::Diary>) -> Dialog {
        let mut d = Dialog::page(Page::Diary, "펫 일기", "오늘 하루, 펫의 시선으로", 500.0);
        d.main = d.block(Item::Custom(Rc::new(Entries(entries))), 4.0, 4.0);
        d
    }

    pub fn help(settings: &Settings) -> Dialog {
        let mut d = Dialog::page(Page::Help, "사용법 · 단축키", "", 520.0);
        for (title, lines) in HELP {
            let text = lines.iter().map(|l| format!("·  {l}")).collect::<Vec<_>>().join("\n");
            d.heading(title, css(10.0), 4.0);
            d.words(&text, 12.0, 400, Color(0x7d6a4c), 1.9, 0.0, css(8.0));
        }
        d.heading("단축키", css(10.0), 0.0);
        let mut keys: Vec<(String, &str)> = Vec::new();
        if settings.hotkey.enabled {
            keys.push((rules::hotkey_label(&settings.hotkey).replace(" + ", "|"), "어디서나 창 숨기기 · 열기"));
        }
        keys.extend(HELP_KEYS.map(|(k, w)| (k.to_owned(), w)));
        d.block(Item::Custom(Rc::new(KeyList(keys))), css(12.0), css(12.0));
        d.hint("창의 X는 트레이로 숨기기예요. 숨겨도 알림은 울려요. 완전히 끄려면 시계 옆 아이콘을 우클릭하세요.");
        d
    }

    pub fn tour() -> Dialog {
        let page = Page::Tour { step: 0, back: 0, next: 0, pet: 0, blocks: [0; 4] };
        let mut d = Dialog::new(Kind::Page(page), "", "QUICK TOUR", 460.0);
        let skip = d.link_button(ButtonKind::Medium, "건너뛰기", "", Do::TourEnd);
        d.header = Some(skip);
        let demo = d.block(Item::Custom(Rc::new(Demo(0))), 0.0, 22.0);
        let pet = d.link_button(ButtonKind::Primary, ADD_PET, "", Do::TourPet);
        let status = d.hint("");
        let progress = d.words("", 11.0, 400, MUTED, 0.0, 0.0, 8.0);
        let title = d.words("", 23.0, 700, INK, 0.0, 0.0, 12.0);
        d.words("", 14.0, 400, INK, 1.9, 0.0, 0.0);
        let back = d.link_button(ButtonKind::Normal, "이전", "", Do::TourBack);
        let next = d.link_button(ButtonKind::Primary, "다음", "", Do::TourNext);
        let nav = d.block(Item::Rule, 28.0, 0.0);
        d.first = next;
        d.main = status;
        d.kind = Kind::Page(Page::Tour { step: 0, back, next, pet, blocks: [demo, progress, title, nav] });
        d.show_step(0);
        d
    }

    /// Shows a step of the tour.
    pub fn show_step(&mut self, at: usize) {
        let Kind::Page(Page::Tour { step, back, next, pet, blocks }) = &mut self.kind else { return };
        *step = at;
        let (back, next, pet, [demo, progress, title, nav]) = (*back, *next, *pet, *blocks);
        let on_demo = if at == 2 { vec![(pet, Spot::After(CAT + CAT_GAP))] } else { Vec::new() };
        self.set_item(demo, Item::Stage { under: Rc::new(Demo(at)), controls: on_demo });
        self.set_item(nav, Item::Stage { under: Rc::new(Dots(at)), controls: vec![(back, Spot::Left), (next, Spot::Right)] });
        self.set_words(progress, &format!("{} / {}", at + 1, STEPS.len()));
        self.set_words(title, STEPS[at].0);
        self.set_words(title + 1, STEPS[at].1);
        self.set_words(self.main, "");
        self.enable(back, at > 0);
        self.set_label(next, if at + 1 == STEPS.len() { "시작하기" } else { "다음" });
    }

    /// Fills the list again after something changed.
    pub fn sync_page(&mut self, view: &View) {
        let rows = match &self.kind {
            Kind::Page(Page::Day(day)) => Rows::dates(view, &[*day], "이 날짜에는 일정이 없어요."),
            Kind::Page(Page::Upcoming) => {
                let days: Vec<Day> = (0..7).map(|i| view.today.add(i)).collect();
                Rows::dates(view, &days, "앞으로 7일 동안 일정이 없어요.")
            }
            Kind::Page(Page::Overdue) => {
                let rows = Rows::overdue(view);
                for i in [self.left[0], self.right[0]] {
                    self.enable(i, !rows.rows.is_empty());
                }
                rows
            }
            Kind::Page(Page::Dday { search, limit, clear, open }) => {
                let (clear, open, choices) = (*clear, *open, Choices::new(view, &self.value(*search), *limit));
                let chosen = calendar::dday_target(&view.state, view.today).is_some();
                self.enable(clear, chosen);
                self.enable(open, chosen);
                return self.set_item(self.main, Item::Custom(Rc::new(choices)));
            }
            _ => return,
        };
        self.set_item(self.main, Item::Custom(Rc::new(rows)));
    }

    pub fn more_choices(&mut self) {
        if let Kind::Page(Page::Dday { limit, .. }) = &mut self.kind {
            *limit += PAGE_DDAY;
        }
    }
}

impl Painter<'_> {
    /// A card with a thick colored left edge.
    pub fn edge_card(&mut self, r: Rect, fill: Color, edge: Color) {
        let s = self.s;
        self.g.fill(r.f(), 8.0 * s, Color(0xe5dac7));
        self.push(Rect::new(r.x, r.y, px(8.0, s), r.h), 0);
        self.g.fill(r.f(), 8.0 * s, edge);
        self.pop();
        let inner = Area::new(r.x as f32 + 4.0 * s, r.y as f32 + s, r.w as f32 - 5.0 * s, r.h as f32 - 2.0 * s);
        self.g.corners(inner, [4.0 * s, 7.0 * s, 7.0 * s, 4.0 * s], fill);
    }
}

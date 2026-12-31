//! Date and time fields typed part by part, and the lists that drop down from fields.
use crate::canvas::{Align, Area, Canvas, Color, Rect, WHITE};
use crate::text::{self, Font};
use crate::theme::*;
use petcalendar_core::calendar::WEEKDAYS;
use petcalendar_core::date::{parse_time, Day};
use petcalendar_core::zone;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// A date (`yyyy-MM-dd`) or a time (`오전 hh:mm`), edited one part at a time.
#[derive(Debug, Clone, PartialEq)]
pub struct Parts {
    pub time: bool,
    values: [Option<i32>; 3],
    /// The part being edited.
    pub at: usize,
    typed: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FieldKey {
    Ignored,
    Moved,
    Changed,
    Open,
}

#[derive(Clone, Copy)]
pub struct FieldLook {
    /// Without a frame, as in the task list.
    pub compact: bool,
    pub focused: bool,
    pub icon_hover: bool,
}

impl Parts {
    pub fn new(time: bool) -> Parts {
        Parts { time, values: [None; 3], at: 0, typed: String::new() }
    }

    /// Empty until every part is filled in and the date exists.
    pub fn value(&self) -> String {
        let [Some(a), Some(b), Some(c)] = self.values else { return String::new() };
        if self.time {
            return format!("{:02}:{c:02}", b % 12 + 12 * a);
        }
        Day::new(a, b.max(0) as u32, c.max(0) as u32).filter(|_| a >= 1000).map(Day::key).unwrap_or_default()
    }

    pub fn set(&mut self, value: &str) {
        self.typed.clear();
        self.values = if self.time {
            parse_time(value).map_or([None; 3], |t| {
                let (hour, minute) = ((t / 60) as i32, (t % 60) as i32);
                [Some(hour / 12), Some((hour + 11) % 12 + 1), Some(minute)]
            })
        } else {
            Day::parse(value).map_or([None; 3], |d| {
                let (y, m, d) = d.ymd();
                [Some(y), Some(m as i32), Some(d as i32)]
            })
        };
    }

    pub fn text(&self, i: usize) -> String {
        match (self.time, i, self.values[i]) {
            (true, _, None) => "--".into(),
            (true, 0, Some(v)) => if v == 0 { "오전" } else { "오후" }.into(),
            (false, _, None) => ["년", "월", "일"][i].into(),
            (false, 0, Some(v)) => format!("{v:04}"),
            (_, _, Some(v)) => format!("{v:02}"),
        }
    }

    fn separator(&self, i: usize) -> &'static str {
        match (self.time, i) {
            (_, 2) => "",
            (false, _) => "-",
            (true, 0) => " ",
            (true, _) => ":",
        }
    }

    fn limits(&self, i: usize) -> (i32, i32) {
        match (self.time, i) {
            (false, 0) => (1000, 9999),
            (false, 1) => (1, 12),
            (false, _) => (1, 31),
            (true, 0) => (0, 1),
            (true, 1) => (1, 12),
            (true, _) => (0, 59),
        }
    }

    fn now(&self, i: usize) -> i32 {
        let now = zone::now_local();
        let (y, m, d) = now.date().ymd();
        let hour = now.hour() as i32;
        if self.time {
            [hour / 12, (hour + 11) % 12 + 1, now.minute() as i32][i]
        } else {
            [y, m as i32, d as i32][i]
        }
    }

    /// Forgets a number that was only half typed.
    pub fn leave(&mut self) {
        self.typed.clear();
    }

    pub fn key(&mut self, key: VIRTUAL_KEY, alt: bool) -> FieldKey {
        match key {
            VK_F4 => return FieldKey::Open,
            VK_DOWN if alt => return FieldKey::Open,
            VK_LEFT => self.at = self.at.saturating_sub(1),
            VK_RIGHT => self.at = (self.at + 1).min(2),
            VK_UP | VK_DOWN => {
                let ((low, high), step) = (self.limits(self.at), if key == VK_UP { 1 } else { -1 });
                let next = match self.values[self.at] {
                    Some(v) => (v - low + step).rem_euclid(high - low + 1) + low,
                    None => self.now(self.at),
                };
                self.values[self.at] = Some(next);
                self.typed.clear();
                return FieldKey::Changed;
            }
            VK_BACK | VK_DELETE => {
                self.values[self.at] = None;
                self.typed.clear();
                return FieldKey::Changed;
            }
            _ => return FieldKey::Ignored,
        }
        self.typed.clear();
        FieldKey::Moved
    }

    /// A typed character; true when it changed the value.
    pub fn typed(&mut self, c: char) -> bool {
        if self.time && self.at == 0 {
            // a/p, or the keys of 오전 and 오후 (ㅇ, ㅎ) on a Korean keyboard.
            match c.to_ascii_lowercase() {
                'a' | 'd' | 'ㅇ' => self.values[0] = Some(0),
                'p' | 'g' | 'ㅎ' => self.values[0] = Some(1),
                '0'..='9' => {
                    self.at = 1;
                    return self.typed(c);
                }
                _ => return false,
            }
            return true;
        }
        if !c.is_ascii_digit() {
            return false;
        }
        self.typed.push(c);
        let (low, high) = self.limits(self.at);
        let value: i32 = self.typed.parse().unwrap_or(0);
        let year = high == 9999;
        let full = self.typed.len() >= if year { 4 } else { 2 } || (!year && value * 10 > high);
        self.values[self.at] = Some(if full { value.clamp(low, high) } else { value });
        if full {
            self.typed.clear();
            self.at = (self.at + 1).min(2);
        }
        true
    }

    pub fn font(s: f32, compact: bool) -> Font {
        font(s, if compact { 9.0 } else { 13.0 }, if compact { 400 } else { 700 }, "")
    }

    pub fn height(s: f32, compact: bool) -> i32 {
        (Self::font(s, compact).line + if compact { 2.0 } else { 24.0 } * s).round() as i32
    }

    pub fn compact_width(&self, s: f32) -> i32 {
        self.icon(Rect::default(), s, true).right() + px(2.0, s)
    }

    fn places(&self, r: Rect, s: f32, compact: bool) -> [Rect; 3] {
        let f = Self::font(s, compact);
        let mut x = r.x + if compact { 0 } else { px(12.0, s) };
        std::array::from_fn(|i| {
            let part = Rect::new(x, r.y, text::width(&self.text(i), f), r.h);
            x = part.right() + text::width(self.separator(i), f);
            part
        })
    }

    pub fn icon(&self, r: Rect, s: f32, compact: bool) -> Rect {
        let size = px(15.0, s);
        let x = if compact { self.places(r, s, true)[2].right() + px(9.0, s) } else { r.right() - px(12.0, s) - size };
        Rect::new(x, r.y + (r.h - size) / 2, size, size)
    }

    /// Selects the part at `x`; true when the calendar or clock was hit instead.
    pub fn click(&mut self, r: Rect, x: i32, s: f32, compact: bool) -> bool {
        self.typed.clear();
        if x >= self.icon(r, s, compact).x - px(4.0, s) {
            return true;
        }
        let places = self.places(r, s, compact);
        self.at = places.iter().position(|p| x < p.right() + px(4.0, s)).unwrap_or(2);
        false
    }

    pub fn paint(&self, g: &Canvas, r: Rect, look: FieldLook, s: f32) {
        let mut ink = Color(0x8b7959);
        if !look.compact {
            ink = INK;
            field_box(g, r, look.focused, s);
        }
        let f = Self::font(s, look.compact);
        for (i, part) in self.places(r, s, look.compact).into_iter().enumerate() {
            if look.focused && self.at == i {
                let mark = Rect::new(part.x - 1, r.y + (r.h - f.height) / 2 - 1, part.w + 2, f.height + 2);
                g.fill(mark.f(), 2.0 * s, Color(0xffdc72));
            }
            let color = if self.values[i].is_none() && !look.compact { PLACEHOLDER } else { ink };
            g.text(&self.text(i), f, part, color, Align::Left);
            let after = Rect::new(part.right(), r.y, px(20.0, s), r.h);
            g.text(self.separator(i), f, after, ink, Align::Left);
        }
        let name = if self.time { "clock" } else { "calendar" };
        g.icon(name, self.icon(r, s, look.compact).f(), if look.icon_hover { Color(0) } else { ink }, 2.1);
    }
}

pub fn field_box(g: &Canvas, r: Rect, focused: bool, s: f32) {
    let (border, width) = if focused { (ORANGE, 2.0 * s) } else { (FIELD_LINE, s) };
    g.boxed(r.f(), 7.0 * s, FIELD, border, width);
}

/// What a list was opened from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Owner {
    TaskDue,
    Control(usize),
    /// The right-click menu of a category chip.
    Chip(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Pick {
    Nothing,
    /// Something in the list changed; draw it again.
    Redraw,
    Close,
    Option(usize),
    Value(String),
}

enum List {
    Options { labels: Vec<String>, chosen: usize, hover: usize, offset: i32 },
    Date { value: Day, set: bool, month: Day, hover: Option<Hot> },
    Time { values: [usize; 3], offsets: [i32; 3], column: usize, hover: Option<Hot> },
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hot {
    Previous,
    Next,
    Clear,
    Today,
    Done,
    Day(Day),
    Row(usize, usize),
}

pub struct Popup {
    pub owner: Owner,
    pub rect: Rect,
    list: List,
    s: f32,
}

const TIME_ROWS: [usize; 3] = [2, 12, 60];

impl Popup {
    pub fn options(owner: Owner, labels: Vec<String>, chosen: usize, anchor: Rect, window: Rect, s: f32) -> Popup {
        let h = (px(30.0, s) * labels.len() as i32 + px(8.0, s)).min(px(320.0, s));
        let list = List::Options { labels, chosen, hover: chosen, offset: 0 };
        let mut popup = Popup { owner, rect: place(anchor, (anchor.w.max(px(140.0, s)), h), window, s), list, s };
        popup.reveal();
        popup
    }

    pub fn for_parts(owner: Owner, parts: &Parts, anchor: Rect, window: Rect, s: f32) -> Popup {
        let value = parts.value();
        if parts.time {
            let minutes = parse_time(&value).unwrap_or(9 * 60) as usize;
            let values = [minutes / 720, (minutes / 60 + 11) % 12, minutes % 60];
            let rect = place(anchor, (px(196.0, s), px(236.0, s)), window, s);
            let mut popup = Popup { owner, rect, list: List::Time { values, offsets: [0; 3], column: 1, hover: None }, s };
            let row = popup.row();
            if let List::Time { offsets, values, .. } = &mut popup.list {
                for c in 1..3 {
                    offsets[c] = (values[c] as i32 - 2).max(0) * row;
                }
            }
            popup.wheel_limit();
            return popup;
        }
        let day = Day::parse(&value);
        let value = day.unwrap_or_else(zone::today);
        let list = List::Date { value, set: day.is_some(), month: value.first_of_month(), hover: None };
        Popup { owner, rect: place(anchor, (px(250.0, s), px(286.0, s)), window, s), list, s }
    }

    fn row(&self) -> i32 {
        px(if matches!(self.list, List::Time { .. }) { 28.0 } else { 30.0 }, self.s)
    }

    fn column(&self, c: usize) -> Rect {
        let w = (self.rect.w - px(16.0, self.s)) / 3;
        let pad = px(8.0, self.s);
        Rect::new(self.rect.x + pad + c as i32 * w, self.rect.y + pad, w, self.rect.h - px(52.0, self.s))
    }

    /// Buttons and day cells, in window coordinates.
    fn spots(&self) -> Vec<(Hot, Rect)> {
        let (r, s) = (self.rect, self.s);
        let p = |v: f32| px(v, s);
        match &self.list {
            List::Options { .. } => Vec::new(),
            List::Time { .. } => vec![(Hot::Done, Rect::new(r.right() - p(70.0), r.bottom() - p(38.0), p(60.0), p(30.0)))],
            List::Date { month, .. } => {
                let foot = r.bottom() - p(36.0);
                let mut spots = vec![
                    (Hot::Previous, Rect::new(r.right() - p(64.0), r.y + p(10.0), p(26.0), p(26.0))),
                    (Hot::Next, Rect::new(r.right() - p(34.0), r.y + p(10.0), p(26.0), p(26.0))),
                    (Hot::Clear, Rect::new(r.x + p(10.0), foot, p(56.0), p(28.0))),
                    (Hot::Today, Rect::new(r.right() - p(66.0), foot, p(56.0), p(28.0))),
                ];
                let (first, w) = (month.add(-(month.weekday() as i32)), (r.w - p(16.0)) / 7);
                for i in 0..42 {
                    let day = first.add(i);
                    if i >= 35 && day.first_of_month() != *month && first.add(35).first_of_month() != *month {
                        break;
                    }
                    let cell = Rect::new(r.x + p(8.0) + i % 7 * w, r.y + p(72.0) + i / 7 * p(30.0), w, p(30.0));
                    spots.push((Hot::Day(day), cell));
                }
                spots
            }
        }
    }

    fn hot(&self, x: i32, y: i32) -> Option<Hot> {
        if let Some((hot, _)) = self.spots().into_iter().find(|(_, r)| r.has(x, y)) {
            return Some(hot);
        }
        let List::Time { offsets, .. } = &self.list else { return None };
        let c = (0..3).find(|c| self.column(*c).has(x, y))?;
        let row = ((y - self.column(c).y + offsets[c]) / self.row()) as usize;
        (row < TIME_ROWS[c]).then_some(Hot::Row(c, row))
    }

    fn option_at(&self, y: i32) -> Option<usize> {
        let List::Options { labels, offset, .. } = &self.list else { return None };
        let at = (y - self.rect.y - px(4.0, self.s) + offset).div_euclid(self.row());
        usize::try_from(at).ok().filter(|i| *i < labels.len())
    }

    /// True when the pointer moved onto something else.
    pub fn moved(&mut self, x: i32, y: i32) -> bool {
        let (option, spot) = (self.option_at(y), self.hot(x, y));
        match &mut self.list {
            List::Options { hover, .. } => option.is_some_and(|i| std::mem::replace(hover, i) != i),
            List::Date { hover, .. } | List::Time { hover, .. } => std::mem::replace(hover, spot) != spot,
        }
    }

    pub fn clicked(&mut self, x: i32, y: i32) -> Pick {
        if let Some(i) = self.option_at(y) {
            return Pick::Option(i);
        }
        let spot = self.hot(x, y);
        match (&mut self.list, spot) {
            (List::Date { month, .. }, Some(Hot::Previous)) => *month = month.add_months(-1),
            (List::Date { month, .. }, Some(Hot::Next)) => *month = month.add_months(1),
            (_, Some(Hot::Clear)) => return Pick::Value(String::new()),
            (_, Some(Hot::Today)) => return Pick::Value(zone::today().key()),
            (_, Some(Hot::Day(day))) => return Pick::Value(day.key()),
            (List::Time { values, column, .. }, Some(Hot::Row(c, i))) => {
                values[c] = i;
                *column = c;
            }
            (_, Some(Hot::Done)) => return self.time_value(),
            _ => return Pick::Nothing,
        }
        Pick::Redraw
    }

    fn time_value(&self) -> Pick {
        let List::Time { values: [half, hour, minute], .. } = self.list else { return Pick::Nothing };
        Pick::Value(format!("{:02}:{minute:02}", (hour + 1) % 12 + half * 12))
    }

    pub fn wheel(&mut self, x: i32, y: i32, delta: i32) {
        let (row, column) = (self.row(), (0..3).find(|c| self.column(*c).has(x, y)));
        let by = delta * row * 2 / 120;
        match &mut self.list {
            List::Options { offset, .. } => *offset -= by,
            List::Time { offsets, .. } => {
                if let Some(c) = column {
                    offsets[c] -= by;
                }
            }
            List::Date { month, .. } => *month = month.add_months(-delta.signum()),
        }
        self.wheel_limit();
    }

    fn wheel_limit(&mut self) {
        let (row, height, column) = (self.row(), self.rect.h - px(8.0, self.s), self.column(0).h);
        match &mut self.list {
            List::Options { labels, offset, .. } => *offset = (*offset).clamp(0, (labels.len() as i32 * row - height).max(0)),
            List::Time { offsets, .. } => {
                for (offset, count) in offsets.iter_mut().zip(TIME_ROWS) {
                    *offset = (*offset).clamp(0, (count as i32 * row - column).max(0));
                }
            }
            List::Date { .. } => {}
        }
    }

    /// Scrolls the chosen row into view.
    fn reveal(&mut self) {
        let (row, height, column_height) = (self.row(), self.rect.h - px(8.0, self.s), self.column(0).h);
        let (offset, at, room) = match &mut self.list {
            List::Options { hover, offset, .. } => (offset, *hover as i32, height),
            List::Time { values, offsets, column, .. } => (&mut offsets[*column], values[*column] as i32, column_height),
            List::Date { .. } => return,
        };
        *offset = (*offset).clamp((at + 1) * row - room, (at * row).max((at + 1) * row - room));
        self.wheel_limit();
    }

    pub fn key(&mut self, key: VIRTUAL_KEY) -> Pick {
        if matches!(key, VK_ESCAPE | VK_F4 | VK_TAB) {
            return Pick::Close;
        }
        let step = |up, down| if key == up { -1 } else { i32::from(key == down) };
        let (across, along) = (step(VK_LEFT, VK_RIGHT), step(VK_UP, VK_DOWN));
        match &mut self.list {
            List::Options { labels, hover, .. } => {
                if matches!(key, VK_RETURN | VK_SPACE) {
                    return Pick::Option(*hover);
                }
                *hover = (*hover as i32 + along).clamp(0, labels.len() as i32 - 1) as usize;
            }
            List::Date { value, month, set, .. } => {
                if key == VK_RETURN {
                    return Pick::Value(value.key());
                }
                *value = match key {
                    VK_PRIOR => value.add_months(-1),
                    VK_NEXT => value.add_months(1),
                    _ => value.add(across + 7 * along),
                };
                *month = value.first_of_month();
                *set = true;
            }
            List::Time { values, column, .. } => {
                if key == VK_RETURN {
                    return self.time_value();
                }
                *column = (*column as i32 + across).clamp(0, 2) as usize;
                let c = *column;
                values[c] = (values[c] as i32 + along).clamp(0, TIME_ROWS[c] as i32 - 1) as usize;
            }
        }
        self.reveal();
        Pick::Redraw
    }

    pub fn paint(&self, g: &Canvas) {
        let (r, s) = (self.rect, self.s);
        let p = |v: f32| px(v, s);
        g.fill(r.f().moved(2.0 * s, 2.0 * s), 8.0 * s, Color(0xb9a98e));
        g.boxed(r.f(), 8.0 * s, CARD, FRAME, s);
        let spot = |hot| self.spots().into_iter().find(|(h, _)| *h == hot).map_or(Rect::default(), |(_, r)| r);
        match &self.list {
            List::Options { labels, chosen, hover, offset } => {
                g.push(r.grown(-p(4.0)), -offset);
                for (i, label) in labels.iter().enumerate() {
                    let row = Rect::new(r.x + p(4.0), r.y + p(4.0) + i as i32 * self.row(), r.w - p(8.0), self.row());
                    if i == *hover {
                        g.fill(row.f(), 6.0 * s, HOVER);
                    } else if i == *chosen {
                        g.fill(row.f(), 6.0 * s, Color(0xfff1d1));
                    }
                    let f = font(s, 13.0, if i == *chosen { 700 } else { 400 }, label);
                    g.label(label, f, Rect::new(row.x + p(10.0), row.y, row.w - p(12.0), row.h), INK, Align::Left);
                }
                g.pop();
            }
            List::Date { value, set, month, hover } => {
                let (year, number, _) = month.ymd();
                let title = Rect::new(r.x + p(14.0), r.y + p(10.0), p(150.0), p(26.0));
                g.text(&format!("{year}년 {number}월"), font(s, 13.0, 700, ""), title, INK, Align::Left);
                for (hot, icon) in [(Hot::Previous, "left"), (Hot::Next, "right")] {
                    let b = spot(hot);
                    if *hover == Some(hot) {
                        g.fill(b.f(), 6.0 * s, HOVER);
                    }
                    g.icon(icon, b.f().grown(-5.0 * s), INK, 2.0);
                }
                let (w, small) = ((r.w - p(16.0)) / 7, font(s, 10.0, 700, ""));
                for (d, name) in WEEKDAYS.iter().enumerate() {
                    let color = if (1..6).contains(&d) { MUTED } else { weekday_color(d as u32) };
                    g.text(name, small, Rect::new(r.x + p(8.0) + d as i32 * w, r.y + p(44.0), w, p(24.0)), color, Align::Center);
                }
                let (today, f) = (zone::today(), font(s, 11.0, 400, ""));
                for (hot, cell) in self.spots() {
                    let Hot::Day(day) = hot else { continue };
                    let a = cell.f().grown(-2.0 * s);
                    let chosen = *set && day == *value;
                    if chosen {
                        g.fill(a, 6.0 * s, ORANGE);
                    } else if *hover == Some(hot) {
                        g.fill(a, 6.0 * s, HOVER);
                    }
                    if day == today && !chosen {
                        g.outline(a, 6.0 * s, ORANGE, 1.5 * s);
                    }
                    let ink = if chosen {
                        WHITE
                    } else if day.first_of_month() != *month {
                        Color(0xb7ad9c)
                    } else {
                        weekday_color(day.weekday())
                    };
                    g.text(&day.day().to_string(), f, cell, ink, Align::Center);
                }
                for (hot, label) in [(Hot::Clear, "삭제"), (Hot::Today, "오늘")] {
                    let b = spot(hot);
                    if *hover == Some(hot) {
                        g.fill(b.f(), 6.0 * s, HOVER);
                    }
                    g.text(label, font(s, 11.0, 700, label), b, Color(0xb96936), Align::Center);
                }
            }
            List::Time { values, offsets, column, hover } => {
                for c in 0..3 {
                    let area = self.column(c);
                    g.push(area, -offsets[c]);
                    for i in 0..TIME_ROWS[c] {
                        let row = Rect::new(area.x + p(2.0), area.y + i as i32 * self.row(), area.w - p(4.0), self.row() - p(2.0));
                        if !g.shows(row) {
                            continue;
                        }
                        let chosen = values[c] == i;
                        if chosen {
                            g.fill(row.f(), 6.0 * s, Color(0xffe1ca));
                        } else if *hover == Some(Hot::Row(c, i)) {
                            g.fill(row.f(), 6.0 * s, HOVER);
                        }
                        if chosen && *column == c {
                            g.outline(row.f(), 6.0 * s, ORANGE, 1.5 * s);
                        }
                        let label = match c {
                            0 => ["오전", "오후"][i].to_owned(),
                            1 => format!("{:02}", i + 1),
                            _ => format!("{i:02}"),
                        };
                        g.text(&label, font(s, 12.0, if chosen { 700 } else { 400 }, &label), row, INK, Align::Center);
                    }
                    g.pop();
                }
                let done = spot(Hot::Done);
                let fill = if *hover == Some(Hot::Done) { Color(0xff865f) } else { ORANGE };
                g.boxed(done.f(), 9.0 * s, fill, RIM, 1.5 * s);
                g.text("확인", font(s, 12.0, 700, "확인"), done, INK, Align::Center);
            }
        }
    }
}

/// Below the field, or above it when there is more room there; always inside the window.
fn place(anchor: Rect, (w, h): (i32, i32), window: Rect, s: f32) -> Rect {
    let gap = px(2.0, s);
    let below = anchor.bottom() + gap;
    let fits = below + h <= window.bottom() - gap;
    let y = if fits || anchor.y - window.y < h { below } else { anchor.y - gap - h };
    let limit = |v: i32, low: i32, high: i32| v.min(high).max(low);
    Rect::new(limit(anchor.x, window.x + gap, window.right() - w - gap), limit(y, window.y + gap, window.bottom() - h - gap), w, h)
}

/// The arrow at the right edge of a select field.
pub fn select_box(g: &Canvas, r: Rect, label: &str, focused: bool, s: f32) {
    field_box(g, r, focused, s);
    let pad = px(16.0, s);
    let room = Rect::new(r.x + pad, r.y, r.w - pad - px(28.0, s), r.h);
    g.label(label, font(s, 13.0, 700, label), room, INK, Align::Left);
    let size = 12.0 * s;
    let a = Area::new(r.right() as f32 - 20.0 * s, r.y as f32 + (r.h as f32 - size) / 2.0, size, size);
    g.icon("chevron", a, INK, 4.4);
}

pub fn select_height(s: f32) -> i32 {
    (font(s, 13.0, 400, "").line + 24.0 * s).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_a_date_moves_through_its_parts() {
        let mut field = Parts::new(false);
        for c in "20261231".chars() {
            assert!(field.typed(c));
        }
        assert_eq!(field.value(), "2026-12-31");
        field.at = 1;
        field.typed('2');
        assert_eq!((field.value().as_str(), field.at), ("", 2));
        field.key(VK_UP, false);
        assert_eq!(field.value(), "2026-02-01");
        field.key(VK_BACK, false);
        assert_eq!(field.value(), "");
    }

    #[test]
    fn times_use_a_twelve_hour_clock() {
        let mut field = Parts::new(true);
        for (text, want) in [("00:05", "오전 12:05"), ("12:30", "오후 12:30"), ("23:59", "오후 11:59")] {
            field.set(text);
            assert_eq!(format!("{} {}:{}", field.text(0), field.text(1), field.text(2)), want);
            assert_eq!(field.value(), text);
        }
        field.set("");
        field.at = 0;
        for c in "p0930".chars() {
            field.typed(c);
        }
        assert_eq!(field.value(), "21:30");
    }

    #[test]
    fn the_time_list_starts_and_ends_at_the_same_time() {
        let mut field = Parts::new(true);
        for text in ["00:00", "09:30", "12:00", "23:59"] {
            field.set(text);
            let window = Rect::new(0, 0, 800, 600);
            let mut popup = Popup::for_parts(Owner::TaskDue, &field, Rect::new(10, 550, 100, 30), window, 1.0);
            assert_eq!(popup.rect.cut(window), popup.rect);
            assert_eq!(popup.key(VK_RETURN), Pick::Value(text.into()));
        }
    }
}

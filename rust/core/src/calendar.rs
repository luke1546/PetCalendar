//! What the calendar window shows, worked out from the saved state: names, dates and sorted rows.
use crate::date::{days_in_month, Day};
use crate::model::*;
use crate::rules::{self, done, BUILT_IN_CATEGORIES};
use crate::zone::compare_korean;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub const WEEKDAYS: [&str; 7] = ["일", "월", "화", "수", "목", "금", "토"];

/// `1월 31일 (토)`
pub fn format_day(day: Day) -> String {
    let (_, m, d) = day.ymd();
    format!("{m}월 {d}일 ({})", WEEKDAYS[day.weekday() as usize])
}

/// `2026년 1월 31일 토요일`
pub fn format_full(day: Day) -> String {
    let (y, m, d) = day.ymd();
    format!("{y}년 {m}월 {d}일 {}요일", WEEKDAYS[day.weekday() as usize])
}

/// `1. 31.`
pub fn format_short(day: Day) -> String {
    let (_, m, d) = day.ymd();
    format!("{m}. {d}.")
}

pub fn repeat_label(repeat: &str) -> String {
    if let Some((week, day)) = rules::nth_weekday(repeat) {
        let week = match week {
            1 => "첫째",
            2 => "둘째",
            3 => "셋째",
            4 => "넷째",
            _ => "마지막",
        };
        return format!("매월 {week} {}요일", WEEKDAYS[day as usize]);
    }
    match repeat {
        "daily" => "매일",
        "weekdays" => "평일 (월~금)",
        "weekly" => "매주",
        "biweekly" => "격주",
        "monthly" => "매월",
        "yearly" => "매년",
        _ => "반복 안 함",
    }
    .into()
}

pub fn category_name<'a>(settings: &'a Settings, id: &str) -> &'a str {
    if let Some(custom) = settings.categories.iter().find(|c| c.id == id) {
        return &custom.name;
    }
    match id {
        "meeting" => "회의",
        "deadline" => "마감",
        "personal" => "개인",
        _ => "업무",
    }
}

/// `#rrggbb`
pub fn category_color<'a>(settings: &'a Settings, id: &str) -> &'a str {
    if let Some(custom) = settings.categories.iter().find(|c| c.id == id) {
        return &custom.color;
    }
    match id {
        "meeting" => "#a5d9f6",
        "deadline" => "#f6acc1",
        "personal" => "#b9dfa7",
        _ => "#ffb078",
    }
}

/// Categories offered in filters and the editor: the remaining built-in ones, then the user's own.
pub fn categories(settings: &Settings) -> Vec<String> {
    let built_in = BUILT_IN_CATEGORIES.iter().map(|b| b.to_string()).filter(|b| !settings.hidden_categories.contains(b));
    built_in.chain(settings.categories.iter().map(|c| c.id.clone())).collect()
}

pub fn default_category(settings: &Settings) -> String {
    categories(settings).into_iter().next().unwrap_or_else(|| "work".into())
}

/// Digits and symbols, then Hangul, then Latin; each group in Korean dictionary order.
pub fn compare_titles(a: &str, b: &str) -> Ordering {
    let group = |s: &str| match s.chars().next() {
        None => -1,
        Some('\u{ac00}'..='\u{d7af}' | '\u{3130}'..='\u{318f}') => 1,
        Some(c) if (c as u32) < 0x250 && c.is_alphabetic() => 2,
        Some(_) => 0,
    };
    group(a).cmp(&group(b)).then_with(|| compare_korean(a, b))
}

/// Order inside one date: open before done, timed before all-day, then by time and title.
pub fn compare_day(a: &Occurrence, b: &Occurrence) -> Ordering {
    let (x, y) = (&a.event, &b.event);
    let end = |e: &Event| if e.end_time.is_empty() { "99:99".to_owned() } else { e.end_time.clone() };
    done(x, &a.start_date)
        .cmp(&done(y, &b.start_date))
        .then(x.start_time.is_empty().cmp(&y.start_time.is_empty()))
        .then_with(|| x.start_time.cmp(&y.start_time))
        .then_with(|| end(x).cmp(&end(y)))
        .then_with(|| compare_titles(&x.title, &y.title))
        .then_with(|| a.key.cmp(&b.key))
}

/// The dates of a month grid: its first Sunday and how many days (whole weeks) it shows.
pub fn month_range(month: Day) -> (Day, i32) {
    let first = month.first_of_month();
    let offset = first.weekday() as i32;
    let (y, m, _) = first.ymd();
    (first.add(-offset), (offset + days_in_month(y, m) as i32 + 6) / 7 * 7)
}

/// Which schedules are shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Filter {
    /// `all` or a category id.
    pub category: String,
    /// Trimmed and in lower case; empty for no search.
    pub search: String,
}

impl Default for Filter {
    fn default() -> Self {
        Filter { category: "all".into(), search: String::new() }
    }
}

impl Filter {
    pub fn matches(&self, e: &Event) -> bool {
        (self.category == "all" || e.category == self.category)
            && (self.search.is_empty() || format!("{} {}", e.title, e.note).to_lowercase().contains(&self.search))
    }
}

/// The sorted schedules of `days` dates from `from`, one list for each date.
pub fn index(state: &State, filter: &Filter, from: Day, days: i32) -> Vec<Vec<Occurrence>> {
    let to = from.add(days - 1);
    let mut rows: Vec<Vec<Occurrence>> = vec![Vec::new(); days as usize];
    let shown = state.events.iter().filter(|e| filter.matches(e));
    for o in rules::occurrences_unsorted(shown, &from.key(), &to.key()) {
        let start = rules::date(&o.start_date).max(from);
        let end = rules::date(&o.end_date).min(to);
        for day in start.0..=end.0 {
            rows[(day - from.0) as usize].push(o.clone());
        }
    }
    for row in &mut rows {
        row.sort_by(compare_day);
    }
    rows
}

/// Past dates never ticked off: single schedules from the last 60 days, repeating ones from the
/// last 7 (a missed daily habit would otherwise fill the list).
pub fn overdue(state: &State, today: Day) -> Vec<Occurrence> {
    let (now, recent) = (today.key(), today.add(-7).key());
    let mut list = rules::occurrences(&state.events, &today.add(-60).key(), &today.add(-1).key());
    list.retain(|o| o.end_date < now && !done(&o.event, &o.start_date) && (o.event.repeat == "none" || o.start_date >= recent));
    list
}

/// The occurrence the D-day counts to, if a schedule is chosen.
pub fn dday_target(state: &State, today: Day) -> Option<Occurrence> {
    state.events.iter().find(|e| e.pinned).map(|e| rules::dday_occurrence(e, &today.key()))
}

/// Tasks as listed: open first, then by due date and age.
pub fn task_rows(state: &State) -> Vec<Task> {
    let mut list: Vec<Task> = state.tasks.iter().filter(|t| !state.settings.hide_completed || !t.done).cloned().collect();
    let due = |t: &Task| if t.due_date.is_empty() { "9999".to_owned() } else { t.due_date.clone() };
    list.sort_by(|a, b| a.done.cmp(&b.done).then_with(|| due(a).cmp(&due(b))).then_with(|| a.created_at.cmp(&b.created_at)));
    list
}

/// Titles used most often, each as its latest schedule: shortcuts for a new schedule.
pub fn frequent(state: &State, count: usize) -> Vec<Arc<Event>> {
    let mut groups: HashMap<&str, (usize, &Arc<Event>)> = HashMap::new();
    for e in &state.events {
        let entry = groups.entry(e.title.trim()).or_insert((0, e));
        entry.0 += 1;
        if e.start_date > entry.1.start_date {
            entry.1 = e;
        }
    }
    let mut list: Vec<_> = groups.into_values().collect();
    list.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.start_date.cmp(&a.1.start_date)).then_with(|| a.1.id.cmp(&b.1.id)));
    list.into_iter().take(count).map(|(_, e)| e.clone()).collect()
}

/// Different schedules shown on the dates of `month` itself.
pub fn count_in_month(rows: &[Vec<Occurrence>], from: Day, month: Day) -> usize {
    let first = month.first_of_month();
    let next = first.add_months(1);
    let days = rows.iter().enumerate().filter(|(i, _)| (first..next).contains(&from.add(*i as i32)));
    days.flat_map(|(_, row)| row.iter().map(|o| o.event.id.as_str())).collect::<HashSet<_>>().len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(id: &str, title: &str, date: &str, time: &str) -> Arc<Event> {
        Arc::new(Event {
            id: id.into(),
            title: title.into(),
            start_date: date.into(),
            end_date: date.into(),
            start_time: time.into(),
            category: "work".into(),
            repeat: "none".into(),
            ..Event::default()
        })
    }

    #[test]
    fn a_month_grid_is_whole_weeks_from_sunday() {
        let day = |k| Day::parse(k).unwrap();
        assert_eq!(month_range(day("2026-12-30")), (day("2026-11-29"), 35));
        assert_eq!(month_range(day("2026-02-10")), (day("2026-02-01"), 28));
        assert_eq!(month_range(day("2026-08-01")), (day("2026-07-26"), 42));
    }

    #[test]
    fn rows_put_done_last_and_untimed_after_timed() {
        let mut finished = (*event("d", "가", "2026-12-30", "08:00")).clone();
        finished.completed_dates.push("2026-12-30".into());
        let mut trip = (*event("t", "여행", "2026-12-29", "")).clone();
        trip.end_date = "2026-12-31".into();
        let state = State {
            events: vec![
                Arc::new(finished),
                Arc::new(trip),
                event("b", "보고", "2026-12-30", "09:00"),
                event("a", "Alpha", "2026-12-30", "09:00"),
            ],
            ..State::default()
        };
        let from = Day::parse("2026-12-29").unwrap();
        let rows = index(&state, &Filter::default(), from, 3);
        let ids = |i: usize| rows[i].iter().map(|o| o.event.id.as_str()).collect::<String>();
        assert_eq!((ids(0), ids(1), ids(2)), ("t".into(), "batd".into(), "t".into()));
        assert_eq!(count_in_month(&rows, from, from), 4);
        let search = Filter { search: "alp".into(), ..Filter::default() };
        assert_eq!(index(&state, &search, from, 3)[1].len(), 1);
    }
}

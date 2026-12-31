//! What a valid calendar file is, and which dates a schedule falls on.
use crate::date::{days_in_month, parse_time, Day};
use crate::model::*;
use crate::zone::{compare_korean, Zone};
use crate::{AppError, Result};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::sync::Arc;

pub const BUILT_IN_CATEGORIES: [&str; 4] = ["work", "meeting", "deadline", "personal"];
const REPEATS: [&str; 7] = ["none", "daily", "weekdays", "weekly", "biweekly", "monthly", "yearly"];
pub const FONT_KEYS: [&str; 3] = ["default", "jua", "childfund"];
const MAX_BYTES: usize = 5 * 1024 * 1024;
const MAX_ITEMS: usize = 10_000;
/// The largest whole number JavaScript can hold; 2.x files came from there.
const MAX_REVISION: f64 = 9_007_199_254_740_991.0;

type Raw = Map<String, Value>;

fn check(ok: bool, message: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(AppError::new(400, message))
    }
}

pub fn is_date(text: &str) -> bool {
    Day::parse(text).is_some()
}

/// A date that was already checked.
pub fn date(key: &str) -> Day {
    Day::parse(key).unwrap_or(Day(0))
}

pub fn add_days(key: &str, days: i32) -> String {
    date(key).add(days).key()
}

/// Length as the data format counts it (UTF-16 units).
pub fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The longest start of `text` that fits in `max` UTF-16 units.
pub fn cut(text: &str, max: usize) -> &str {
    let mut used = 0;
    for (at, c) in text.char_indices() {
        used += c.len_utf16();
        if used > max {
            return &text[..at];
        }
    }
    text
}

fn text_of<'a>(o: &'a Raw, key: &str) -> Option<&'a str> {
    o.get(key).and_then(Value::as_str)
}

fn whole(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|n| n.is_finite() && n.fract() == 0.0)
}

fn small(value: Option<&Value>) -> Option<i32> {
    whole(value).filter(|n| n.abs() <= f64::from(i32::MAX)).map(|n| n as i32)
}

/// Present, and null or a number.
fn reminder(o: &Raw, key: &str, message: &str) -> Result<Option<i32>> {
    match o.get(key) {
        Some(Value::Null) => Ok(None),
        value => small(value).map(Some).ok_or_else(|| AppError::new(400, message)),
    }
}

fn dates(o: &Raw, key: &str, message: &str) -> Result<Vec<String>> {
    let Some(value) = o.get(key) else { return Ok(Vec::new()) };
    let wrong = || AppError::new(400, message);
    let list = value.as_array().filter(|l| l.len() <= MAX_ITEMS).ok_or_else(wrong)?;
    let mut seen = HashSet::new();
    let mut result = Vec::with_capacity(list.len());
    for item in list {
        let text = item.as_str().filter(|t| is_date(t)).ok_or_else(wrong)?;
        if seen.insert(text) {
            result.push(text.to_owned());
        }
    }
    Ok(result)
}

fn limited(o: &Raw, key: &str, max: usize, label: &str, required: bool) -> Result<String> {
    text_of(o, key)
        .filter(|s| units(s) <= max && (!required || !s.trim().is_empty()))
        .map(str::to_owned)
        .ok_or_else(|| AppError::new(400, format!("{label}을(를) 확인해 주세요.")))
}

fn flag(o: &Raw, key: &str, default: bool, message: &str) -> Result<bool> {
    match o.get(key) {
        None => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(AppError::new(400, message)),
    }
}

fn read_event(value: &Value) -> Result<Event> {
    let empty = Raw::new();
    let e = value.as_object().unwrap_or(&empty);
    let field = |key: &str, message: &str| text_of(e, key).map(str::to_owned).ok_or_else(|| AppError::new(400, message));
    const DATES: &str = "일정의 시작일과 종료일을 확인해 주세요.";
    const TIMES: &str = "일정 시간을 확인해 주세요.";
    let event = Event {
        start_date: field("startDate", DATES)?,
        end_date: field("endDate", DATES)?,
        start_time: field("startTime", TIMES)?,
        end_time: field("endTime", TIMES)?,
        category: field("category", "일정 분류를 확인해 주세요.")?,
        repeat: field("repeat", "반복 방식을 확인해 주세요.")?,
        repeat_until: field("repeatUntil", "반복 종료일을 확인해 주세요.")?,
        reminder: reminder(e, "reminder", "알림 시간을 확인해 주세요.")?,
        pinned: e.get("pinned").and_then(Value::as_bool).ok_or_else(|| AppError::new(400, "D-day 설정을 확인해 주세요."))?,
        pinned_date: if e.contains_key("pinnedDate") {
            field("pinnedDate", "D-day 날짜를 확인해 주세요.")?
        } else {
            String::new()
        },
        completed_dates: dates(e, "completedDates", "일정 완료 기록을 확인해 주세요.")?,
        excluded_dates: dates(e, "excludedDates", "반복 일정 제외 날짜를 확인해 주세요.")?,
        id: limited(e, "id", 100, "항목 ID", true)?,
        title: limited(e, "title", 200, "일정 제목", true)?.trim().to_owned(),
        note: limited(e, "note", 5000, "메모", false)?,
    };
    check_event(&event)?;
    Ok(event)
}

fn check_event(e: &Event) -> Result<()> {
    check(is_date(&e.start_date) && is_date(&e.end_date) && e.end_date >= e.start_date, "일정의 시작일과 종료일을 확인해 주세요.")?;
    let time = |t: &str| t.is_empty() || parse_time(t).is_some();
    check(time(&e.start_time) && time(&e.end_time) && (e.end_time.is_empty() || !e.start_time.is_empty()), "일정 시간을 확인해 주세요.")?;
    check(e.end_date != e.start_date || e.end_time.is_empty() || e.end_time >= e.start_time, "종료 시간이 시작 시간보다 빠릅니다.")?;
    check(REPEATS.contains(&e.repeat.as_str()) || nth_weekday(&e.repeat).is_some(), "반복 방식을 확인해 주세요.")?;
    check(e.repeat_until.is_empty() || (is_date(&e.repeat_until) && e.repeat_until >= e.start_date), "반복 종료일을 확인해 주세요.")?;
    check(valid_reminder(e.reminder), "알림 시간을 확인해 주세요.")?;
    check(e.pinned_date.is_empty() || is_date(&e.pinned_date), "D-day 날짜를 확인해 주세요.")?;
    check(!e.title.trim().is_empty() && units(&e.title) <= 200, "일정 제목을(를) 확인해 주세요.")?;
    check(units(&e.note) <= 5000, "메모을(를) 확인해 주세요.")
}

fn valid_reminder(value: Option<i32>) -> bool {
    matches!(value, None | Some(0 | 10 | 30 | 60))
}

/// `monthly:<week>:<weekday>` as (1-4 or -1 for the last, 0 = Sunday).
pub fn nth_weekday(repeat: &str) -> Option<(i32, u32)> {
    let (week, day) = repeat.strip_prefix("monthly:")?.split_once(':')?;
    let week = match week {
        "1" => 1,
        "2" => 2,
        "3" => 3,
        "4" => 4,
        "-1" => -1,
        _ => return None,
    };
    let day = day.parse::<u32>().ok().filter(|d| *d <= 6 && day.len() == 1)?;
    Some((week, day))
}

fn read_task(value: &Value) -> Result<Task> {
    const WRONG: &str = "할 일 형식을 확인해 주세요.";
    let wrong = || AppError::new(400, WRONG);
    let t = value.as_object().ok_or_else(wrong)?;
    let task = Task {
        due_date: text_of(t, "dueDate").ok_or_else(wrong)?.to_owned(),
        done: t.get("done").and_then(Value::as_bool).ok_or_else(wrong)?,
        id: limited(t, "id", 100, "항목 ID", true)?,
        title: limited(t, "title", 200, "할 일 제목", true)?.trim().to_owned(),
        created_at: limited(t, "createdAt", 40, "생성 시각", true)?,
    };
    check(task.due_date.is_empty() || is_date(&task.due_date), WRONG)?;
    Ok(task)
}

fn read_settings(value: Option<&Value>) -> Result<Settings> {
    const WRONG: &str = "설정 형식을 확인해 주세요.";
    const CATEGORY: &str = "분류 설정을 확인해 주세요.";
    let wrong = || AppError::new(400, WRONG);
    let s = value.and_then(Value::as_object).ok_or_else(wrong)?;
    let default = Settings::default();
    let mut categories = Vec::new();
    if let Some(list) = s.get("categories") {
        for item in list.as_array().ok_or_else(|| AppError::new(400, CATEGORY))? {
            let c = item.as_object().ok_or_else(|| AppError::new(400, CATEGORY))?;
            let part = |key, message| text_of(c, key).map(str::to_owned).ok_or_else(|| AppError::new(400, message));
            categories.push(Category {
                id: part("id", CATEGORY)?,
                name: part("name", "분류 이름은 1~12자로 적어 주세요.")?,
                color: part("color", "분류 색상을 확인해 주세요.")?,
            });
        }
    }
    let mut hidden_categories = Vec::new();
    if let Some(list) = s.get("hiddenCategories") {
        for item in list.as_array().ok_or_else(|| AppError::new(400, CATEGORY))? {
            hidden_categories.push(item.as_str().ok_or_else(|| AppError::new(400, CATEGORY))?.to_owned());
        }
    }
    let hotkey = match s.get("hotkey") {
        None => Hotkey::default(),
        Some(value) => {
            let read = || {
                let h = value.as_object()?;
                Some(Hotkey { enabled: h.get("enabled")?.as_bool()?, modifiers: small(h.get("modifiers"))?, key: small(h.get("key"))? })
            };
            read().ok_or_else(|| AppError::new(400, "단축키 형식을 확인해 주세요."))?
        }
    };
    Ok(Settings {
        hide_completed: s.get("hideCompleted").and_then(Value::as_bool).ok_or_else(wrong)?,
        notifications: s.get("notifications").and_then(Value::as_bool).ok_or_else(wrong)?,
        default_reminder: reminder(s, "defaultReminder", WRONG)?,
        desktop_popups: flag(s, "desktopPopups", default.desktop_popups, WRONG)?,
        notification_sound: flag(s, "notificationSound", default.notification_sound, WRONG)?,
        bold_text: flag(s, "boldText", default.bold_text, "글씨 굵게 설정을 확인해 주세요.")?,
        font_family: match s.get("fontFamily") {
            None => default.font_family,
            Some(v) => v.as_str().ok_or_else(|| AppError::new(400, "글꼴을 확인해 주세요."))?.to_owned(),
        },
        text_scale: match s.get("textScale") {
            None => default.text_scale,
            value => small(value).ok_or_else(|| AppError::new(400, "글씨 크기를 확인해 주세요."))?,
        },
        categories,
        hidden_categories,
        hotkey,
    })
}

fn check_settings(s: &Settings) -> Result<()> {
    const CATEGORY: &str = "분류 설정을 확인해 주세요.";
    check(s.categories.len() <= 20, CATEGORY)?;
    let mut ids = HashSet::new();
    for c in &s.categories {
        let id = c.id.strip_prefix("c-").unwrap_or("");
        let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
        check((1..=16).contains(&id.len()) && id.bytes().all(plain) && ids.insert(&c.id), CATEGORY)?;
        check(!c.name.trim().is_empty() && units(&c.name) <= 12, "분류 이름은 1~12자로 적어 주세요.")?;
        let hex = c.color.strip_prefix('#').unwrap_or("");
        let digit = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        check(hex.len() == 6 && hex.bytes().all(digit), "분류 색상을 확인해 주세요.")?;
    }
    let mut hidden = HashSet::new();
    let known = |h: &String| BUILT_IN_CATEGORIES.contains(&h.as_str());
    check(s.hidden_categories.iter().all(|h| known(h) && hidden.insert(h)), CATEGORY)?;
    check(s.hidden_categories.len() < BUILT_IN_CATEGORIES.len() || !s.categories.is_empty(), "분류는 하나 이상 있어야 해요.")?;
    check(valid_reminder(s.default_reminder), "설정 형식을 확인해 주세요.")?;
    check(FONT_KEYS.contains(&s.font_family.as_str()), "글꼴을 확인해 주세요.")?;
    check((0..=2).contains(&s.text_scale), "글씨 크기를 확인해 주세요.")?;
    validate_hotkey(&s.hotkey)
}

pub fn validate_hotkey(h: &Hotkey) -> Result<()> {
    let known = matches!(h.key, 9 | 32 | 192 | 65..=90 | 48..=57 | 112..=122);
    check((0..=7).contains(&h.modifiers) && known, "단축키 형식을 확인해 주세요.")?;
    check(
        !h.enabled || h.modifiers & 3 != 0 || (112..=122).contains(&h.key) || (h.modifiers == 4 && h.key == 192),
        "Ctrl 또는 Alt를 조합하거나 F1~F11, Shift + `를 선택해 주세요.",
    )?;
    check(!h.enabled || !(h.modifiers == 1 && h.key == 9), "Alt + Tab은 Windows 창 전환 키입니다. 다른 조합을 선택해 주세요.")
}

pub fn hotkey_label(h: &Hotkey) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (bit, name) in [(2, "Ctrl"), (1, "Alt"), (4, "Shift")] {
        if h.modifiers & bit != 0 {
            parts.push(name.into());
        }
    }
    parts.push(match h.key {
        9 => "Tab".into(),
        32 => "Space".into(),
        192 => "`".into(),
        key if key >= 112 => format!("F{}", key - 111),
        key => char::from(key as u8).to_string(),
    });
    parts.join(" + ")
}

/// Reads a calendar file or backup. Everything in the result has been checked.
pub fn validate(json: &str) -> Result<State> {
    check(json.len() <= MAX_BYTES, "파일은 5MB 이하여야 합니다.")?;
    let raw: Value =
        serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|_| AppError::new(400, "올바른 JSON 백업 파일이 아닙니다."))?;
    validate_value(&raw)
}

pub fn validate_value(raw: &Value) -> Result<State> {
    let raw = raw
        .as_object()
        .filter(|r| whole(r.get("version")) == Some(1.0))
        .ok_or_else(|| AppError::new(400, "지원하는 펫 캘린더 백업 파일이 아닙니다."))?;
    let list =
        |key: &str| raw.get(key).and_then(Value::as_array).ok_or_else(|| AppError::new(400, "일정 또는 할 일 형식이 올바르지 않습니다."));
    let (events, tasks) = (list("events")?, list("tasks")?);
    check(events.len() <= MAX_ITEMS && tasks.len() <= MAX_ITEMS, "저장 가능한 항목 수를 초과했습니다.")?;
    let revision = whole(raw.get("revision")).filter(|n| (0.0..=MAX_REVISION).contains(n));
    let state = State {
        version: 1,
        revision: revision.unwrap_or(0.0) as i64,
        updated_at: text_of(raw, "updatedAt").map(str::to_owned),
        events: events.iter().map(|e| read_event(e).map(Arc::new)).collect::<Result<_>>()?,
        tasks: tasks.iter().map(read_task).collect::<Result<_>>()?,
        settings: read_settings(raw.get("settings"))?,
    };
    check_links(&state)?;
    check_settings(&state.settings)?;
    Ok(state)
}

/// Checks a state edited in memory, by the same rules as a file.
pub fn check_state(state: &State) -> Result<()> {
    check(state.events.len() <= MAX_ITEMS && state.tasks.len() <= MAX_ITEMS, "저장 가능한 항목 수를 초과했습니다.")?;
    for event in &state.events {
        check_event(event)?;
        check(
            event.completed_dates.len() <= MAX_ITEMS && event.completed_dates.iter().all(|d| is_date(d)),
            "일정 완료 기록을 확인해 주세요.",
        )?;
        check(
            event.excluded_dates.len() <= MAX_ITEMS && event.excluded_dates.iter().all(|d| is_date(d)),
            "반복 일정 제외 날짜를 확인해 주세요.",
        )?;
    }
    for task in &state.tasks {
        check(task.due_date.is_empty() || is_date(&task.due_date), "할 일 형식을 확인해 주세요.")?;
        check(!task.title.trim().is_empty() && units(&task.title) <= 200, "할 일 제목을(를) 확인해 주세요.")?;
    }
    check_links(state)?;
    check_settings(&state.settings)
}

/// Ids are unique and every category exists.
fn check_links(state: &State) -> Result<()> {
    let custom: HashSet<&str> = state.settings.categories.iter().map(|c| c.id.as_str()).collect();
    let mut ids = HashSet::new();
    for e in &state.events {
        check(BUILT_IN_CATEGORIES.contains(&e.category.as_str()) || custom.contains(e.category.as_str()), "일정 분류를 확인해 주세요.")?;
        check(ids.insert(e.id.as_str()), "중복된 항목 ID가 있습니다.")?;
    }
    for t in &state.tasks {
        check(ids.insert(t.id.as_str()), "중복된 항목 ID가 있습니다.")?;
    }
    Ok(())
}

pub fn done(e: &Event, key: &str) -> bool {
    e.completed_dates.iter().any(|d| d == key)
}

fn excluded(e: &Event, key: &str) -> bool {
    e.excluded_dates.iter().any(|d| d == key)
}

/// Days from the first to the last date of one occurrence.
pub fn span(e: &Event) -> i32 {
    date(&e.end_date).0 - date(&e.start_date).0
}

/// Whether the repeat rule starts an occurrence on `day`, ignoring its start, end and excluded dates.
fn rule_hits(repeat: &str, original: Day, day: Day) -> bool {
    match repeat {
        "none" => day == original,
        "daily" => true,
        "weekdays" => !day.is_weekend(),
        "weekly" => (day.0 - original.0) % 7 == 0,
        "biweekly" => (day.0 - original.0) % 14 == 0,
        _ => {
            let ((_, om, od), (y, m, d)) = (original.ymd(), day.ymd());
            let last = days_in_month(y, m);
            match nth_weekday(repeat) {
                Some((-1, weekday)) => day.weekday() == weekday && d + 7 > last,
                Some((week, weekday)) => day.weekday() == weekday && d.div_ceil(7) == week as u32,
                None => (repeat != "yearly" || m == om) && d == od.min(last),
            }
        }
    }
}

pub fn occurs_on(e: &Event, key: &str) -> bool {
    if excluded(e, key) || key < e.start_date.as_str() {
        return false;
    }
    if e.repeat != "none" && !e.repeat_until.is_empty() && key > e.repeat_until.as_str() {
        return false;
    }
    rule_hits(&e.repeat, date(&e.start_date), date(key))
}

fn occurrence(e: &Arc<Event>, start: Day, span: i32) -> Occurrence {
    let start_date = start.key();
    Occurrence { key: format!("{}@{start_date}", e.id), end_date: start.add(span).key(), start_date, event: e.clone() }
}

/// Every occurrence that touches `from`..=`to`, in the order of `events`.
pub fn occurrences_unsorted<'a>(events: impl IntoIterator<Item = &'a Arc<Event>>, from: &str, to: &str) -> Vec<Occurrence> {
    let (first, last) = (date(from), date(to));
    let mut list = Vec::new();
    for e in events {
        let original = date(&e.start_date);
        let span = span(e);
        if e.repeat == "none" {
            if original <= last && original.add(span) >= first {
                list.push(occurrence(e, original, span));
            }
            continue;
        }
        let start = first.add(-span).max(original);
        let finish = if e.repeat_until.is_empty() { last } else { last.min(date(&e.repeat_until)) };
        let mut add = |day: Day| {
            if day >= start && day <= finish && (e.excluded_dates.is_empty() || !excluded(e, &day.key())) {
                list.push(occurrence(e, day, span));
            }
        };
        match e.repeat.as_str() {
            "daily" | "weekdays" => {
                for n in start.0..=finish.0 {
                    if e.repeat == "daily" || !Day(n).is_weekend() {
                        add(Day(n));
                    }
                }
            }
            "weekly" | "biweekly" => {
                let period = if e.repeat == "weekly" { 7 } else { 14 };
                let mut n = start.0 + (original.0 - start.0).rem_euclid(period);
                while n <= finish.0 {
                    add(Day(n));
                    n += period;
                }
            }
            "yearly" => {
                let (_, month, day) = original.ymd();
                for year in start.year()..=finish.year() {
                    if let Some(d) = Day::new(year, month, day.min(days_in_month(year, month))) {
                        add(d);
                    }
                }
            }
            repeat => {
                let nth = nth_weekday(repeat);
                let mut cursor = start.first_of_month();
                while cursor <= finish {
                    let (year, month, _) = cursor.ymd();
                    let days = days_in_month(year, month);
                    let day = match nth {
                        None => original.day().min(days),
                        Some((-1, weekday)) => days - (cursor.add(days as i32 - 1).weekday() + 7 - weekday) % 7,
                        Some((week, weekday)) => 1 + (weekday + 7 - cursor.weekday()) % 7 + (week as u32 - 1) * 7,
                    };
                    add(cursor.add(day as i32 - 1));
                    if (year, month) == (9999, 12) {
                        break;
                    }
                    cursor = cursor.add(days as i32);
                }
            }
        }
    }
    list
}

/// The same, by date, start time and title.
pub fn occurrences<'a>(events: impl IntoIterator<Item = &'a Arc<Event>>, from: &str, to: &str) -> Vec<Occurrence> {
    let mut list = occurrences_unsorted(events, from, to);
    list.sort_by(|a, b| {
        (&a.start_date, &a.event.start_time)
            .cmp(&(&b.start_date, &b.event.start_time))
            .then_with(|| compare_korean(&a.event.title, &b.event.title))
    });
    list
}

pub fn dday(key: &str, today: &str) -> String {
    match date(key).0 - date(today).0 {
        0 => "D-day".into(),
        days if days > 0 => format!("D−{days}"),
        days => format!("D+{}", -days),
    }
}

/// The date a D-day schedule counts to. For a repeating one: the chosen date while it is still ahead,
/// else the next date, else (a series that has ended) its last date.
pub fn dday_occurrence(e: &Arc<Event>, today: &str) -> Occurrence {
    let mut start = e.start_date.clone();
    if e.repeat != "none" {
        if !e.pinned_date.is_empty() && e.pinned_date.as_str() >= today && occurs_on(e, &e.pinned_date) {
            start.clone_from(&e.pinned_date);
        } else {
            let from = if today > e.start_date.as_str() { today } else { &e.start_date };
            if let Some(found) = next_occurrence(e, from).or_else(|| last_occurrence(e)) {
                start = found;
            }
        }
    }
    occurrence(e, date(&start), span(e))
}

fn next_occurrence(e: &Arc<Event>, from: &str) -> Option<String> {
    let mut cursor = date(from);
    let end = if e.repeat_until.is_empty() { cursor.add_months(2400) } else { date(&e.repeat_until) };
    let limit = end.min(Day::new(9000, 1, 1).unwrap());
    while cursor <= limit {
        let to = cursor.add(399).min(limit);
        let first = cursor.key();
        let starts = occurrences_unsorted([e], &first, &to.key()).into_iter().map(|o| o.start_date);
        if let Some(hit) = starts.filter(|k| *k >= first).min() {
            return Some(hit);
        }
        cursor = to.add(1);
    }
    None
}

fn last_occurrence(e: &Arc<Event>) -> Option<String> {
    if e.repeat_until.is_empty() {
        return None;
    }
    let first = date(&e.start_date);
    let mut cursor = date(&e.repeat_until);
    while cursor >= first {
        let back = cursor.add(-399).max(first);
        let (from, to) = (back.key(), cursor.key());
        let starts = occurrences_unsorted([e], &from, &to).into_iter().map(|o| o.start_date);
        if let Some(hit) = starts.filter(|k| *k >= from && *k <= to).max() {
            return Some(hit);
        }
        cursor = back.add(-1);
    }
    None
}

/// When the alarm of this occurrence is due (milliseconds since 1970), if it has one.
pub fn reminder_at(o: &Occurrence) -> Option<i64> {
    let before = o.event.reminder?;
    if done(&o.event, &o.start_date) {
        return None;
    }
    let minutes = parse_time(&o.event.start_time).unwrap_or(9 * 60);
    let utc = Zone::local().to_utc_first(date(&o.start_date).at(0, minutes));
    Some(utc.0 * 1000 - i64::from(before) * 60_000)
}

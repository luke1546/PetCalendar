//! iCalendar (.ics) import and export, for Google Calendar, Outlook and Apple Calendar.
//!
//! Import understands all-day and timed events, multi-day spans, the repeats this app has, EXDATE
//! and RDATE. A repeat rule the app cannot express keeps only its first date and is counted as
//! simplified, so a rule is never silently widened.
use crate::date::{digits, Day, Moment};
use crate::model::Event;
use crate::rules::{self, cut};
use crate::store::new_id;
use crate::zone::{now_utc, Zone};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

type Params = HashMap<String, String>;
type Props = HashMap<String, Vec<(Params, String)>>;

#[derive(Debug, Default)]
pub struct Import {
    pub events: Vec<Event>,
    pub simplified_titles: Vec<String>,
    pub skipped: usize,
    pub cancelled: usize,
}

impl Import {
    /// The notice (title, detail) when nothing new can be imported.
    pub fn nothing_to_import(&self, duplicates: usize) -> (&'static str, String) {
        if self.events.len() + self.skipped + self.cancelled == 0 {
            return ("가져올 일정이 없어요", "파일에서 일정(VEVENT)을 찾지 못했어요.".into());
        }
        let mut reasons = Vec::new();
        if duplicates > 0 {
            reasons.push(format!("같은 일정 {duplicates}개를 건너뛰었어요."));
        }
        if self.skipped > 0 {
            reasons.push(format!("가져오지 못한 일정 {}개는 건너뛰었어요.", self.skipped));
        }
        if self.cancelled > 0 {
            reasons.push(format!("취소된 일정 {}개는 가져오지 않았어요.", self.cancelled));
        }
        let title = if self.events.is_empty() { "가져올 일정이 없어요" } else { "이미 모두 들어 있어요" };
        (title, reasons.join("\n"))
    }
}

fn identity(e: &Event) -> String {
    let mut skipped = e.excluded_dates.clone();
    skipped.sort();
    [&e.title, &e.start_date, &e.start_time, &e.end_date, &e.end_time, &e.repeat, &e.repeat_until, &skipped.join(",")]
        .map(String::as_str)
        .join("|")
}

/// The imported schedules that are not here yet, and how many were.
pub fn fresh_events(existing: &[Arc<Event>], imported: &[Event]) -> (Vec<Event>, usize) {
    let mut seen: HashSet<String> = existing.iter().map(|e| identity(e)).collect();
    let fresh: Vec<Event> = imported.iter().filter(|e| seen.insert(identity(e))).cloned().collect();
    let duplicates = imported.len() - fresh.len();
    (fresh, duplicates)
}

fn starts_with(line: &str, prefix: &str) -> bool {
    line.get(..prefix.len()).is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

pub fn parse(text: &str, category: &str, reminder: Option<i32>) -> Import {
    let mut result = Import::default();
    let mut event: Option<Props> = None;
    let mut depth = 0;
    for line in unfold(text) {
        if line.eq_ignore_ascii_case("BEGIN:VEVENT") {
            event = Some(Props::new());
            depth = 0;
            continue;
        }
        let Some(props) = event.as_mut() else { continue };
        if starts_with(&line, "BEGIN:") {
            depth += 1; // a VALARM inside the event
            continue;
        }
        if starts_with(&line, "END:") {
            if depth > 0 {
                depth -= 1;
            } else if line.eq_ignore_ascii_case("END:VEVENT") {
                convert(props, category, reminder, &mut result);
                event = None;
            }
            continue;
        }
        if depth > 0 {
            continue;
        }
        let Some(colon) = find_colon(&line).filter(|c| *c > 0) else { continue };
        let mut head = line[..colon].split(';');
        let name = head.next().unwrap_or("").trim().to_ascii_uppercase();
        let params = head
            .filter_map(|p| p.split_once('='))
            .filter(|(key, _)| !key.is_empty())
            .map(|(key, value)| (key.to_ascii_uppercase(), value.trim_matches('"').to_owned()))
            .collect();
        props.entry(name).or_default().push((params, line[colon + 1..].to_owned()));
    }
    result
}

/// A colon inside a quoted parameter is not the separator.
fn find_colon(line: &str) -> Option<usize> {
    let mut quoted = false;
    for (at, b) in line.bytes().enumerate() {
        match b {
            b'"' => quoted = !quoted,
            b':' if !quoted => return Some(at),
            _ => {}
        }
    }
    None
}

fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        match (raw.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ if !raw.is_empty() => lines.push(raw.to_owned()),
            _ => {}
        }
    }
    lines
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(next) => out.push(next),
            None => out.push(c),
        }
    }
    out
}

fn first<'a>(props: &'a Props, name: &str) -> Option<&'a str> {
    props.get(name).map(|list| list[0].1.as_str())
}

fn text(props: &Props, name: &str) -> String {
    unescape(first(props, name).unwrap_or("")).trim().to_owned()
}

/// The value as local time, and whether it was a date without a time.
fn when(props: &Props, name: &str) -> Option<(Moment, bool)> {
    let (params, value) = &props.get(name)?[0];
    parse_when(value, params)
}

fn parse_when(value: &str, params: &Params) -> Option<(Moment, bool)> {
    let value = value.trim();
    let day = |b: &[u8]| {
        if b.len() != 8 {
            return None;
        }
        Day::new(digits(&b[0..4])? as i32, digits(&b[4..6])?, digits(&b[6..8])?)
    };
    let date_type = params.get("VALUE").is_some_and(|v| v.eq_ignore_ascii_case("DATE"));
    if rules::units(value) == 8 || (date_type && !value.is_empty()) {
        return Some((day(value.as_bytes().get(..8)?)?.at(0, 0), true));
    }
    let utc = value.ends_with(['Z', 'z']);
    let core = if utc { &value[..value.len() - 1] } else { value }.as_bytes();
    if !matches!(core.len(), 13 | 15) || core[8] != b'T' {
        return None;
    }
    let (hour, minute) = (digits(&core[9..11])?, digits(&core[11..13])?);
    let second = if core.len() == 15 { digits(&core[13..15])? } else { 0 };
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let mut at = Moment(day(&core[..8])?.at(i64::from(hour), i64::from(minute)).0 + i64::from(second));
    if utc {
        at = Zone::local().from_utc(at);
    } else if let Some(zone) = params.get("TZID").and_then(|id| zone(id)) {
        if let Some(moment) = zone.to_utc_exact(at) {
            at = Zone::local().from_utc(moment);
        }
    }
    Some((at.clamp(Moment::MIN, Moment::MAX), false))
}

/// Windows ids work directly; Google and Apple use IANA names, mapped here for common zones.
fn zone(id: &str) -> Option<Zone> {
    const IANA: [(&str, &str); 16] = [
        ("Asia/Seoul", "Korea Standard Time"),
        ("Asia/Tokyo", "Tokyo Standard Time"),
        ("Asia/Shanghai", "China Standard Time"),
        ("Asia/Hong_Kong", "China Standard Time"),
        ("Asia/Taipei", "Taipei Standard Time"),
        ("Asia/Singapore", "Singapore Standard Time"),
        ("Etc/UTC", "UTC"),
        ("Europe/London", "GMT Standard Time"),
        ("Europe/Paris", "Romance Standard Time"),
        ("Europe/Berlin", "W. Europe Standard Time"),
        ("America/New_York", "Eastern Standard Time"),
        ("America/Chicago", "Central Standard Time"),
        ("America/Denver", "Mountain Standard Time"),
        ("America/Los_Angeles", "Pacific Standard Time"),
        ("Australia/Sydney", "AUS Eastern Standard Time"),
        ("UTC", "UTC"),
    ];
    let known = IANA.iter().find(|(iana, _)| iana.eq_ignore_ascii_case(id));
    Zone::find(known.map_or(id, |(_, windows)| windows))
}

enum Length {
    Seconds(i64),
    /// Longer than the calendar itself.
    TooLong,
    NotADuration,
}

/// `P1W2DT3H4M5S`; a sign is accepted and ignored.
fn duration(text: &str) -> Length {
    const LIMIT: i64 = 10_000 * 366 * 86_400;
    let text = text.trim();
    let Some(mut rest) = text.strip_prefix(['+', '-']).unwrap_or(text).strip_prefix('P') else {
        return Length::NotADuration;
    };
    let mut total = 0i64;
    let mut too_long = false;
    let mut units: &[(char, i64)] = &[('W', 7 * 86_400), ('D', 86_400)];
    let mut in_time = false;
    while !rest.is_empty() {
        if let Some(time) = rest.strip_prefix('T').filter(|_| !in_time) {
            in_time = true;
            units = &[('H', 3600), ('M', 60), ('S', 1)];
            rest = time;
            continue;
        }
        let end = rest.bytes().take_while(u8::is_ascii_digit).count();
        let Some(unit) = rest[end..].chars().next().filter(|_| end > 0) else { return Length::NotADuration };
        let Some(index) = units.iter().position(|(name, _)| *name == unit) else { return Length::NotADuration };
        match rest[..end].parse::<i64>().ok().and_then(|n| n.checked_mul(units[index].1)) {
            Some(seconds) if seconds <= LIMIT => total += seconds,
            _ => too_long = true,
        }
        units = &units[index + 1..];
        rest = &rest[end + 1..];
    }
    if too_long {
        Length::TooLong
    } else {
        Length::Seconds(total)
    }
}

/// The end that a duration gives; Err when it goes past the last supported date.
fn end_by_duration(text: Option<&str>, start: Moment) -> Result<Option<Moment>, ()> {
    match text.filter(|t| !t.is_empty()).map(duration) {
        None | Some(Length::NotADuration) => Ok(None),
        Some(Length::TooLong) => Err(()),
        Some(Length::Seconds(n)) => start.checked_add(n).map(Some).ok_or(()),
    }
}

fn convert(props: &Props, category: &str, reminder: Option<i32>, result: &mut Import) {
    // A changed copy of one repeat; the series itself is imported.
    if props.contains_key("RECURRENCE-ID") {
        result.skipped += 1;
        return;
    }
    if first(props, "STATUS").is_some_and(|s| s.trim().eq_ignore_ascii_case("CANCELLED")) {
        result.cancelled += 1;
        return;
    }
    let Some((start, all_day)) = when(props, "DTSTART") else {
        result.skipped += 1;
        return;
    };
    let mut end = when(props, "DTEND").map(|(at, _)| at);
    if end.is_none() {
        match end_by_duration(first(props, "DURATION"), start) {
            Ok(found) => end = found,
            Err(()) => {
                result.skipped += 1;
                return;
            }
        }
    }
    let mut title = text(props, "SUMMARY");
    if title.is_empty() {
        title = "(제목 없음)".into();
    }
    let mut note = text(props, "DESCRIPTION");
    let location = text(props, "LOCATION");
    if !location.is_empty() {
        note = format!("장소: {location}{}{note}", if note.is_empty() { "" } else { "\n" });
    }
    let mut series = Event {
        id: new_id(),
        title: cut(&title, 200).to_owned(),
        note: cut(&note, 5000).to_owned(),
        category: category.to_owned(),
        repeat: "none".into(),
        reminder,
        ..Event::default()
    };
    place(&mut series, start, end, all_day);
    let template = series.clone();
    match repeat_of(&series, first(props, "RRULE").unwrap_or(""), start) {
        Ok((repeat, until)) => {
            series.repeat = repeat;
            series.repeat_until = until;
        }
        Err(()) => result.simplified_titles.push(series.title.clone()),
    }
    let excluded = list_values(props, "EXDATE");
    if series.repeat != "none" {
        for value in &excluded {
            let key = value.start.date().key();
            if !series.excluded_dates.contains(&key) {
                series.excluded_dates.push(key);
            }
        }
    }
    result.events.push(series.clone());

    // Each RDATE that the series does not already have becomes a schedule of its own.
    let mut taken: HashSet<i64> = excluded.iter().map(|v| v.start.0.div_euclid(60)).collect();
    taken.insert(start.0.div_euclid(60));
    for value in list_values(props, "RDATE") {
        let at = value.start;
        if !taken.insert(at.0.div_euclid(60)) {
            continue;
        }
        let same_time = (at.hour(), at.minute()) == (start.hour(), start.minute());
        if same_time && rules::occurs_on(&series, &at.date().key()) {
            continue;
        }
        let own_end = match (value.end, end) {
            (Err(()), _) => Err(()),
            (Ok(Some(own)), _) => Ok(Some(own)),
            (Ok(None), Some(end)) => end.checked_add(at.0 - start.0).map(Some).ok_or(()),
            (Ok(None), None) => Ok(None),
        };
        let Ok(own_end) = own_end else {
            result.skipped += 1;
            continue;
        };
        let mut extra = Event { id: new_id(), ..template.clone() };
        place(&mut extra, at, own_end, all_day);
        result.events.push(extra);
    }
}

/// Sets the date and time fields from the start and end.
fn place(e: &mut Event, start: Moment, end: Option<Moment>, all_day: bool) {
    let first = start.date();
    e.start_date = first.key();
    e.end_date.clone_from(&e.start_date);
    e.start_time.clear();
    e.end_time.clear();
    if all_day {
        // An all-day DTEND is the day after the last day.
        if let Some(end) = end {
            e.end_date = end.date().add(-1).max(first).key();
        }
        return;
    }
    e.start_time = start.hhmm();
    let Some(end) = end.filter(|end| *end > start) else { return };
    if end.seconds() == 0 && end.date() > first {
        // Ending exactly at midnight belongs to the day before.
        e.end_date = end.date().add(-1).key();
        if e.end_date == e.start_date {
            e.end_time = "23:59".into();
        }
    } else {
        e.end_date = end.date().key();
        e.end_time = end.hhmm();
    }
}

struct ListValue {
    start: Moment,
    /// The end of a PERIOD; Err when its duration is too long.
    end: Result<Option<Moment>, ()>,
}

fn list_values(props: &Props, name: &str) -> Vec<ListValue> {
    let mut values = Vec::new();
    for (params, text) in props.get(name).into_iter().flatten() {
        for item in text.split(',') {
            let mut parts = item.split('/');
            let Some((start, _)) = parse_when(parts.next().unwrap_or(""), params) else { continue };
            let end = match parts.next().map(str::trim) {
                None => Ok(None),
                Some(tail) if tail.starts_with(['P', 'p', '+', '-']) => end_by_duration(Some(tail), start),
                Some(tail) => Ok(parse_when(tail, params).map(|(at, _)| at)),
            };
            values.push(ListValue { start, end });
        }
    }
    values
}

const DAYS: [&str; 7] = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];

/// The app's repeat and its last date for an RRULE; Err when the app has no such repeat.
fn repeat_of(e: &Event, rule: &str, start: Moment) -> Result<(String, String), ()> {
    if rule.is_empty() {
        return Ok(("none".into(), String::new()));
    }
    let mut parts: HashMap<String, String> = HashMap::new();
    for (key, value) in rule.split(';').filter_map(|p| p.split_once('=')) {
        parts.entry(key.trim().to_ascii_uppercase()).or_insert_with(|| value.trim().to_uppercase());
    }
    let part = |key: &str| parts.get(key).map(String::as_str);
    let repeat = repeat_name(e, &parts, start).ok_or(())?;
    if let Some(until) = part("UNTIL") {
        let Some((at, date_only)) = parse_when(until, &Params::new()) else { return Ok((repeat, String::new())) };
        let mut last = at.date();
        // A timed UNTIL is an instant: on its own date an occurrence counts only if it starts by then.
        if !date_only && !e.start_time.is_empty() && last > start.date() && at.hhmm() < e.start_time {
            last = last.add(-1);
        }
        return Ok((repeat, last.key().max(e.start_date.clone())));
    }
    let Some(count) = part("COUNT") else { return Ok((repeat, String::new())) };
    let count = count.parse::<usize>().ok().filter(|c| (1..=100_000).contains(c)).ok_or(())?;
    let probe = Arc::new(Event { repeat: repeat.clone(), ..e.clone() });
    let mut seen = 0;
    let mut cursor = start.date();
    while cursor.year() < 9000 {
        let to = cursor.add_months(120);
        let first = cursor.key();
        let mut dates: Vec<String> =
            rules::occurrences_unsorted([&probe], &first, &to.key()).into_iter().map(|o| o.start_date).filter(|k| *k >= first).collect();
        dates.sort();
        if seen + dates.len() >= count {
            return Ok((repeat, dates.swap_remove(count - seen - 1)));
        }
        seen += dates.len();
        cursor = to.add(1);
    }
    Err(())
}

fn repeat_name(e: &Event, parts: &HashMap<String, String>, start: Moment) -> Option<String> {
    const KNOWN: [&str; 9] = ["FREQ", "INTERVAL", "UNTIL", "COUNT", "BYDAY", "BYMONTHDAY", "BYSETPOS", "BYMONTH", "WKST"];
    const WEEKDAYS: &str = "FR,MO,TH,TU,WE";
    const EVERY_DAY: &str = "FR,MO,SA,SU,TH,TU,WE";
    if parts.keys().any(|k| !KNOWN.contains(&k.as_str())) {
        return None;
    }
    let part = |key: &str| parts.get(key).map(String::as_str);
    let every = part("INTERVAL").map_or(1, |n| n.parse::<i32>().unwrap_or(0));
    let (by_day, by_month_day, by_month, by_set) = (part("BYDAY"), part("BYMONTHDAY"), part("BYMONTH"), part("BYSETPOS"));
    let days = by_day.map(|list| {
        let mut days: Vec<&str> = list.split(',').map(str::trim).collect();
        days.sort_unstable();
        days.join(",")
    });
    let days = days.as_deref();
    let (_, month, day) = start.date().ymd();
    let weekday = start.date().weekday();
    let index = |code: &str| DAYS.iter().position(|d| *d == code.trim()).map(|i| i as u32);
    let start_day = by_day.is_none_or(|d| index(d) == Some(weekday));
    let plain = by_month_day.is_none() && by_month.is_none() && by_set.is_none();
    let is = |value: Option<&str>, number: u32| value.is_none_or(|v| v == number.to_string());
    let name = match part("FREQ")? {
        "DAILY" if every == 1 && plain => match days {
            None | Some(EVERY_DAY) => "daily",
            Some(WEEKDAYS) => "weekdays",
            _ => return None,
        },
        "WEEKLY" if plain => match (every, days) {
            (1, Some(WEEKDAYS)) => "weekdays",
            (1, Some(EVERY_DAY)) => "daily",
            (1, _) if start_day => "weekly",
            (2, _) if start_day => "biweekly",
            _ => return None,
        },
        "MONTHLY" if every == 1 && by_month.is_none() => match by_day {
            // The app moves the 29th-31st to a short month's last day, while iCalendar skips the month.
            None if by_set.is_none() && is(by_month_day, day) && day <= 28 => "monthly",
            // "2TU", or TU with BYSETPOS=2; -1 is the last one.
            Some(rule) if by_month_day.is_none() && rule.is_ascii() && rule.len() >= 2 => {
                let (position, code) = rule.split_at(rule.len() - 2);
                let number = position.trim_start_matches(['+', '-']);
                if !position.is_empty() && (number.len() != 1 || position.len() > 2) {
                    return None;
                }
                let week: i32 = if position.is_empty() { by_set? } else { position }.trim().parse().ok()?;
                if !(week == -1 || (1..=4).contains(&week)) || index(code) != Some(weekday) {
                    return None;
                }
                return Some(format!("monthly:{week}:{weekday}"));
            }
            _ => return None,
        },
        "YEARLY" if every == 1 && by_day.is_none() && by_set.is_none() => {
            if !(is(by_month, month) && is(by_month_day, day)) && !leap_day_yearly(e, start, by_month, by_month_day) {
                return None;
            }
            "yearly"
        }
        _ => return None,
    };
    Some(name.into())
}

/// How many days the UTC date of a schedule's start is from its local date.
fn utc_shift(e: &Event, start: Moment) -> i32 {
    if e.start_time.is_empty() {
        0
    } else {
        Zone::local().to_utc(start).date().0 - start.date().0
    }
}

/// The rules `leap_day_rule` writes are this app's yearly repeat only for the same UTC shift.
fn leap_day_yearly(e: &Event, start: Moment, by_month: Option<&str>, by_month_day: Option<&str>) -> bool {
    let (_, month, day) = start.date().ymd();
    if (month, day) != (2, 29) {
        return false;
    }
    let shift = utc_shift(e, start);
    let (m, d) = if shift > 0 { (3, 1) } else { (2, shift - 1) };
    by_month == Some(&m.to_string()) && by_month_day == Some(&d.to_string())
}

/// The app keeps a Feb 29 yearly repeat on Feb 28 in common years, while a plain FREQ=YEARLY skips
/// them, so the last day of February is named instead (on the UTC day, for timed schedules).
fn leap_day_rule(e: &Event) -> String {
    match utc_shift(e, local(&e.start_date, &e.start_time)) {
        shift if shift > 0 => "BYMONTH=3;BYMONTHDAY=1".into(),
        shift => format!("BYMONTH=2;BYMONTHDAY={}", shift - 1),
    }
}

fn local(date: &str, time: &str) -> Moment {
    rules::date(date).at(0, crate::date::parse_time(time).unwrap_or(0))
}

fn compact(m: Moment) -> String {
    format!("{}T{:02}{:02}{:02}Z", m.date().key().replace('-', ""), m.hour(), m.minute(), m.seconds() % 60)
}

fn utc(local: Moment) -> String {
    compact(Zone::local().to_utc(local))
}

pub fn write(events: &[Arc<Event>], category_name: impl Fn(&str) -> String) -> String {
    let mut out = String::new();
    let stamp = compact(now_utc());
    let day = |key: &str| key.replace('-', "");
    let mut line = |text: String| fold(&mut out, &text);
    for header in ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//PetCalendar//KO", "CALSCALE:GREGORIAN"] {
        line(header.into());
    }
    line("X-WR-CALNAME:펫 캘린더".into());
    for e in events {
        let all_day = e.start_time.is_empty();
        line("BEGIN:VEVENT".into());
        line(format!("UID:{}@petcalendar", e.id));
        line(format!("DTSTAMP:{stamp}"));
        if all_day {
            line(format!("DTSTART;VALUE=DATE:{}", day(&e.start_date)));
            line(format!("DTEND;VALUE=DATE:{}", day(&rules::add_days(&e.end_date, 1))));
        } else {
            let start = local(&e.start_date, &e.start_time);
            let hour_later = Moment(start.0 + 3600);
            let end = if !e.end_time.is_empty() {
                local(&e.end_date, &e.end_time)
            } else if e.end_date != e.start_date {
                local(&e.end_date, &e.start_time)
            } else {
                hour_later
            };
            line(format!("DTSTART:{}", utc(start)));
            line(format!("DTEND:{}", utc(if end <= start { hour_later } else { end })));
        }
        line(format!("SUMMARY:{}", escape(&e.title)));
        if !e.note.is_empty() {
            line(format!("DESCRIPTION:{}", escape(&e.note)));
        }
        let category = category_name(&e.category);
        if !category.is_empty() {
            line(format!("CATEGORIES:{}", escape(&category)));
        }
        if let Some(rule) = rule_of(e) {
            line(format!("RRULE:{rule}"));
        }
        for x in &e.excluded_dates {
            line(if all_day { format!("EXDATE;VALUE=DATE:{}", day(x)) } else { format!("EXDATE:{}", utc(local(x, &e.start_time))) });
        }
        if let Some(minutes) = e.reminder {
            line("BEGIN:VALARM".into());
            line("ACTION:DISPLAY".into());
            line(format!("DESCRIPTION:{}", escape(&e.title)));
            line(format!("TRIGGER:-PT{minutes}M"));
            line("END:VALARM".into());
        }
        line("END:VEVENT".into());
    }
    line("END:VCALENDAR".into());
    out
}

fn rule_of(e: &Event) -> Option<String> {
    let start = rules::date(&e.start_date);
    let mut rule = match e.repeat.as_str() {
        "daily" => "FREQ=DAILY".to_owned(),
        "weekdays" => "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR".to_owned(),
        "weekly" => "FREQ=WEEKLY".to_owned(),
        "biweekly" => "FREQ=WEEKLY;INTERVAL=2".to_owned(),
        "monthly" => format!("FREQ=MONTHLY;BYMONTHDAY={}", start.day()),
        "yearly" if (start.month(), start.day()) == (2, 29) => format!("FREQ=YEARLY;{}", leap_day_rule(e)),
        "yearly" => "FREQ=YEARLY".to_owned(),
        repeat => {
            let (week, weekday) = rules::nth_weekday(repeat)?;
            format!("FREQ=MONTHLY;BYDAY={week}{}", DAYS[weekday as usize])
        }
    };
    if !e.repeat_until.is_empty() {
        rule += ";UNTIL=";
        rule += &if e.start_time.is_empty() { e.repeat_until.replace('-', "") } else { utc(local(&e.repeat_until, "23:59")) };
    }
    Some(rule)
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace("\r\n", "\n").replace('\n', "\\n")
}

/// Lines longer than 75 octets continue on the next line after a space (RFC 5545 3.1).
fn fold(out: &mut String, text: &str) {
    let mut octets = 0;
    for c in text.chars() {
        if octets + c.len_utf8() > 75 {
            out.push_str("\r\n ");
            octets = 1;
        }
        out.push(c);
        octets += c.len_utf8();
    }
    out.push_str("\r\n");
}

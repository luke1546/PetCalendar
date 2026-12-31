//! Changes to the saved state that take more than setting a field: moving schedules and tasks around
//! while completions, left-out dates and the D-day mark stay with the dates they belong to.
use crate::date::{days_in_month, Day};
use crate::model::*;
use crate::rules::{self, add_days, date, done};
use crate::store::new_id;
use crate::zone::{epoch_ms, iso_utc};
use crate::{calendar, AppError, Result};
use std::sync::Arc;

pub fn find_event<'a>(s: &'a mut State, id: &str) -> Result<&'a mut Event> {
    let found = s.events.iter_mut().find(|e| e.id == id);
    found.map(Arc::make_mut).ok_or_else(|| AppError::new(400, "일정을 찾지 못했습니다."))
}

/// Takes the D-day mark off every schedule.
pub fn unpin(s: &mut State) {
    for e in s.events.iter_mut().filter(|e| e.pinned || !e.pinned_date.is_empty()) {
        let e = Arc::make_mut(e);
        e.pinned = false;
        e.pinned_date.clear();
    }
}

/// Leaves one date out of a repeating schedule.
pub fn exclude(s: &mut State, id: &str, day: &str) -> Result<()> {
    let e = find_event(s, id)?;
    if !e.excluded_dates.iter().any(|d| d == day) {
        e.excluded_dates.push(day.to_owned());
    }
    if e.pinned && e.pinned_date == day {
        e.pinned = false;
        e.pinned_date.clear();
    }
    Ok(())
}

/// `e` once, on `start`, as a schedule of its own.
pub fn single(e: &Event, start: &str) -> Event {
    Event {
        id: new_id(),
        start_date: start.into(),
        end_date: add_days(start, rules::span(e)),
        repeat: "none".into(),
        repeat_until: String::new(),
        completed_dates: Vec::new(),
        excluded_dates: Vec::new(),
        pinned: false,
        pinned_date: String::new(),
        ..e.clone()
    }
}

/// Moves one date of a repeating schedule by `delta` days, out of the series.
pub fn move_one(s: &mut State, id: &str, day: &str, delta: i32, today: Day) -> Result<()> {
    let counted = calendar::dday_target(s, today).is_some_and(|t| t.event.id == id && t.start_date == day);
    let series = find_event(s, id)?;
    let start = add_days(day, delta);
    let mut moved = single(series, &start);
    if done(series, day) {
        moved.completed_dates.push(start.clone());
    }
    if series.pinned && (series.pinned_date == day || (series.pinned_date.is_empty() && counted)) {
        moved.pinned = true;
        moved.pinned_date = start;
        series.pinned = false;
        series.pinned_date.clear();
    }
    exclude(s, id, day)?;
    s.events.push(Arc::new(moved));
    Ok(())
}

/// Moves a whole schedule by `delta` days, with everything recorded for its dates. `day` is the
/// occurrence that was dragged.
pub fn move_whole(s: &mut State, id: &str, day: &str, delta: i32) -> Result<()> {
    let e = find_event(s, id)?;
    let shift = |key: &mut String| {
        if !key.is_empty() {
            *key = add_days(key, delta);
        }
    };
    for key in [&mut e.start_date, &mut e.end_date, &mut e.repeat_until, &mut e.pinned_date] {
        shift(key);
    }
    e.completed_dates.iter_mut().chain(&mut e.excluded_dates).for_each(shift);
    if let Some((week, _)) = rules::nth_weekday(&e.repeat) {
        let to = date(&add_days(day, delta));
        let (y, m, d) = to.ymd();
        let nth = d.div_ceil(7) as i32;
        let last = nth > 4 || (week == -1 && d + 7 > days_in_month(y, m));
        e.repeat = format!("monthly:{}:{}", if last { -1 } else { nth }, to.weekday());
    }
    if e.repeat != "none" {
        let probe = Event { excluded_dates: Vec::new(), ..e.clone() };
        let pinned = (!e.pinned_date.is_empty()).then_some(&e.pinned_date);
        if e.completed_dates.iter().chain(&e.excluded_dates).chain(pinned).any(|k| !rules::occurs_on(&probe, k)) {
            return Err(AppError::new(400, "반복 일정의 기존 기록을 보존하려면 이번 일정만 이동해 주세요."));
        }
    }
    Ok(())
}

/// Turns a schedule into a task due on its date. `one` takes only the date `day` of a series.
pub fn event_to_task(s: &mut State, id: &str, day: &str, one: bool) -> Result<()> {
    let e = find_event(s, id)?.clone();
    let single = one || e.repeat == "none";
    let due_date = if single { day.to_owned() } else { e.start_date.clone() };
    let mut task =
        Task { id: e.id.clone(), title: e.title.clone(), due_date, done: single && done(&e, day), created_at: iso_utc(epoch_ms()) };
    if one {
        exclude(s, id, day)?;
        task.id = new_id();
    } else {
        s.events.retain(|x| x.id != id);
    }
    if s.tasks.iter().any(|t| t.id == task.id) {
        task.id = new_id();
    }
    s.tasks.push(task);
    Ok(())
}

/// Turns a task into an all-day schedule on `day`.
pub fn task_to_event(s: &mut State, id: &str, day: &str) -> Result<()> {
    let at = s.tasks.iter().position(|t| t.id == id).ok_or_else(|| AppError::new(400, "할 일을 찾지 못했습니다."))?;
    let task = s.tasks.remove(at);
    s.events.push(Arc::new(Event {
        id: task.id,
        title: task.title,
        start_date: day.into(),
        end_date: day.into(),
        category: calendar::default_category(&s.settings),
        repeat: "none".into(),
        reminder: s.settings.default_reminder,
        completed_dates: if task.done { vec![day.to_owned()] } else { Vec::new() },
        ..Event::default()
    }));
    Ok(())
}

/// Brings missed schedules to today. A repeating one leaves the missed dates out and gets a single copy
/// today, unless it has an occurrence today anyway.
pub fn move_to_today(s: &mut State, items: &[Occurrence], today: &str) {
    let mut seen: Vec<&str> = Vec::new();
    for o in items {
        let id = o.event.id.as_str();
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        let mut missed: Vec<&Occurrence> = items.iter().filter(|x| x.event.id == id).collect();
        missed.sort_by(|a, b| a.start_date.cmp(&b.start_date));
        let Ok(e) = find_event(s, id) else { continue };
        let span = date(&missed[0].end_date).0 - date(&missed[0].start_date).0;
        if e.repeat == "none" {
            if !e.pinned_date.is_empty() {
                e.pinned_date = today.into();
            }
            e.start_date = today.into();
            e.end_date = add_days(today, span);
            continue;
        }
        for m in missed {
            if !e.excluded_dates.contains(&m.start_date) {
                e.excluded_dates.push(m.start_date.clone());
            }
        }
        let series = Arc::new(e.clone());
        if rules::occurrences_unsorted([&series], today, today).is_empty() {
            s.events.push(Arc::new(single(&series, today)));
        }
    }
}

pub fn complete(s: &mut State, items: &[Occurrence]) {
    for o in items {
        if let Ok(e) = find_event(s, &o.event.id) {
            if !done(e, &o.start_date) {
                e.completed_dates.push(o.start_date.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::check_state;

    fn event(id: &str, start: &str, end: &str, repeat: &str) -> Event {
        Event {
            id: id.into(),
            title: format!("일정 {id}"),
            start_date: start.into(),
            end_date: end.into(),
            category: "work".into(),
            repeat: repeat.into(),
            ..Event::default()
        }
    }
    fn state(events: Vec<Event>) -> State {
        State { events: events.into_iter().map(Arc::new).collect(), ..State::default() }
    }
    const TODAY: &str = "2026-12-30";

    #[test]
    fn one_date_leaves_its_series_with_its_marks() {
        let mut e = event("a", "2026-12-07", "2026-12-08", "weekly");
        e.completed_dates = vec!["2026-12-14".into()];
        (e.pinned, e.pinned_date) = (true, "2026-12-14".into());
        let mut s = state(vec![e]);
        move_one(&mut s, "a", "2026-12-14", 3, date(TODAY)).unwrap();
        check_state(&s).unwrap();
        let (series, moved) = (&s.events[0], &s.events[1]);
        assert_eq!((series.excluded_dates.as_slice(), series.pinned), (&["2026-12-14".to_owned()][..], false));
        assert_eq!((moved.start_date.as_str(), moved.end_date.as_str(), moved.repeat.as_str()), ("2026-12-17", "2026-12-18", "none"));
        assert_eq!((moved.completed_dates.as_slice(), moved.pinned_date.as_str()), (&["2026-12-17".to_owned()][..], "2026-12-17"));
    }

    #[test]
    fn a_whole_series_takes_its_records_along_or_stays() {
        let mut e = event("a", "2026-12-07", "2026-12-07", "weekly");
        e.completed_dates = vec!["2026-12-14".into()];
        e.repeat_until = "2027-01-31".into();
        let mut s = state(vec![e.clone()]);
        move_whole(&mut s, "a", "2026-12-14", -2).unwrap();
        assert_eq!((s.events[0].start_date.as_str(), s.events[0].repeat_until.as_str()), ("2026-12-05", "2027-01-29"));
        assert_eq!(s.events[0].completed_dates, ["2026-12-12"]);
        // Weekdays only: a completion cannot land on a Saturday.
        e.repeat = "weekdays".into();
        assert!(move_whole(&mut state(vec![e]), "a", "2026-12-14", 5).is_err());
        // The second Monday becomes the last Friday.
        let mut s = state(vec![event("b", "2026-12-14", "2026-12-14", "monthly:2:1")]);
        move_whole(&mut s, "b", "2026-12-14", 11).unwrap();
        assert_eq!(s.events[0].repeat, "monthly:4:5");
        move_whole(&mut s, "b", "2026-12-25", 6).unwrap();
        assert_eq!(s.events[0].repeat, "monthly:-1:4");
    }

    #[test]
    fn schedules_and_tasks_change_places() {
        let mut e = event("a", "2026-12-07", "2026-12-07", "none");
        e.completed_dates = vec!["2026-12-07".into()];
        let mut s = state(vec![e, event("r", "2026-12-01", "2026-12-01", "daily")]);
        event_to_task(&mut s, "a", "2026-12-07", false).unwrap();
        event_to_task(&mut s, "r", "2026-12-09", true).unwrap();
        assert_eq!((s.events.len(), s.tasks.len()), (1, 2));
        assert!(s.tasks[0].done && s.tasks[0].id == "a" && !s.tasks[1].done && s.tasks[1].id != "r");
        assert_eq!(s.events[0].excluded_dates, ["2026-12-09"]);
        task_to_event(&mut s, "a", "2026-12-20").unwrap();
        check_state(&s).unwrap();
        assert_eq!((s.events[1].start_date.as_str(), s.events[1].completed_dates[0].as_str()), ("2026-12-20", "2026-12-20"));
        assert!(task_to_event(&mut s, "a", TODAY).is_err());
    }

    #[test]
    fn missed_schedules_come_to_today_once() {
        let mut s = state(vec![
            event("one", "2026-12-20", "2026-12-22", "none"),
            event("daily", "2026-12-01", "2026-12-01", "daily"),
            event("weekly", "2026-12-07", "2026-12-07", "weekly"),
        ]);
        let missed = calendar::overdue(&s, date(TODAY));
        move_to_today(&mut s, &missed, TODAY);
        check_state(&s).unwrap();
        assert_eq!((s.events[0].start_date.as_str(), s.events[0].end_date.as_str()), (TODAY, "2027-01-01"));
        assert_eq!(s.events[1].excluded_dates.len(), 7);
        // Only the weekly one has nothing today, so it gets a copy.
        assert_eq!((s.events.len(), s.events[3].title.as_str()), (4, "일정 weekly"));
        assert!(calendar::overdue(&s, date(TODAY)).is_empty());
        let mut s = state(vec![event("one", "2026-12-20", "2026-12-20", "none")]);
        let missed = calendar::overdue(&s, date(TODAY));
        complete(&mut s, &missed);
        assert!(calendar::overdue(&s, date(TODAY)).is_empty());
    }
}

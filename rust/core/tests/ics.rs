//! iCalendar files, as 4.x checks them (tests/ReliabilityTests.cs).
use petcalendar_core::date::Day;
use petcalendar_core::ics::{fresh_events, parse, write, Import};
use petcalendar_core::model::Event;
use petcalendar_core::rules::occurrences;
use std::sync::Arc;

fn read(lines: &str) -> Import {
    parse(&file(lines), "work", None)
}
/// One or more VEVENTs, with lines separated by `;;` and events by `##`.
fn file(events: &str) -> String {
    let events: String =
        events.split("##").map(|e| format!("BEGIN:VEVENT\r\n{}\r\nEND:VEVENT\r\n", e.trim().replace(";;", "\r\n"))).collect();
    format!("BEGIN:VCALENDAR\r\n{events}END:VCALENDAR\r\n")
}
fn dates(events: &[Event], from: &str, to: &str) -> Vec<String> {
    let events: Vec<Arc<Event>> = events.iter().cloned().map(Arc::new).collect();
    occurrences(&events, from, to).iter().map(|o| o.start_date.clone()).collect()
}
fn single(lines: &str) -> (Event, Import) {
    let import = read(lines);
    assert_eq!(import.events.len(), 1, "{lines}");
    (import.events[0].clone(), import)
}
fn starts(import: &Import) -> Vec<String> {
    let mut found: Vec<String> =
        import.events.iter().filter(|e| e.repeat == "none").map(|e| format!("{} {}", e.start_date, e.start_time)).collect();
    found.sort();
    found
}
fn after(day: &str, days: i32) -> String {
    Day::parse(day).unwrap().add(days).key()
}

#[test]
fn counts_end_on_their_last_date() {
    let (e, r) = single("DTSTART;VALUE=DATE:20260101;;RRULE:FREQ=WEEKLY;COUNT=4000;;SUMMARY:긴 반복");
    assert_eq!((e.repeat.as_str(), e.repeat_until.as_str()), ("weekly", after("2026-01-01", 7 * 3999).as_str()));
    assert!(r.simplified_titles.is_empty());
    assert_eq!(dates(&[e.clone()], &e.start_date, &e.repeat_until).len(), 4000);
    let (e, r) = single("DTSTART;VALUE=DATE:20260101;;RRULE:FREQ=DAILY;COUNT=500000;;SUMMARY:너무 긴 반복");
    assert_eq!((e.repeat.as_str(), r.simplified_titles.len()), ("none", 1));
    for bad in ["0", "-3", "abc", ""] {
        let (e, r) = single(&format!("DTSTART;VALUE=DATE:20260101;;RRULE:FREQ=WEEKLY;COUNT={bad};;SUMMARY:x"));
        assert_eq!((e.repeat.as_str(), e.repeat_until.as_str(), r.simplified_titles.len()), ("none", "", 1), "{bad}");
    }
}

#[test]
fn month_ends_are_not_clamped() {
    for rule in ["FREQ=MONTHLY;BYMONTHDAY=31;COUNT=3", "FREQ=MONTHLY;COUNT=3"] {
        let (e, r) = single(&format!("DTSTART;VALUE=DATE:20260131;;RRULE:{rule};;SUMMARY:말일"));
        assert_eq!((e.repeat.as_str(), r.simplified_titles.len()), ("none", 1));
        assert_eq!(dates(&[e], "2026-01-01", "2026-12-31"), ["2026-01-31"]);
    }
    let (e, r) = single("DTSTART;VALUE=DATE:20260115;;RRULE:FREQ=MONTHLY;BYMONTHDAY=15;COUNT=3;;SUMMARY:15일");
    assert_eq!((e.repeat.as_str(), e.repeat_until.as_str(), r.simplified_titles.len()), ("monthly", "2026-03-15", 0));
}

#[test]
fn until_is_a_moment() {
    let until = |rule: &str| single(&format!("DTSTART:20260101T180000;;RRULE:FREQ=DAILY;UNTIL={rule};;SUMMARY:x")).0.repeat_until;
    assert_eq!(until("20260105T170000"), "2026-01-04");
    assert_eq!(until("20260105T180000"), "2026-01-05");
    assert_eq!(until("20260105T190000"), "2026-01-05");
    assert_eq!(until("20260105"), "2026-01-05");
    assert_eq!(until("20260101T170000"), "2026-01-01");
    let utc = petcalendar_core::zone::Zone::local().to_utc(Day::parse("2026-01-05").unwrap().at(17, 0));
    let (y, m, d) = utc.date().ymd();
    assert_eq!(until(&format!("{y:04}{m:02}{d:02}T{}00Z", utc.hhmm().replace(':', ""))), "2026-01-04");
    let (e, _) = single("DTSTART;VALUE=DATE:20260101;;RRULE:FREQ=DAILY;UNTIL=20260105T170000;;SUMMARY:종일");
    assert_eq!(e.repeat_until, "2026-01-05");
}

#[test]
fn a_duration_gives_the_end_or_skips_only_its_event() {
    for bad in ["P2147483648D", "P99999999999999999999999999D", "PT2562047788H", "P1000000000W"] {
        let r = read(&format!("DTSTART:20260101T100000;;DURATION:{bad};;SUMMARY:범위 밖"));
        assert_eq!((r.events.len(), r.skipped), (0, 1), "{bad}");
        let (title, detail) = r.nothing_to_import(0);
        assert_eq!(title, "가져올 일정이 없어요");
        assert!(detail.contains("가져오지 못한 일정 1개는 건너뛰었어요") && !detail.contains("찾지 못했어요"), "{detail}");
    }
    let r = read("DTSTART:20260101T100000;;DURATION:P2147483648D;;SUMMARY:범위 밖##DTSTART:20260102T100000;;DURATION:PT1H;;SUMMARY:정상");
    assert_eq!((r.events.len(), r.events[0].title.as_str(), r.skipped), (1, "정상", 1));
    let (e, _) = single("DTSTART:20260101T100000;;DURATION:PT1H;;SUMMARY:한 시간");
    assert_eq!((e.end_date.as_str(), e.end_time.as_str()), ("2026-01-01", "11:00"));
    let (e, _) = single("DTSTART;VALUE=DATE:20260101;;DURATION:P1W;;SUMMARY:일주일");
    assert_eq!((e.start_date.as_str(), e.end_date.as_str()), ("2026-01-01", "2026-01-07"));
}

#[test]
fn a_file_with_nothing_says_why() {
    let empty = parse("BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n", "work", None);
    assert_eq!(empty.nothing_to_import(0).1, "파일에서 일정(VEVENT)을 찾지 못했어요.");
    let cancelled = read("DTSTART:20260101T100000;;STATUS:CANCELLED;;SUMMARY:취소");
    assert_eq!(cancelled.cancelled, 1);
    assert!(cancelled.nothing_to_import(0).1.contains("취소된 일정 1개"));
    assert!(cancelled.nothing_to_import(2).1.contains("같은 일정 2개를 건너뛰었어요."));
}

#[test]
fn only_the_same_schedules_are_duplicates() {
    let text = "DTSTART:20260301T100000;;DTEND:20260301T110000;;SUMMARY:병원\
        ##DTSTART:20260301T100000;;DTEND:20260301T120000;;SUMMARY:병원\
        ##DTSTART:20260301T100000;;DTEND:20260301T110000;;RRULE:FREQ=WEEKLY;;SUMMARY:병원";
    let (fresh, duplicates) = fresh_events(&[], &read(text).events);
    assert_eq!((fresh.len(), duplicates), (3, 0));
    let stored: Vec<Arc<Event>> = fresh.into_iter().map(Arc::new).collect();
    let (none, duplicates) = fresh_events(&stored, &read(text).events);
    assert_eq!((none.len(), duplicates), (0, 3));
    let changed = text.replace("FREQ=WEEKLY", "FREQ=WEEKLY;;EXDATE:20260308T100000");
    let (added, duplicates) = fresh_events(&stored, &read(&changed).events);
    assert_eq!((added.len(), duplicates, added[0].repeat.as_str()), (1, 2, "weekly"));
}

#[test]
fn extra_dates_of_a_series_become_schedules() {
    let series = "DTSTART:20260301T100000;;DTEND:20260301T110000;;RRULE:FREQ=WEEKLY;COUNT=3;;";
    let text = file(&format!("{series}RDATE:20260322T100000;;SUMMARY:치과;;DESCRIPTION:세척 예약"));
    let r = parse(&text, "work", Some(10));
    assert_eq!((r.events.len(), r.events[0].repeat.as_str(), r.events[0].repeat_until.as_str()), (2, "weekly", "2026-03-15"));
    let x = &r.events[1];
    let times = (x.start_date.as_str(), x.end_date.as_str(), x.start_time.as_str(), x.end_time.as_str());
    assert_eq!(times, ("2026-03-22", "2026-03-22", "10:00", "11:00"));
    assert_eq!((x.title.as_str(), x.note.as_str(), x.reminder), ("치과", "세척 예약", Some(10)));
    assert!(x.id != r.events[0].id && x.excluded_dates.is_empty());

    let r = read("DTSTART;VALUE=DATE:20260301;;DTEND;VALUE=DATE:20260303;;RDATE;VALUE=DATE:20260320;;SUMMARY:출장");
    assert_eq!((r.events.len(), r.events[1].start_date.as_str(), r.events[1].end_date.as_str()), (2, "2026-03-20", "2026-03-21"));

    let r = read(&format!("{series}RDATE;VALUE=PERIOD:20260322T140000/PT2H;;RDATE:20260308T150000;;SUMMARY:병원"));
    assert_eq!(starts(&r), ["2026-03-08 15:00", "2026-03-22 14:00"]);
    assert_eq!((r.events[0].start_time.as_str(), r.events[0].end_time.as_str()), ("10:00", "11:00"));

    let r = read(&format!("{series}RDATE;VALUE=PERIOD:20260322T140000/20260322T153000,20260315T220000/PT3H;;SUMMARY:병원"));
    let mut ends: Vec<_> = r.events[1..].iter().map(|e| format!("{} {}", e.end_date, e.end_time)).collect();
    ends.sort();
    assert_eq!(ends, ["2026-03-16 01:00", "2026-03-22 15:30"]);

    let all = "RDATE:20260301T100000,20260308T100000,20260315T100000,20260322T100000,20260322T100000";
    let r = read(&format!("{series}EXDATE:20260315T100000;;{all};;SUMMARY:병원"));
    assert_eq!((starts(&r), r.events[0].excluded_dates.clone()), (vec!["2026-03-22 10:00".into()], vec!["2026-03-15".into()]));

    let seconds = series.replace("DTSTART:20260301T100000", "DTSTART:20260301T100030");
    let r = read(&format!("{seconds}RDATE:20260308T100000,20260322T100045;;SUMMARY:병원"));
    assert_eq!(starts(&r), ["2026-03-22 10:00"]);

    let plain = "DTSTART:20260301T100000;;DTEND:20260301T110000;;RDATE:20260305T100000,20260310T100000;;SUMMARY:회의";
    let stored: Vec<Arc<Event>> = read(plain).events.into_iter().map(Arc::new).collect();
    assert_eq!((stored.len(), fresh_events(&stored, &read(plain).events).1), (3, 3));
}

#[test]
fn leap_days_go_out_and_come_back() {
    for time in ["", "00:30"] {
        let e = Event {
            id: "leap".into(),
            title: "윤일".into(),
            start_date: "2024-02-29".into(),
            end_date: "2024-02-29".into(),
            start_time: time.into(),
            repeat: "yearly".into(),
            category: "work".into(),
            ..Event::default()
        };
        let text = write(&[Arc::new(e.clone())], |_| String::new());
        assert!(text.contains("RRULE:FREQ=YEARLY;BYMONTH="), "{text}");
        assert!(!time.is_empty() || text.contains("RRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-1\r\n"));
        let back = parse(&text, "work", None);
        assert!(back.simplified_titles.is_empty() && back.events[0].repeat == "yearly");
        let expected = dates(&[e], "2024-01-01", "2030-12-31");
        assert!(expected.len() == 7 && expected[1] == "2025-02-28" && expected[4] == "2028-02-29");
        assert_eq!(dates(&back.events, "2024-01-01", "2030-12-31"), expected);
    }
    for (start, rule, repeat) in [
        ("DTSTART;VALUE=DATE:20240229", "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-2", "none"),
        ("DTSTART;VALUE=DATE:20240229", "FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=1", "none"),
        ("DTSTART:20240229T120000", "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-2", "none"),
        ("DTSTART:20240229T120000", "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-1", "yearly"),
    ] {
        let (e, r) = single(&format!("{start};;RRULE:{rule};;SUMMARY:외부 규칙"));
        assert_eq!((e.repeat.as_str(), r.simplified_titles.len()), (repeat, usize::from(repeat == "none")), "{rule}");
    }
}

//! Which reminders are due, which were shown and which still wait to be seen: notifications.json,
//! shared with 4.x.
use crate::calendar::format_day;
use crate::date::Moment;
use crate::model::State;
use crate::rules::{self, done, occurrences, occurs_on, reminder_at};
use crate::store::{to_json, write_atomic};
use crate::zone::Zone;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Alarm {
    pub id: String,
    /// Empty for a test alarm.
    pub event_id: String,
    pub start_date: String,
    pub title: String,
    pub body: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Snoozed {
    alarm: Alarm,
    due_at: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Ledger {
    sent: BTreeMap<String, i64>,
    unread: Vec<Alarm>,
    legacy_imported: bool,
    #[serde(deserialize_with = "or_empty")]
    snoozed: Vec<Snoozed>,
}

fn or_empty<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Snoozed>, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}

pub struct Alarms {
    path: PathBuf,
    ledger: Ledger,
    /// 0 makes the first check look back a whole day, so reminders missed while the app was closed
    /// are shown once.
    last: i64,
    /// Could not be written. What was shown is still remembered here, so it is not shown twice.
    dirty: bool,
    /// Why it could not be written, for the log.
    pub problem: Option<String>,
    /// How often a sound was due, for tests.
    pub sounds: usize,
}

pub struct Check {
    pub fresh: Vec<Alarm>,
    /// Milliseconds until the next check.
    pub wait: i64,
}

impl Alarms {
    pub fn open(dir: &Path) -> Alarms {
        let path = dir.join("notifications.json");
        let read = |p: &Path| serde_json::from_str(std::fs::read_to_string(p).ok()?.trim_start_matches('\u{feff}')).ok();
        let ledger = read(&path).or_else(|| read(&backup(&path))).unwrap_or_default();
        Alarms { path, ledger, last: 0, dirty: false, problem: None, sounds: 0 }
    }

    fn save(&mut self) {
        let old = self.path.exists().then(|| backup(&self.path));
        let saved = write_atomic(&self.path, &to_json(&self.ledger), old.as_deref());
        self.dirty = saved.is_err();
        self.problem = saved.err().map(|e| e.to_string());
    }

    pub fn pending(&self) -> Vec<Alarm> {
        self.ledger.unread.clone()
    }

    pub fn check(&mut self, state: &State, now: i64) -> Check {
        let mut since = self.last.max(now - DAY);
        if since > now {
            since = now - MINUTE;
        }
        let keep = state.settings.desktop_popups;
        let today = Zone::local().from_utc(Moment(now.div_euclid(1000))).date();
        let (mut next, mut fresh) = (now + DAY, Vec::new());
        for mut snoozed in std::mem::take(&mut self.ledger.snoozed) {
            if snoozed.due_at <= now {
                snoozed.alarm.created_at = now;
                fresh.push(snoozed.alarm);
            } else {
                next = next.min(snoozed.due_at);
                self.ledger.snoozed.push(snoozed);
            }
        }
        let events = state.events.iter().filter(|e| e.reminder.is_some());
        for o in occurrences(events, &today.add(-2).key(), &today.add(2).key()) {
            let Some(at) = reminder_at(&o) else { continue };
            let id = format!("{}@{at}", o.key);
            if self.ledger.sent.contains_key(&id) {
                continue;
            }
            if at > now {
                next = next.min(at);
            } else if at > since {
                let time = if o.event.start_time.is_empty() { "오전 9시 · 종일 일정" } else { &o.event.start_time };
                let late = if at < now - MINUTE { "\n잠시 자리를 비운 동안 알림 시간이 지났어요." } else { "" };
                self.ledger.sent.insert(id.clone(), now);
                fresh.push(Alarm {
                    id,
                    event_id: o.event.id.clone(),
                    start_date: o.start_date.clone(),
                    title: o.event.title.clone(),
                    body: format!("{} {time}{late}", format_day(rules::date(&o.start_date))),
                    created_at: now,
                });
            }
        }
        self.last = now;
        self.ledger.sent.retain(|_, at| *at >= now - 7 * DAY);
        if keep {
            self.ledger.unread.extend(fresh.iter().cloned());
        }
        if !fresh.is_empty() || self.dirty {
            self.save();
        }
        if self.dirty {
            next = next.min(now + MINUTE);
        }
        if !fresh.is_empty() && keep && state.settings.notification_sound {
            self.sounds += 1;
        }
        Check { fresh, wait: (next - now + 10).clamp(20, DAY) }
    }

    /// Forgets alarms whose schedule is gone, finished or moved away.
    pub fn changed(&mut self, state: &State) {
        let gone = |a: &Alarm| {
            let event = state.events.iter().find(|e| e.id == a.event_id);
            !a.event_id.is_empty() && event.is_none_or(|e| done(e, &a.start_date) || !occurs_on(e, &a.start_date))
        };
        let count = |l: &Ledger| l.unread.len() + l.snoozed.len();
        let before = count(&self.ledger);
        self.ledger.unread.retain(|a| !gone(a));
        self.ledger.snoozed.retain(|s| !gone(&s.alarm));
        if count(&self.ledger) != before {
            self.save();
        }
    }

    pub fn test(&mut self, id: String, now: i64, start_date: String, sound: bool) {
        self.ledger.unread.push(Alarm {
            id: format!("test-{id}"),
            event_id: String::new(),
            start_date,
            title: "알림이 잘 도착했어요".into(),
            body: "펫 캘린더를 숨겨두어도 이렇게 알려드립니다.".into(),
            created_at: now,
        });
        self.save();
        self.sounds += usize::from(sound);
    }

    /// None is for all of them.
    pub fn acknowledge(&mut self, id: Option<&str>) {
        self.ledger.unread.retain(|a| id.is_some_and(|id| a.id != id));
        self.save();
    }

    pub fn snooze(&mut self, id: &str, minutes: i64, now: i64) {
        if !matches!(minutes, 5 | 10) {
            return;
        }
        if let Some(at) = self.ledger.unread.iter().position(|a| a.id == id) {
            let alarm = self.ledger.unread.remove(at);
            self.ledger.snoozed.retain(|s| s.alarm.id != id);
            self.ledger.snoozed.push(Snoozed { alarm, due_at: now + minutes * MINUTE });
            self.save();
        }
    }
}

pub fn backup(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".bak");
    name.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Event;
    use std::sync::Arc;

    fn setup(name: &str) -> (PathBuf, State, i64) {
        let dir = std::env::temp_dir().join(format!("petcalendar-alarms-{name}-{}", crate::store::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let event = Event {
            id: "e".into(),
            title: "회의".into(),
            start_date: "2026-12-30".into(),
            end_date: "2026-12-30".into(),
            start_time: "10:00".into(),
            repeat: "none".into(),
            reminder: Some(10),
            ..Event::default()
        };
        let state = State { events: vec![Arc::new(event)], ..State::default() };
        let at = Zone::local().to_utc_first(rules::date("2026-12-30").at(9, 50)).0 * 1000;
        (dir, state, at)
    }

    #[test]
    fn a_reminder_is_shown_once_and_can_be_put_off() {
        let (dir, state, at) = setup("once");
        let mut alarms = Alarms::open(&dir);
        let early = alarms.check(&state, at - 5000);
        assert!(early.fresh.is_empty() && early.wait == 5010);
        let due = alarms.check(&state, at + 20);
        assert_eq!((due.fresh.len(), due.fresh[0].body.as_str()), (1, "12월 30일 (수) 10:00"));
        assert!(alarms.check(&state, at + 60_000).fresh.is_empty());
        let id = due.fresh[0].id.clone();
        alarms.snooze(&id, 7, at);
        assert_eq!(alarms.pending().len(), 1);
        alarms.snooze(&id, 5, at);
        assert!(alarms.pending().is_empty());
        // Another start of the app, with everything remembered.
        let mut alarms = Alarms::open(&dir);
        assert!(alarms.check(&state, at + 299_000).fresh.is_empty());
        assert_eq!(alarms.check(&state, at + 300_000).fresh.len(), 1);
        alarms.acknowledge(Some(&id));
        assert!(Alarms::open(&dir).pending().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missed_reminders_are_caught_up_for_a_day() {
        let (dir, mut state, at) = setup("missed");
        let late = Alarms::open(&dir).check(&state, at + 3 * 3_600_000).fresh;
        assert!(late[0].body.contains("잠시 자리를 비운 동안"));
        assert!(Alarms::open(&dir.join("other")).check(&state, at + 25 * 3_600_000).fresh.is_empty());
        let mut alarms = Alarms::open(&dir);
        Arc::make_mut(&mut state.events[0]).completed_dates.push("2026-12-30".into());
        alarms.changed(&state);
        assert!(alarms.pending().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_broken_file_falls_back_to_its_backup() {
        let (dir, state, at) = setup("broken");
        let mut alarms = Alarms::open(&dir);
        alarms.check(&state, at + 10);
        alarms.acknowledge(None);
        std::fs::write(dir.join("notifications.json"), "{").unwrap();
        assert_eq!(Alarms::open(&dir).pending().len(), 1);
        std::fs::write(dir.join("notifications.json"), r#"{"sent":{"a@1":5},"unread":[],"legacyImported":true,"snoozed":null}"#).unwrap();
        assert_eq!(Alarms::open(&dir).ledger.sent.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

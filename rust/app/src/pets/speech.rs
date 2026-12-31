//! What the pets tell: reminders, today's schedule, praise, notices and everyday chatter.
use super::bubble::Role;
use super::motion::Pose;
use super::pet::Id;
use super::{utc_text, Pets};
use crate::focus;
use crate::host;
use crate::shell;
use petcalendar_core::alarms::Alarm;
use petcalendar_core::date::Moment;
use petcalendar_core::model::State;
use petcalendar_core::pets::{self as words, Summary};
use petcalendar_core::rules::{done, occurrences};
use petcalendar_core::zone::Zone;
use petcalendar_core::{AppError, Result};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// When a pet chats next, and what it said last.
struct Talk {
    next: i64,
    last: Option<usize>,
}

/// Days on which a pet already greeted.
#[derive(Default, Clone)]
struct Greeted {
    morning: String,
    night: String,
    holiday: String,
}

/// Praise for schedules finished just now.
#[derive(Default)]
struct Party {
    /// Still to be told; true when everything of today is done.
    waiting: Option<bool>,
    day: String,
    keys: HashSet<String>,
    /// Chosen once, so it does not change while it shows.
    line: String,
    snacks: i32,
    all: bool,
}

#[derive(Default)]
pub struct Speech {
    pub running: bool,
    alerts: Vec<Alarm>,
    current: Option<Alarm>,
    speaker: Option<Id>,
    turn: usize,
    summary: Option<Summary>,
    expires: i64,
    last: i64,
    /// Asked for by the user, until this time.
    asked: Option<i64>,
    /// When today's schedule is told next.
    next: i64,
    party: Party,
    /// Snacks earned but not mentioned yet.
    pub snacks: i32,
    notice_check: i64,
    talks: HashMap<Id, Talk>,
    talked: i64,
    greeted: HashMap<Id, Greeted>,
}

#[cfg(test)]
impl Speech {
    pub fn quiet_for_tests(&mut self) {
        self.notice_check = i64::MAX;
    }
    pub fn check_notices_for_tests(&mut self) {
        self.notice_check = 0;
    }
    pub fn next_chat(&self, id: Id) -> Option<i64> {
        self.talks.get(&id).map(|t| t.next)
    }
    pub fn told(&self) -> Option<&Summary> {
        self.summary.as_ref()
    }
}

/// Seconds between two chats, from talkative to quiet.
const PAUSES: [(i64, i64); 5] = [(60, 120), (180, 300), (300, 600), (600, 1800), (1800, 3600)];

fn local(utc: i64) -> Moment {
    Zone::local().from_utc(Moment(utc.div_euclid(1000)))
}
fn finished_today(state: &State, day: &str) -> HashSet<String> {
    occurrences(&state.events, day, day).into_iter().filter(|o| done(&o.event, &o.start_date)).map(|o| o.key).collect()
}

impl Pets {
    // ---- On and off ----
    pub(super) fn start_speech(&mut self) {
        self.speech.running = true;
        self.speech.talks.clear();
        self.reset_summary_clock();
        self.next_speech = 0.0;
    }
    pub(super) fn stop_speech(&mut self) {
        self.reset_chatter();
        self.clear_speech();
        let greeted = std::mem::take(&mut self.speech.greeted);
        self.speech = Speech { greeted, ..Speech::default() };
    }
    fn interval(&self) -> i64 {
        i64::from(self.prefs.summary_interval_minutes) * 60_000
    }
    fn reset_summary_clock(&mut self) {
        let now = self.utc();
        self.speech.last = now;
        self.speech.next = now + self.interval();
    }
    pub(super) fn speech_configured(&mut self) {
        self.reset_summary_clock();
        if !self.prefs.summary_enabled && self.speech.current.is_none() {
            self.clear_speech();
        }
    }
    pub(super) fn reset_chatter(&mut self) {
        self.bubbles.retain(|b| b.role != Role::Chatter);
        self.speech.talks.clear();
        self.speech.talked = 0;
    }
    /// After sleeping, so that nothing is caught up on.
    pub(super) fn resume_speech(&mut self) {
        if self.speech.running {
            self.reset_chatter();
            self.reset_summary_clock();
            self.talk();
        }
    }
    pub(super) fn personality_changed(&mut self, id: Id) {
        if self.pet(id).is_none_or(|p| p.silent()) {
            self.bubbles.retain(|b| b.role != Role::Chatter || b.owner != id);
            self.speech.talks.remove(&id);
            if self.speech.speaker == Some(id) {
                self.clear_speech();
            }
        } else if self.speech.talks.contains_key(&id) {
            let next = self.utc() + self.pause(id);
            self.speech.talks.entry(id).and_modify(|t| t.next = next);
        }
    }
    pub(super) fn speaker_left(&mut self, id: Id) {
        self.speech.talks.remove(&id);
        self.speech.greeted.remove(&id);
        if self.speech.speaker == Some(id) {
            self.speech.speaker = None;
        }
    }

    // ---- The one who speaks ----
    fn clear_speech(&mut self) {
        if let Some(pet) = self.speech.speaker.take().and_then(|id| self.pet_mut(id)) {
            pet.hold(false);
        }
        self.speech.summary = None;
        self.bubbles.retain(|b| b.role < Role::Schedule);
    }
    fn stay(&mut self, id: Id) {
        self.speech.speaker = Some(id);
        if let Some(pet) = self.pet_mut(id) {
            pet.hold(true);
        }
    }
    /// Who speaks now. Once speaking, a pet goes on through dragging, jumping and hiding for a while.
    fn choose_speaker(&mut self) -> Option<Id> {
        if let Some(pet) = self.speech.speaker.and_then(|id| self.pet(id)).filter(|p| !p.silent()) {
            return (!pet.hidden).then_some(pet.id);
        }
        if let Some(pet) = self.speech.speaker.take().and_then(|id| self.pet_mut(id)) {
            pet.hold(false);
        }
        let able = self.list.iter().filter(|p| !p.silent() && p.ready() && p.stands());
        let able: Vec<Id> = able.map(|p| p.id).filter(|id| !self.talks(*id)).collect();
        let id = *able.get(self.speech.turn % able.len().max(1))?;
        self.speech.turn += 1;
        self.stay(id);
        Some(id)
    }
    /// Lets a pet say something of its own instead of the schedule.
    pub(super) fn make_room(&mut self, id: Id) {
        if self.speech.speaker == Some(id) && self.speech.current.is_none() {
            self.clear_speech();
        }
    }
    fn tell(&mut self, id: Id) {
        let (Some(summary), Some(pet)) = (&self.speech.summary, self.pet(id)) else { return };
        let (text, has_event) = (summary.text(pet.m.kind.id), summary.event().is_some());
        self.say(id, Role::Schedule, &text, 0, has_event);
    }

    // ---- Asked for ----
    pub(super) fn preview(&mut self) -> Result<()> {
        let conflict = |words: &str| Err(AppError::new(409, words));
        if !self.speech.running {
            return conflict("데스크톱 펫을 먼저 켜 주세요.");
        }
        if !self.speech.alerts.is_empty() {
            return conflict("미확인 알림을 확인한 뒤 오늘 일정 안내를 들어 주세요.");
        }
        self.speech.asked = Some(self.utc() + 20_000);
        self.talk();
        Ok(())
    }
    pub(super) fn preview_by(&mut self, id: Id) {
        if self.speech.running && self.speech.alerts.is_empty() && self.pet(id).is_some_and(|p| !p.silent()) {
            self.clear_speech();
            self.stay(id);
            let _ = self.preview();
        }
    }
    pub(super) fn speaker_clicked(&mut self, id: Id) {
        if self.speech.speaker == Some(id) {
            self.next_summary();
        }
    }
    fn next_summary(&mut self) {
        let (None, Some(told), Some(id)) = (&self.speech.current, &self.speech.summary, self.speech.speaker) else { return };
        let now = self.utc();
        self.speech.summary = Some(words::summary(&self.state, local(now), told.event()));
        (self.speech.expires, self.speech.last) = (now + 20_000, now);
        self.tell(id);
    }
    /// The words of the bubble, or its first button, were clicked.
    pub(super) fn open_speech(&mut self) {
        match self.speech.current.clone() {
            Some(alarm) => host::run_soon(move || shell::open_alarm(&alarm)),
            None => self.next_summary(),
        }
    }
    pub(super) fn dismiss_speech(&mut self) {
        match &self.speech.current {
            Some(alarm) => {
                let id = alarm.id.clone();
                host::run_soon(move || shell::acknowledge(Some(&id)));
            }
            None => self.clear_speech(),
        }
    }
    pub(super) fn alarm_shown(&self) -> Option<String> {
        self.speech.current.as_ref().map(|a| a.id.clone())
    }

    // ---- Reminders ----
    pub(super) fn set_alerts(&mut self, mut alerts: Vec<Alarm>) {
        alerts.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        alerts.dedup_by(|a, b| a.id == b.id);
        if alerts == self.speech.alerts {
            return;
        }
        let had = !self.speech.alerts.is_empty();
        self.speech.alerts = alerts;
        let alerts = &self.speech.alerts;
        let gone = self.speech.current.as_ref().is_some_and(|c| alerts.iter().all(|a| a.id != c.id));
        let none = alerts.is_empty();
        if gone {
            self.speech.current = None;
            self.clear_speech();
        }
        if had && none {
            self.reset_summary_clock();
        }
        if self.speech.running {
            self.talk();
        }
    }

    // ---- Praise ----
    pub(super) fn celebrate(&mut self, all: bool, before: Option<&State>) {
        if !self.speech.running {
            return;
        }
        let day = local(self.utc()).date().key();
        let old = before.map(|b| finished_today(b, &day)).unwrap_or_default();
        let new = finished_today(&self.state, &day);
        let party = &mut self.speech.party;
        if party.waiting.is_none() || party.day != day {
            party.keys.clear();
        }
        party.keys.extend(new.into_iter().filter(|k| !old.contains(k)));
        (party.day, party.waiting) = (day, Some(all));
        self.talk();
    }
    fn celebrating(&self) -> bool {
        matches!(self.speech.summary, Some(Summary::Celebration(_)))
    }
    /// Keeps praise true: finished schedules may be opened again meanwhile.
    fn check_praise(&mut self, now: Moment) {
        if self.speech.party.waiting.is_none() && !self.celebrating() {
            return;
        }
        let day = now.date().key();
        let today = occurrences(&self.state.events, &day, &day);
        let party = &self.speech.party;
        let still = |k: &String| today.iter().any(|o| o.key == *k && done(&o.event, &o.start_date));
        if party.day != day || !party.keys.iter().any(still) {
            self.speech.party.waiting = None;
            self.speech.party.keys.clear();
            if self.celebrating() {
                self.clear_speech();
            }
            return;
        }
        let all = today.iter().all(|o| done(&o.event, &o.start_date));
        if self.speech.party.waiting.is_some() {
            self.speech.party.waiting = Some(all);
        }
        let changed = self.speech.party.all != all;
        if self.celebrating() && (changed || self.speech.snacks > 0) {
            self.speech.party.all = all;
            let words = self.praise(all, changed);
            self.speech.summary = Some(Summary::Celebration(words));
        }
    }
    fn praise(&mut self, all: bool, new: bool) -> String {
        if new || self.speech.party.line.is_empty() {
            let mut line = match self.speech.speaker {
                Some(id) => self.line(id, if all { "doneAll" } else { "done1" }),
                None => words::celebration(all).into(),
            };
            let days = if all { words::streak(&self.state, local(self.utc()).date()) } else { 0 };
            if days >= 2 {
                line.push_str(&format!("\n{days}일 연속 모두 해냈어요 🔥"));
            }
            self.speech.party.line = line;
        }
        self.speech.party.snacks += std::mem::take(&mut self.speech.snacks);
        let party = &self.speech.party;
        let earned =
            if party.snacks > 0 { format!("\n🍪 간식 +{} (펫 우클릭 → 간식 주기)", party.snacks) } else { String::new() };
        format!("{}{earned}", party.line)
    }

    // ---- Now and then ----
    /// Returns the milliseconds until the next look.
    pub(super) fn talk(&mut self) -> i64 {
        if !self.speech.running {
            return 1000;
        }
        let now = self.utc();
        let passed = if self.speech.last == 0 { 0 } else { (now - self.speech.last).clamp(0, 2000) };
        if now < self.speech.last {
            // The clock was set back.
            self.speech.next = now + self.interval();
        }
        self.speech.last = now;
        self.check_praise(local(now));
        if self.speech.alerts.is_empty() {
            self.tell_schedule(now, passed);
        } else {
            self.tell_alarm();
        }
        if self.prefs.chatter_enabled && !focus::active() {
            let busy = !self.speech.alerts.is_empty() || self.speech.summary.is_some() || self.speech.asked.is_some();
            self.chat(now, busy);
        }
        let quiet = self.bubbles.iter().all(|b| b.role == Role::Note || b.role == Role::Meeting);
        if quiet && self.speech.asked.is_none() && self.speech.alerts.is_empty() {
            1000
        } else {
            100
        }
    }

    fn tell_alarm(&mut self) {
        self.speech.asked = None;
        if self.speech.current.is_none() {
            self.clear_speech();
            self.speech.current = self.speech.alerts.first().cloned();
        }
        let (Some(alarm), Some(id)) = (self.speech.current.clone(), self.choose_speaker()) else { return };
        let kind = self.pet(id).map_or("cat", |p| p.m.kind.id);
        let text = words::alert(kind, &alarm.title, &alarm.body, alarm.event_id.is_empty());
        let count = self.speech.alerts.len();
        let new = !self.bubbles.iter().any(|b| b.owner == id && b.role == Role::Alarm && b.words == text);
        self.say(id, Role::Alarm, &text, count, !alarm.event_id.is_empty());
        if let Some(pet) = self.pet_mut(id).filter(|_| new) {
            pet.m.perform(Pose::Tap);
        }
    }

    fn tell_schedule(&mut self, now: i64, passed: i64) {
        if self.speech.current.take().is_some() {
            self.clear_speech();
            self.reset_summary_clock();
        }
        if self.speech.party.waiting.is_some() {
            if let Some(id) = self.choose_speaker() {
                let all = self.speech.party.waiting.take() == Some(true);
                self.speech.asked = None;
                // Another one finished while the bubble is up goes on with the same line.
                let going_on = self.celebrating();
                if !going_on {
                    self.speech.party.snacks = 0;
                }
                let new = !going_on || self.speech.party.all != all;
                let words = self.praise(all, new);
                self.speech.party.all = all;
                self.speech.summary = Some(Summary::Celebration(words));
                self.speech.expires = now + 8000;
                if let Some(pet) = self.pet_mut(id).filter(|p| !p.m.held && !p.m.sleeping) {
                    pet.m.jump();
                }
            }
        }
        let free = !focus::active();
        if self.speech.summary.is_none() && self.speech.asked.is_none() && now >= self.speech.notice_check && free {
            self.speech.notice_check = now + 20_000;
            self.give_notice(now);
        }
        if self.speech.asked.is_some_and(|until| now > until) {
            self.speech.asked = None;
        }
        let due = self.prefs.summary_enabled && free && now >= self.speech.next;
        if due {
            self.speech.next = now + self.interval();
        }
        if (self.speech.asked.is_some() || due && self.speech.summary.is_none()) && self.choose_speaker().is_some() {
            self.speech.asked = None;
            self.speech.summary = Some(words::summary(&self.state, local(now), None));
            self.speech.expires = now + 20_000;
        }
        if self.speech.summary.is_none() {
            return;
        }
        let read = self.bubbles.iter().any(|b| b.role == Role::Schedule && b.hovered());
        if read {
            self.speech.expires += passed;
        }
        match self.choose_speaker() {
            Some(id) if now < self.speech.expires => self.tell(id),
            _ => self.clear_speech(),
        }
    }

    /// Writes the diary in the evening, and tells about the day, the week and what is due tomorrow.
    fn give_notice(&mut self, utc: i64) {
        let now = local(utc);
        let day = now.date().key();
        let diary = format!("diary:{day}");
        let time = words::parse_clock(&self.prefs.diary_time).unwrap_or(17 * 60 + 50);
        let minutes = now.hour() * 60 + now.minute();
        if minutes >= time && !self.prefs.seen(&diary) {
            if let Some(id) = self.choose_speaker() {
                self.write_diary(id, &day);
                self.mark(diary);
                let words = "오늘 일기를 썼어요 📔\n캘린더에서 D를 누르면 볼 수 있어요";
                self.speech.summary = Some(Summary::Words(words.into()));
            }
        }
        if self.speech.summary.is_none() && self.prefs.summary_enabled {
            if let Some((key, words)) = words::notice(&self.state, now, |k| self.prefs.seen(k)) {
                if self.choose_speaker().is_some() {
                    self.mark(key);
                    self.speech.summary = Some(Summary::Words(words));
                }
            }
        }
        if self.speech.summary.is_some() {
            self.speech.expires = utc + 15_000;
            self.speech.next = utc + self.interval();
        }
    }

    // ---- Chatter ----
    fn pause(&mut self, id: Id) -> i64 {
        let mood = self.pet(id).map_or(1, |p| p.personality.clamp(1, 5)) as usize;
        let (from, to) = PAUSES[mood - 1];
        (from + self.random.below((to - from + 1) as usize) as i64) * 1000
    }
    fn chat(&mut self, now: i64, busy: bool) {
        // After sleeping, or with the clock set back, everyone starts over.
        if self.speech.talked != 0 && (now < self.speech.talked || now - self.speech.talked > 300_000) {
            self.reset_chatter();
        }
        self.speech.talked = now;
        self.bubbles.retain(|b| b.role != Role::Chatter || !busy && now < b.until);
        for id in self.ids() {
            let Some(pet) = self.pet(id).filter(|p| !p.silent()) else { continue };
            let able = !busy && pet.ready() && pet.stands();
            match self.speech.talks.get(&id) {
                Some(talk) if now < talk.next => continue,
                known => {
                    let last = known.and_then(|t| t.last);
                    let first = known.is_none();
                    let next = now + self.pause(id);
                    self.speech.talks.insert(id, Talk { next, last });
                    if first || !able {
                        continue;
                    }
                }
            }
            if let Some(line) = self.chat_line(id, local(now)) {
                self.bubbles.retain(|b| b.role != Role::Chatter || b.owner != id);
                self.say(id, Role::Chatter, &line, 0, false).until = now + 10_000;
            }
        }
    }
    fn chat_line(&mut self, id: Id, now: Moment) -> Option<String> {
        let (kind, level, sleeping) = self.pet(id).map(|p| (p.m.kind.id, p.level(), p.m.sleeping))?;
        let day = now.date().key();
        let greeted = self.speech.greeted.entry(id).or_default();
        if let Some(name) = crate::view::holiday_name(now.date()).filter(|_| greeted.holiday != day) {
            greeted.holiday = day;
            return Some(words::holiday_greeting(kind, name));
        }
        if (6..10).contains(&now.hour()) && greeted.morning != day {
            greeted.morning = day;
            return Some(self.line(id, "morning"));
        }
        if (now.hour() >= 23 || now.hour() < 5) && greeted.night != day {
            greeted.night = day;
            if let Some(pet) = self.pet_mut(id).filter(|_| !sleeping) {
                pet.m.nap();
            }
            return Some(words::night_greeting(kind).into());
        }
        let mut lines = self.voice.chatter(kind, level);
        let last = self.speech.talks.get(&id).and_then(|t| t.last);
        let mut pick = self.random.below(lines.len() - usize::from(last.is_some() && lines.len() > 1));
        if last.is_some_and(|l| pick >= l) && lines.len() > 1 {
            pick += 1;
        }
        self.speech.talks.entry(id).and_modify(|t| t.last = Some(pick));
        Some(lines.swap_remove(pick))
    }

    // ---- For tests ----
    pub(super) fn inspect_speech(&self) -> Value {
        let s = &self.speech;
        let bubble =
            |role: &dyn Fn(Role) -> bool, id: Option<Id>| self.bubbles.iter().find(|b| role(b.role) && id.is_none_or(|id| b.owner == id));
        let talks = s.talks.iter().filter_map(|(id, t)| {
            let own = bubble(&|r| r == Role::Chatter, Some(*id));
            Some(json!({"window": id, "species": self.pet(*id)?.m.kind.id, "nextUtc": utc_text(t.next),
                "expiresUtc": own.map(|b| utc_text(b.until)), "bubble": own.map(|b| b.inspect())}))
        });
        json!({"running": s.running, "summaryEnabled": self.prefs.summary_enabled, "chatterEnabled": self.prefs.chatter_enabled,
            "intervalMinutes": self.prefs.summary_interval_minutes, "nextUtc": s.running.then(|| utc_text(s.next)),
            "alarmId": self.alarm_shown(), "pending": s.alerts.len(), "chatter": talks.collect::<Vec<_>>(),
            "speakerWindow": s.speaker.unwrap_or(0),
            "bubble": bubble(&|r| r >= Role::Schedule, None).map(|b| b.inspect())})
    }
}

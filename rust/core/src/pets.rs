//! What the pets remember and say: pets.json, pet-diary.json, affinity and all their lines.
//! The files are shared with 4.x.
use crate::calendar;
use crate::date::{Day, Moment};
use crate::model::{Occurrence, State};
use crate::rules::{self, done, occurrences};
use crate::store::{to_json, write_atomic};
use crate::{AppError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// Kinds of pets: id and name.
pub const SPECIES: [(&str, &str); 7] = [
    ("cat", "고양이"),
    ("dog", "포메라니안"),
    ("redPanda", "레서판다"),
    ("capybara", "카피바라"),
    ("squirrel", "다람쥐"),
    ("alpaca", "알파카"),
    ("elephant", "코끼리"),
];
/// A pet with this personality never talks.
pub const SILENT: i32 = 6;
pub const MOST_PETS: usize = 256;

pub fn species_name(id: &str) -> Option<&'static str> {
    SPECIES.iter().find(|s| s.0 == id).map(|s| s.1)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Record {
    pub species: String,
    pub palette: String,
    pub name: String,
    /// When it last had a snack (ISO, UTC); empty for never.
    pub fed_at: String,
    /// 1 to 5 from talkative to quiet, 6 for silent.
    pub personality: i32,
    pub affinity: i32,
}

impl Default for Record {
    fn default() -> Self {
        Record { species: "cat".into(), palette: "치즈".into(), name: String::new(), fed_at: String::new(), personality: 0, affinity: 0 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub enabled: bool,
    pub allow_empty: bool,
    pub summary_enabled: bool,
    pub chatter_enabled: bool,
    pub summary_interval_minutes: i32,
    #[serde(deserialize_with = "or_default")]
    pub pets: Vec<Record>,
    /// One-time notices already shown.
    #[serde(deserialize_with = "or_default")]
    pub notices: Vec<String>,
    pub bed_enabled: bool,
    pub toy_enabled: bool,
    /// The toy was switched off once, when 3.4 made that the default.
    pub toy_default_off: bool,
    pub bed_fraction: f64,
    #[serde(deserialize_with = "or_default")]
    pub diary_time: String,
    pub snacks: i32,
    #[serde(deserialize_with = "or_default")]
    pub title: String,
    #[serde(deserialize_with = "or_default")]
    pub last_seen: String,
    /// Finished schedules and tasks already rewarded.
    #[serde(deserialize_with = "or_default")]
    pub credited: Vec<String>,
}

/// Takes `null` for an empty value, as 4.x does.
fn or_default<'de, D: serde::Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> std::result::Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

impl Default for Preferences {
    fn default() -> Self {
        Preferences {
            enabled: false,
            allow_empty: false,
            summary_enabled: true,
            chatter_enabled: true,
            summary_interval_minutes: 3,
            pets: Vec::new(),
            notices: Vec::new(),
            bed_enabled: true,
            toy_enabled: false,
            toy_default_off: false,
            bed_fraction: 0.82,
            diary_time: "17:50".into(),
            snacks: 0,
            title: "집사".into(),
            last_seen: String::new(),
            credited: Vec::new(),
        }
    }
}

/// Adds to a list that keeps only its newest entries.
fn keep_last(list: &mut Vec<String>, more: impl IntoIterator<Item = String>, most: usize) {
    list.extend(more);
    list.drain(..list.len().saturating_sub(most));
}

impl Preferences {
    /// Reads pets.json. An error means the file is there but cannot be read.
    pub fn read(path: &Path) -> Result<Option<Preferences>> {
        if !path.exists() {
            return Ok(None);
        }
        let bad = |e: String| AppError::new(500, format!("펫 설정을 읽지 못했습니다. {e}"));
        let text = std::fs::read_to_string(path).map_err(|e| bad(e.to_string()))?;
        let raw: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| bad(e.to_string()))?;
        let mut p: Preferences = serde_json::from_value(raw.clone()).map_err(|e| bad(e.to_string()))?;
        if raw.get("enabled").is_none() && !p.pets.is_empty() {
            p.enabled = true;
        }
        p.tidy();
        Ok(Some(p))
    }

    fn tidy(&mut self) {
        if !(1..=1440).contains(&self.summary_interval_minutes) {
            self.summary_interval_minutes = 3;
        }
        if !self.toy_default_off {
            (self.toy_enabled, self.toy_default_off) = (false, true);
        }
        if parse_clock(&self.diary_time).is_none() {
            self.diary_time = "17:50".into();
        }
        if self.title.trim().is_empty() {
            self.title = "집사".into();
        }
        self.pets.retain(|p| species_name(&p.species).is_some());
        self.pets.truncate(MOST_PETS);
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        write_atomic(path, &to_json(self), None).map_err(|e| AppError::new(500, format!("펫 설정을 저장하지 못했습니다. {e}")))
    }

    /// Checks the pets of a backup. `known` tells whether a kind has a color of that name.
    pub fn from_backup(value: &Value, known: impl Fn(&str, &str) -> bool) -> Result<Preferences> {
        let bad = || AppError::new(400, "펫 백업 설정을 확인해 주세요.");
        let mut p: Preferences = serde_json::from_value(value.clone()).map_err(|_| bad())?;
        if p.pets.len() > MOST_PETS || !(1..=1440).contains(&p.summary_interval_minutes) {
            return Err(bad());
        }
        let fine = |r: &Record| {
            species_name(&r.species).is_some()
                && r.name == clean_name(&r.name)
                && (0..=SILENT).contains(&r.personality)
                && known(&r.species, &r.palette)
        };
        if !p.pets.iter().all(fine) {
            return Err(AppError::new(400, "펫 종류, 색상, 성격 또는 이름을 확인해 주세요."));
        }
        p.tidy();
        Ok(p)
    }

    pub fn seen(&self, notice: &str) -> bool {
        self.notices.iter().any(|n| n == notice)
    }
    pub fn mark(&mut self, notice: String) {
        keep_last(&mut self.notices, [notice], 60);
    }

    /// One snack for every schedule date and task finished between two states, each only once.
    /// Returns how many were earned.
    pub fn credit(&mut self, before: &State, after: &State) -> i32 {
        let mut keys = Vec::new();
        let old: HashMap<&str, _> = before.events.iter().map(|e| (e.id.as_str(), e)).collect();
        for e in &after.events {
            let known = old.get(e.id.as_str());
            if known.is_some_and(|k| Arc::ptr_eq(k, e)) {
                continue;
            }
            let new = e.completed_dates.iter().filter(|d| !known.is_some_and(|k| k.completed_dates.contains(d)));
            keys.extend(new.map(|d| format!("e:{}:{d}", e.id)));
        }
        for t in after.tasks.iter().filter(|t| t.done) {
            if !before.tasks.iter().any(|o| o.id == t.id && o.done) {
                keys.push(format!("t:{}", t.id));
            }
        }
        keys.retain(|k| !self.credited.contains(k));
        let earned = keys.len() as i32;
        keep_last(&mut self.credited, keys, 500);
        self.snacks = (self.snacks + earned).min(999);
        earned
    }
}

/// Minutes of the day for `HH:mm`.
pub fn parse_clock(text: &str) -> Option<i64> {
    crate::date::parse_time(text)
}

pub fn clean_name(name: &str) -> String {
    rules::cut(name.trim(), 24).chars().filter(|c| !c.is_control()).collect()
}

/// A name the user typed: at most 24 characters on one line.
pub fn check_name(name: &str) -> Result<String> {
    if rules::units(name.trim()) > 24 || name.chars().any(char::is_control) {
        return Err(AppError::new(400, "이름은 줄바꿈 없이 최대 24자로 입력해 주세요."));
    }
    Ok(name.trim().to_owned())
}

pub fn check_title(title: &str) -> Result<String> {
    let title = title.trim();
    if !(1..=8).contains(&rules::units(title)) || title.chars().any(|c| c.is_control() || matches!(c, '{' | '}')) {
        return Err(AppError::new(400, "호칭은 1~8자로 적어 주세요."));
    }
    Ok(title.to_owned())
}

// ---- Affinity ----
/// Points needed for level 1 to 5.
const LEVELS: [i32; 5] = [0, 40, 150, 400, 900];

pub fn level(points: i32) -> usize {
    LEVELS.iter().rposition(|l| points >= *l).unwrap_or(0) + 1
}
pub fn level_name(level: usize) -> &'static str {
    ["낯가림", "친해지는 중", "친구", "단짝", "가족"][level.clamp(1, 5) - 1]
}
/// Progress within the level; 100 at the top one.
pub fn percent(points: i32) -> i32 {
    let level = level(points);
    if level == 5 {
        return 100;
    }
    (points - LEVELS[level - 1]) * 100 / (LEVELS[level] - LEVELS[level - 1])
}
pub fn hearts(level: usize) -> &'static str {
    match level {
        5.. => " 💖",
        4 => " 💚",
        _ => " 🌟",
    }
}

// ---- Lines ----
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lines {
    lines: HashMap<String, Vec<String>>,
    level_ups: HashMap<String, String>,
    unlocks: HashMap<String, Vec<String>>,
    voices: HashMap<String, Vec<String>>,
    chatter: HashMap<String, Vec<String>>,
}

fn data() -> &'static Lines {
    static LINES: OnceLock<Lines> = OnceLock::new();
    LINES.get_or_init(|| serde_json::from_str(include_str!("pet-lines.json")).expect("the lines are valid JSON"))
}

/// Picks lines, not the same one twice in a row, and fills in what the pets call the user.
#[derive(Default)]
pub struct Voice {
    pub title: String,
    last: HashMap<String, usize>,
}

/// Whether a word ends in a consonant, which decides the particle after it.
fn closed(word: &str) -> bool {
    word.chars().last().is_some_and(|c| ('가'..='힣').contains(&c) && (c as u32 - '가' as u32) % 28 != 0)
}

impl Voice {
    /// `random` gives a number below its argument.
    pub fn say(&mut self, species: &str, level: usize, situation: &str, random: &mut dyn FnMut(usize) -> usize) -> String {
        let tier = if level >= 5 { 2 } else { usize::from(level >= 3) };
        let key = format!("{species}|{tier}|{situation}");
        let lines = &data().lines;
        let Some(options) = lines.get(&key).or_else(|| lines.get(&format!("cat|{tier}|{situation}"))) else { return String::new() };
        let mut pick = random(options.len());
        if options.len() > 1 && self.last.get(&key) == Some(&pick) {
            pick = (pick + 1) % options.len();
        }
        self.last.insert(key, pick);
        self.fill(&options[pick])
    }

    pub fn level_up(&self, species: &str, level: usize) -> String {
        data().level_ups.get(&format!("{species}|{level}")).map(|l| self.fill(l)).unwrap_or_default()
    }
    pub fn full(&self, species: &str) -> String {
        let line = data().level_ups.get(&format!("{species}|full"));
        line.map_or_else(|| "아까 먹어서 배불러요. 조금 이따가요 💤".into(), |l| self.fill(l))
    }

    /// Everyday lines, with those a level has unlocked.
    pub fn chatter(&self, species: &str, level: usize) -> Vec<String> {
        let mut all = data().chatter.get(species).cloned().unwrap_or_default();
        for l in 2..=level {
            all.extend(data().unlocks.get(&format!("{species}|{l}")).into_iter().flatten().map(|t| self.fill(t)));
        }
        all
    }

    /// Replaces `{호칭}` and fits the particle right after it.
    pub fn fill(&self, text: &str) -> String {
        let title = if self.title.trim().is_empty() { "집사" } else { self.title.trim() };
        let mut parts = text.split("{호칭}");
        let mut out = parts.next().unwrap_or("").to_owned();
        for rest in parts {
            out.push_str(title);
            let particles = [("이랑", "이랑", "랑"), ("이야", "이야", "야"), ("이", "이", "가"), ("은", "은", "는"), ("다", "이다", "다")];
            match particles.iter().find(|p| rest.starts_with(p.0)) {
                Some((written, after_closed, after_open)) => {
                    out.push_str(if closed(title) { after_closed } else { after_open });
                    out.push_str(&rest[written.len()..]);
                }
                None => out.push_str(rest),
            }
        }
        out
    }
}

/// How a pet calls another by name: `초코야`, `별아`, `Max,`.
pub fn call(name: &str) -> String {
    match name.chars().last() {
        Some(c) if ('가'..='힣').contains(&c) => format!("{name}{}", if closed(name) { "아" } else { "야" }),
        _ => format!("{name},"),
    }
}

pub fn celebration(all: bool) -> &'static str {
    if all {
        "오늘 일정 전부 끝! 정말 수고했어요! 🎉"
    } else {
        "하나 해냈어요! 차근차근 잘하고 있어요! 🎉"
    }
}
pub fn night_greeting(species: &str) -> &'static str {
    match species {
        "cat" => "집사 아직 안 자냥? 나는 조금 졸리다냥 💤",
        "dog" => "늦었네요. 잠깐 쉬어도 좋아요, 멍! 💤",
        _ => "밤이 깊었네요. 쉬엄쉬엄 해요 💤",
    }
}
pub fn holiday_greeting(species: &str, name: &str) -> String {
    match species {
        "cat" => format!("오늘은 {name}이다냥! 즐거운 하루 보내라냥 🎉"),
        "dog" => format!("오늘은 {name}이에요! 즐거운 하루 보내요, 멍! 🎉"),
        _ => format!("오늘은 {name}이에요! 즐거운 하루 보내세요 🎉"),
    }
}

/// What a pet says for an alarm. `test` is the one from the settings.
pub fn alert(species: &str, title: &str, body: &str, test: bool) -> String {
    match data().voices.get(species) {
        Some(lines) if test => lines[8].clone(),
        Some(lines) => format!("{}\n{body}", lines[7].replace("{0}", title)),
        None => format!("{title}\n{body}"),
    }
}

// ---- Today's schedule ----
#[derive(Debug, Clone, PartialEq)]
pub enum Summary {
    /// Nothing today.
    Empty,
    Done,
    /// A schedule still to be done, and how many there are.
    Event {
        kind: When,
        title: String,
        time: String,
        left: usize,
        id: String,
        start: String,
    },
    /// Words of its own.
    Words(String),
    Celebration(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    Now,
    Next,
    AllDay,
    Past,
}

fn shorten(text: &str, max: usize) -> String {
    if rules::units(text) > max {
        format!("{}…", rules::cut(text, max - 1))
    } else {
        text.to_owned()
    }
}

fn time_of(day: &str, time: &str) -> i64 {
    rules::date(day).at(0, crate::date::parse_time(time).unwrap_or(0)).0
}
fn starts(o: &Occurrence) -> i64 {
    time_of(&o.start_date, &o.event.start_time)
}
fn ends(o: &Occurrence) -> i64 {
    if !o.event.end_time.is_empty() {
        time_of(&o.end_date, &o.event.end_time)
    } else if o.end_date != o.start_date {
        rules::date(&o.end_date).add(1).at(0, 0).0
    } else {
        starts(o)
    }
}

/// What to say about today; `after` is the schedule told last, to go on to the next one.
pub fn summary(state: &State, now: Moment, after: Option<(&str, &str)>) -> Summary {
    let today = now.date().key();
    let all = occurrences(&state.events, &today, &today);
    let left: Vec<&Occurrence> = all.iter().filter(|o| !done(&o.event, &o.start_date)).collect();
    if all.is_empty() {
        return Summary::Empty;
    }
    if left.is_empty() {
        return Summary::Done;
    }
    let timed = || left.iter().copied().filter(|o| !o.event.start_time.is_empty());
    let current = timed().filter(|o| starts(o) <= now.0 && ends(o) > now.0).min_by_key(|o| starts(o));
    let next = timed().filter(|o| starts(o) >= now.0).min_by_key(|o| starts(o));
    let day = left.iter().copied().find(|o| o.event.start_time.is_empty());
    let mut chosen = current.or(next).or(day).unwrap_or(left[0]);
    if let Some((id, start)) = after {
        let mut order = left.clone();
        order.sort_by_key(|o| (o.event.start_time.is_empty(), &o.start_date, &o.event.start_time, &o.event.id));
        if let Some(at) = order.iter().position(|o| o.event.id == id && o.start_date == start) {
            chosen = order[(at + 1) % order.len()];
        }
    }
    let kind = match chosen.event.start_time.is_empty() {
        true => When::AllDay,
        false if starts(chosen) <= now.0 && ends(chosen) > now.0 => When::Now,
        false if starts(chosen) >= now.0 => When::Next,
        false => When::Past,
    };
    Summary::Event {
        kind,
        title: shorten(&chosen.event.title, 90),
        time: chosen.event.start_time.clone(),
        left: left.len(),
        id: chosen.event.id.clone(),
        start: chosen.start_date.clone(),
    }
}

impl Summary {
    pub fn text(&self, species: &str) -> String {
        let lines = data().voices.get(species).unwrap_or_else(|| &data().voices["cat"]);
        match self {
            Summary::Empty => lines[0].clone(),
            Summary::Done => lines[1].clone(),
            Summary::Words(words) | Summary::Celebration(words) => words.clone(),
            Summary::Event { kind, title, time, left, .. } => {
                let detail = &lines[3 + *kind as usize];
                // The title goes in last, so braces in it stay as they are.
                format!("{}\n{}", lines[2].replace("{0}", &left.to_string()), detail.replace("{1}", time).replace("{0}", title))
            }
        }
    }
    pub fn event(&self) -> Option<(&str, &str)> {
        if let Summary::Event { id, start, .. } = self {
            Some((id, start))
        } else {
            None
        }
    }
}

/// Schedules of today finished between two states: some, or with the last one all of them.
pub fn finished(before: &State, after: &State, today: &str) -> Option<bool> {
    let old = occurrences(&before.events, today, today);
    let now = occurrences(&after.events, today, today);
    let is_done = |o: &Occurrence| done(&o.event, &o.start_date);
    let was_open = |o: &Occurrence| old.iter().any(|x| x.event.id == o.event.id && x.start_date == o.start_date && !is_done(x));
    now.iter().any(|o| is_done(o) && was_open(o)).then(|| now.iter().all(is_done))
}

/// Days in a row until today whose schedules were all finished. Days without any are skipped.
pub fn streak(state: &State, today: Day) -> i32 {
    let mut streak = 0;
    for back in 0..120 {
        let day = today.add(-back).key();
        let list = occurrences(&state.events, &day, &day);
        if list.is_empty() {
            continue;
        }
        if list.iter().all(|o| done(&o.event, &o.start_date)) {
            streak += 1;
        } else if back > 0 {
            break;
        }
    }
    streak
}

/// The next notice that is shown once: its key and words.
pub fn notice(state: &State, now: Moment, seen: impl Fn(&str) -> bool) -> Option<(String, String)> {
    let (day, hour) = (now.date(), now.hour());
    let today = day.key();
    let key = format!("week:{today}");
    if day.weekday() == 0 && hour >= 18 && !seen(&key) {
        return Some((key, weekly(state, day)));
    }
    if hour >= 9 {
        let tomorrow = day.add(1).key();
        for o in occurrences(&state.events, &tomorrow, &tomorrow) {
            let key = format!("eve:{}:{}", o.event.id, o.start_date);
            let due = o.start_date == tomorrow && o.event.category == "deadline" && !done(&o.event, &o.start_date);
            if due && !seen(&key) {
                let time = if o.event.start_time.is_empty() { String::new() } else { format!(" ({})", o.event.start_time) };
                let title = shorten(&o.event.title, 40);
                return Some((key, format!("내일 마감이에요! ‘{title}’{time} 📌\n오늘 조금 미리 챙겨둘까요?")));
            }
        }
    }
    let key = format!("morning:{today}");
    ((5..12).contains(&hour) && !seen(&key)).then(|| (key, morning(state, &today)))
}

fn morning(state: &State, today: &str) -> String {
    let all = occurrences(&state.events, today, today);
    if all.is_empty() {
        return "좋은 아침! 오늘은 일정이 없어요.\n여유롭게 보내요 ☕".into();
    }
    let deadlines = all.iter().filter(|o| o.event.category == "deadline").count();
    let first = all.iter().filter(|o| !o.event.start_time.is_empty()).min_by_key(|o| &o.event.start_time);
    let more = if deadlines > 0 { format!(", 그중 마감 {deadlines}개!") } else { "!".into() };
    let rest = first.map_or("하나씩 같이 해봐요 ☀️".into(), |o| {
        format!("첫 일정은 {} ‘{}’예요 ☀️", o.event.start_time, shorten(&o.event.title, 40))
    });
    format!("좋은 아침! 오늘은 일정 {}개{more}\n{rest}", all.len())
}

fn weekly(state: &State, today: Day) -> String {
    let from = today.add(-6).key();
    let mut week = occurrences(&state.events, &from, &today.key());
    week.retain(|o| o.start_date >= from);
    if week.is_empty() {
        return "이번 주는 등록된 일정이 없었어요.\n다음 주도 함께해요! 🌱".into();
    }
    let finished = week.iter().filter(|o| done(&o.event, &o.start_date)).count();
    let all = finished == week.len();
    let head = format!("이번 주 정리! 일정 {}개 중 {finished}개 완료 {}", week.len(), if all { "🎉" } else { "👏" });
    match streak(state, today) {
        days @ 2.. => format!("{head}\n{days}일 연속 모두 해냈어요 🔥"),
        _ if !all => format!("{head}\n다음 주도 차근차근 해봐요!"),
        _ => head,
    }
}

// ---- Diary ----
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Diary {
    pub date: String,
    pub pet: String,
    pub species: String,
    pub text: String,
}

/// Days kept.
const DIARY_DAYS: usize = 400;

pub struct DiaryBook {
    path: PathBuf,
    /// Newest first.
    pub entries: Vec<Diary>,
}

/// A pet's day in numbers.
#[derive(Debug, Clone, Copy, Default)]
pub struct Stats {
    pub steps: i64,
    pub meets: i32,
    pub slept: bool,
    pub level_up: usize,
}

fn thousands(n: i64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl DiaryBook {
    /// An unreadable diary is kept under another name; the second value says so.
    pub fn open(dir: &Path) -> (DiaryBook, bool) {
        let path = dir.join("pet-diary.json");
        let read = std::fs::read_to_string(&path).ok().map(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')));
        let broken = matches!(read, Some(Err(_)));
        if broken {
            crate::store::preserve(&path);
        }
        let mut entries: Vec<Diary> = read.and_then(|r| r.ok()).unwrap_or_default();
        entries.sort_by(|a, b| b.date.cmp(&a.date));
        (DiaryBook { path, entries }, broken)
    }

    pub fn from_backup(value: &Value) -> Result<Vec<Diary>> {
        let list: Option<Vec<Diary>> =
            serde_json::from_value(value.clone()).map_err(|_| AppError::new(400, "백업의 펫 일기를 확인해 주세요."))?;
        let mut list = list.unwrap_or_default();
        list.retain(|e| rules::is_date(&e.date));
        if list.len() > 2000 {
            return Err(AppError::new(400, "백업의 펫 일기가 너무 커요."));
        }
        Ok(list)
    }

    pub fn replace(&mut self, mut entries: Vec<Diary>) -> Result<()> {
        entries.sort_by(|a, b| b.date.cmp(&a.date));
        entries.truncate(DIARY_DAYS);
        write_atomic(&self.path, &to_json(&entries), None)
            .map_err(|e| AppError::new(500, format!("펫 일기를 저장하지 못했습니다. {e}")))?;
        self.entries = entries;
        Ok(())
    }

    /// Writes a pet's entry for a day in place of an earlier one.
    pub fn write(&mut self, state: &State, date: &str, species: &str, name: &str, stats: Stats, end: &str) -> Result<()> {
        let entry =
            Diary { date: date.into(), pet: name.into(), species: species.into(), text: day_text(state, date, species, stats, end) };
        let mut entries = self.entries.clone();
        entries.retain(|e| e.date != date || e.pet != name);
        entries.insert(0, entry);
        self.replace(entries)
    }
}

fn day_text(state: &State, date: &str, species: &str, stats: Stats, end: &str) -> String {
    let s = match species {
        "cat" => "냥",
        "dog" => "멍",
        _ => "",
    };
    let day = occurrences(&state.events, date, date);
    let finished: Vec<_> = day.iter().filter(|o| done(&o.event, &o.start_date)).collect();
    let mut lines = vec![if day.is_empty() {
        format!("오늘 집사는 일정 없이 느긋한 하루를 보냈다{s}.")
    } else if finished.is_empty() {
        format!("오늘 일정이 {}개 있었는데 아직 못 끝냈다{s}. 내일은 같이 해보자{s}!", day.len())
    } else {
        let names: Vec<String> = finished.iter().take(2).map(|o| format!("‘{}’", shorten(o.event.title.trim(), 18))).collect();
        let more = if finished.len() > 2 { " 등 " } else { " " };
        let all = if finished.len() == day.len() { format!(" 전부 해냈다{s} 🎉") } else { String::new() };
        format!("집사가 {}{more}일정 {}개를 끝냈다{s}!{all}", names.join(", "), finished.len())
    }];
    let walked =
        if stats.steps > 0 { format!("{}걸음 산책하고", thousands(stats.steps)) } else { "오늘 거의 안 움직이고".into() };
    let friends = if stats.meets > 0 { format!("친구랑 {}번 인사했다{s}.", stats.meets) } else { format!("낮잠을 잤다{s}.") };
    lines.push(format!("나는 {walked} {friends}"));
    if stats.slept {
        lines.push(format!("침대에서 푹 잤다{s} 💤"));
    }
    if stats.level_up > 0 {
        lines.push(format!("오늘부터 우리는 ‘{}’ 사이다{s}! 💕", level_name(stats.level_up)));
    }
    lines.push(end.to_owned());
    lines.join("\n")
}

/// The name shown for a pet: its own, or its color and kind.
pub fn display_name(name: &str, palette: &str, species: &str) -> String {
    if name.trim().is_empty() {
        format!("{palette} {}", species_name(species).unwrap_or(""))
    } else {
        name.to_owned()
    }
}

/// `12월 30일 (수) 14:00` for the head of an alarm, `오전 9시 · 종일 일정` for an all-day schedule.
pub fn alarm_body(o: &Occurrence) -> String {
    if o.event.start_time.is_empty() {
        "오전 9시 · 종일 일정".into()
    } else {
        format!("{} {}", calendar::format_day(rules::date(&o.start_date)), o.event.start_time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Event, Task};

    fn event(id: &str, date: &str, time: &str) -> Event {
        Event {
            id: id.into(),
            title: format!("일정 {id}"),
            start_date: date.into(),
            end_date: date.into(),
            start_time: time.into(),
            category: "work".into(),
            repeat: "none".into(),
            ..Event::default()
        }
    }
    fn state(events: Vec<Event>) -> State {
        State { events: events.into_iter().map(Arc::new).collect(), ..State::default() }
    }

    #[test]
    fn levels_match_4x() {
        assert_eq!([0, 39, 40, 149, 150, 400, 899, 900].map(level), [1, 1, 2, 2, 3, 4, 4, 5]);
        assert_eq!([0, 20, 95, 900].map(percent), [0, 50, 50, 100]);
    }

    #[test]
    fn particles_follow_the_title() {
        let voice = |title: &str| Voice { title: title.into(), ..Voice::default() };
        let line = "{호칭}이 {호칭}이랑 {호칭}은 {호칭}이야 {호칭}다 {호칭}!";
        assert_eq!(voice("집사").fill(line), "집사가 집사랑 집사는 집사야 집사다 집사!");
        assert_eq!(voice("주인님").fill(line), "주인님이 주인님이랑 주인님은 주인님이야 주인님이다 주인님!");
        assert_eq!([call("초코"), call("별"), call("Max")], ["초코야", "별아", "Max,"]);
    }

    #[test]
    fn every_kind_has_all_its_lines() {
        let mut voice = Voice::default();
        for (id, _) in SPECIES {
            for level in 1..=5 {
                for situation in ["morning", "done1", "doneAll", "pet", "toy", "longtime", "diaryEnd", "snack"] {
                    let first = voice.say(id, level, situation, &mut |_| 0);
                    let second = voice.say(id, level, situation, &mut |_| 0);
                    assert!(!first.is_empty() && first != second && !first.contains('{'), "{id} {level} {situation}");
                }
                assert!(level == 1 || !voice.level_up(id, level).is_empty(), "{id} {level}");
            }
            assert!(voice.chatter(id, 5).len() > voice.chatter(id, 1).len() && voice.chatter(id, 1).len() == 20);
            assert_eq!(data().voices[id].len(), 9);
        }
    }

    #[test]
    fn the_summary_goes_through_the_day() {
        let day = "2026-12-30";
        let mut past = event("a", day, "09:00");
        past.end_time = "10:00".into();
        let s = state(vec![past, event("b", day, "15:00"), event("c", day, "")]);
        let at = |h| rules::date(day).at(h, 0);
        let kind = |x: &Summary| if let Summary::Event { kind, id, left, .. } = x { (*kind, id.clone(), *left) } else { panic!() };
        assert_eq!(kind(&summary(&s, at(9), None)), (When::Now, "a".into(), 3));
        assert_eq!(kind(&summary(&s, at(11), None)), (When::Next, "b".into(), 3));
        assert_eq!(kind(&summary(&s, at(20), None)), (When::AllDay, "c".into(), 3));
        assert_eq!(kind(&summary(&s, at(11), Some(("c", day)))).0, When::Past);
        assert_eq!(summary(&state(vec![]), at(9), None), Summary::Empty);
        assert_eq!(summary(&s, at(11), None).text("cat"), "오늘 할 일이 3개 남았다냥! 🐾\n다음은 15:00 ‘일정 b’이다냥. 잊지 말라냥!");
    }

    #[test]
    fn finishing_is_rewarded_once() {
        let day = "2026-12-30";
        let open = state(vec![event("a", day, ""), event("b", day, "")]);
        let mut one = open.clone();
        Arc::make_mut(&mut one.events[0]).completed_dates.push(day.into());
        one.tasks.push(Task { id: "t".into(), done: true, ..Task::default() });
        let mut both = one.clone();
        Arc::make_mut(&mut both.events[1]).completed_dates.push(day.into());
        assert_eq!([finished(&open, &one, day), finished(&one, &both, day), finished(&both, &one, day)], [Some(false), Some(true), None]);
        let mut p = Preferences::default();
        assert_eq!((p.credit(&open, &one), p.credit(&open, &one), p.credit(&one, &both), p.snacks), (2, 0, 1, 3));
        assert_eq!(streak(&both, rules::date(day)), 1);
    }

    #[test]
    fn notices_come_once_and_at_their_time() {
        let mut deadline = event("d", "2026-12-31", "18:00");
        deadline.category = "deadline".into();
        let s = state(vec![deadline]);
        let at = |h| rules::date("2026-12-30").at(h, 0);
        assert!(notice(&s, at(8), |_| false).unwrap().0.starts_with("morning:"));
        let (key, words) = notice(&s, at(9), |_| false).unwrap();
        assert!(key == "eve:d:2026-12-31" && words.contains("(18:00)"));
        assert_eq!(notice(&s, at(13), |k| k == key), None);
        assert!(notice(&s, rules::date("2027-01-03").at(18, 0), |_| false).unwrap().1.contains("일정 1개 중 0개"));
    }

    #[test]
    fn files_of_4x_are_read() {
        let dir = std::env::temp_dir().join(format!("petcalendar-pets-{}", crate::store::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("pets.json");
        assert_eq!(Preferences::read(&file).unwrap(), None);
        std::fs::write(
            &file,
            r#"{"pets":[{"species":"dog","palette":"크림","name":"초코"},{"species":"dragon"}],"title":null,"toyEnabled":true}"#,
        )
        .unwrap();
        let p = Preferences::read(&file).unwrap().unwrap();
        assert!(p.enabled && !p.toy_enabled && p.pets.len() == 1 && p.title == "집사");
        p.save(&file).unwrap();
        assert_eq!(Preferences::read(&file).unwrap().unwrap(), p);
        assert!(std::fs::read_to_string(&file).unwrap().contains("\"summaryIntervalMinutes\":3"));

        let (mut book, _) = DiaryBook::open(&dir);
        let stats = Stats { steps: 1234, meets: 2, slept: true, level_up: 3 };
        for _ in 0..2 {
            book.write(&state(vec![]), "2026-12-30", "cat", "치즈", stats, "끝이다냥").unwrap();
        }
        let (book, broken) = DiaryBook::open(&dir);
        assert!(!broken && book.entries.len() == 1 && book.entries[0].text.contains("1,234걸음 산책하고 친구랑 2번 인사했다냥."));
        std::fs::write(dir.join("pet-diary.json"), "[").unwrap();
        assert!(DiaryBook::open(&dir).1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

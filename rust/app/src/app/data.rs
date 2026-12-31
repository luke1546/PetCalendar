//! Backups and exchanging schedules with other calendars.
use super::{App, TIMER_BACKUP};
use crate::settings::parse_iso;
use crate::toast::Tone;
use crate::{files, host, shell};
use petcalendar_core::model::State;
use petcalendar_core::store::write_bytes;
use petcalendar_core::zone::{self, epoch_ms, iso_utc, now_local, now_utc};
use petcalendar_core::{calendar, ics, rules, AppError, Result};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;

const JSON: files::Kinds = &[("JSON 파일 (*.json)", "*.json")];
const ICS: files::Kinds = &[("iCalendar 파일 (*.ics)", "*.ics"), ("모든 파일 (*.*)", "*.*")];
const PREFIX: &str = "펫캘린더-자동백업-";
const KEPT: usize = 10;

#[derive(Default)]
pub struct AutoBackup {
    running: bool,
    /// Asked for while one was running, and whether by hand.
    again: Option<bool>,
    /// Told only once.
    error: String,
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).expect("a JSON value always serializes")
}

/// Writes a backup and removes all but the newest.
fn write_backup(folder: &Path, name: &str, text: &str) -> Result<()> {
    let problem = |e: std::io::Error| AppError::new(500, e.to_string());
    std::fs::create_dir_all(folder).map_err(problem)?;
    let temp = folder.join(format!("{name}.tmp"));
    std::fs::write(&temp, text).and_then(|()| std::fs::rename(&temp, folder.join(name))).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        problem(e)
    })?;
    let names = std::fs::read_dir(folder).map_err(problem)?.flatten().filter_map(|e| e.file_name().into_string().ok());
    let mut old: Vec<String> = names.filter(|n| n.starts_with(PREFIX) && n.ends_with(".json")).collect();
    old.sort();
    for name in &old[..old.len().saturating_sub(KEPT)] {
        let _ = std::fs::remove_file(folder.join(name));
    }
    Ok(())
}

impl App {
    // ---- Backups by itself ----
    pub fn check_backup(&mut self) {
        self.timer(TIMER_BACKUP, 5 * 60_000);
        if self.backup_due() {
            self.run_backup(false);
        }
    }

    fn backup_due(&self) -> bool {
        let days = match self.prefs.backup_interval.as_str() {
            "daily" => 1,
            "weekly" => 7,
            _ => return false,
        };
        let last = parse_iso(&self.prefs.last_auto_backup);
        !self.prefs.backup_folder.is_empty() && last.is_none_or(|l| now_utc().0 - l.0 >= days * 86_400)
    }

    pub(super) fn interval_changed(&mut self, value: String) {
        self.prefs.backup_interval = value;
        self.prefs.save();
        if self.prefs.backup_interval != "off" && self.prefs.backup_folder.is_empty() {
            self.choose_backup_folder(false);
        } else if self.backup_due() {
            self.run_backup(false);
        }
        self.sync_dialogs();
    }

    /// `then` makes a backup there at once.
    pub(super) fn choose_backup_folder(&mut self, then: bool) {
        self.later(move || {
            let Some(folder) = files::folder("정기 백업 파일을 저장할 폴더를 고르세요.") else { return };
            host::with(|app| {
                let folder = folder.to_string_lossy().into_owned();
                if folder.to_lowercase() != app.prefs.backup_folder.to_lowercase() {
                    app.prefs.last_auto_backup.clear();
                }
                app.prefs.backup_folder = folder;
                app.prefs.save();
                app.sync_dialogs();
                if then || app.backup_due() {
                    app.run_backup(then);
                }
                app.arrange();
            });
        });
    }

    pub(super) fn backup_now(&mut self) {
        if self.prefs.backup_folder.is_empty() {
            self.choose_backup_folder(true)
        } else {
            self.run_backup(true)
        }
    }

    fn run_backup(&mut self, manual: bool) {
        if self.backup.running {
            self.backup.again = Some(manual || self.backup.again == Some(true));
            return;
        }
        self.backup.running = true;
        let folder = self.prefs.backup_folder.clone();
        let now = now_local();
        let time = now.hhmm().replace(':', "");
        let name = format!("{PREFIX}{}-{time}{:02}{:03}.json", now.date().key(), now.seconds() % 60, epoch_ms() % 1000);
        let text = pretty(&shell::backup());
        // The folder may be on a slow or sleeping drive.
        std::thread::spawn(move || {
            let result = write_backup(Path::new(&folder), &name, &text);
            host::send_across(move |app| app.backup_done(&folder, &name, manual, result));
        });
    }

    fn backup_done(&mut self, folder: &str, name: &str, manual: bool, result: Result<()>) {
        self.backup.running = false;
        match result {
            Ok(()) => {
                if self.prefs.backup_folder == folder {
                    self.prefs.last_auto_backup = iso_utc(epoch_ms());
                    self.prefs.save();
                }
                self.backup.error.clear();
                if manual {
                    self.say("백업 파일을 만들었어요", name);
                }
            }
            Err(e) => {
                if manual || self.backup.error != e.message {
                    self.toast("정기 백업을 만들지 못했어요", &e.message, Tone::Error, 10_000);
                }
                self.backup.error = e.message;
            }
        }
        self.sync_dialogs();
        self.arrange();
        if let Some(manual) = self.backup.again.take() {
            self.run_backup(manual);
        }
    }

    // ---- Backups by hand ----
    pub(super) fn export_backup(&mut self) {
        self.later(|| {
            let name = format!("펫캘린더-백업-{}.json", zone::today().key());
            let Some(path) = files::save(&name, "json", JSON) else { return };
            let written = write_bytes(&path, pretty(&shell::backup()).as_bytes());
            host::with(|app| match written {
                Ok(()) => app.say("백업 파일을 내보냈어요", "저장한 위치에서 백업 파일을 확인해 주세요."),
                Err(e) => app.complain("백업하지 못했어요", &e.to_string()),
            });
        });
    }

    pub(super) fn import_backup(&mut self) {
        self.later(|| {
            if let Some(path) = files::open(JSON) {
                host::with(|app| app.import_backup_file(&path));
            }
        });
    }

    pub fn import_backup_file(&mut self, path: &Path) {
        match read_backup(path) {
            Ok(found) => self.offer_backup(found),
            Err(e) => self.backup_problem(&e.message),
        }
    }
    fn backup_problem(&mut self, message: &str) {
        self.toast("백업 파일을 확인해 주세요", message, Tone::Error, 10_000);
    }

    fn offer_backup(&mut self, found: Found) {
        let (events, tasks) = (found.calendar.events.len(), found.calendar.tasks.len());
        let text = format!("일정 {events}개, 할 일 {tasks}개로 현재 기록을 교체합니다.\n교체 전 기록은 이 PC의 자동 백업에 보관합니다.");
        self.confirm("백업을 복원할까요?", &text, "복원", move |app| {
            let told = |app: &mut App, result: Result<()>, detail: &str| match result {
                Ok(()) => app.say("백업을 복원했어요", detail),
                Err(e) => app.backup_problem(&e.message),
            };
            let revision = app.saved.revision;
            let Some(body) = found.whole else {
                let mut calendar = found.calendar;
                calendar.revision = revision;
                return app.replace(calendar, Box::new(move |app, r| told(app, r, "일정과 할 일, 설정을 불러왔습니다.")));
            };
            let complete = ["notes", "diary"].iter().all(|k| body.get(*k).is_some_and(|v| !v.is_null()));
            let detail = if complete {
                "일정, 할 일, 펫·위젯 설정, 스티커 메모, 펫 일기를 불러왔습니다."
            } else {
                "일정, 할 일, 펫과 위젯 설정을 불러왔습니다. (이 백업에는 메모와 일기가 없어 지금 것을 그대로 두었어요.)"
            };
            app.later(move || {
                shell::restore(&body, revision, move |result| {
                    host::with(|app| told(app, result, detail));
                });
            });
        });
    }

    // ---- Other calendars ----
    pub(super) fn choose_ics(&mut self) {
        self.later(|| {
            if let Some(path) = files::open(ICS) {
                host::with(|app| app.import_ics(&path));
            }
        });
    }

    pub fn import_ics(&mut self, path: &Path) {
        let settings = &self.view.state.settings;
        let category = calendar::default_category(settings);
        let text = match std::fs::metadata(path) {
            Ok(m) if m.len() > 20 * 1024 * 1024 => Err("20MB 이하의 .ics 파일만 가져올 수 있어요.".to_owned()),
            _ => std::fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).map_err(|e| e.to_string()),
        };
        let text = match text {
            Ok(text) => text,
            Err(e) => return self.toast("일정 파일을 읽지 못했어요", &e, Tone::Error, 10_000),
        };
        let found = ics::parse(&text, &category, settings.default_reminder);
        let (fresh, known) = ics::fresh_events(&self.view.state.events, &found.events);
        if fresh.is_empty() {
            let (title, detail) = found.nothing_to_import(known);
            return self.say(title, &detail);
        }
        if self.view.state.events.len() + fresh.len() > 10_000 {
            return self.complain("일정이 너무 많아요", "일정은 모두 합쳐 10,000개까지 저장할 수 있어요.");
        }
        let first = fresh.iter().map(|e| e.start_date.clone()).min().unwrap_or_default();
        let last = fresh.iter().map(|e| e.end_date.clone()).max().unwrap_or_default();
        let full = |day: &str| calendar::format_full(rules::date(day));
        let range = if first == last { full(&first) } else { format!("{} ~ {}", full(&first), full(&last)) };
        let name = calendar::category_name(settings, &category);
        let mut body = format!("{range}\n‘{name}’ 분류로 넣어요. 가져온 뒤에도 Ctrl+Z로 되돌릴 수 있어요.");
        for note in notes(&found, known) {
            body = format!("{body}\n{note}");
        }
        let count = fresh.len();
        let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let today = self.view.today.key();
        // The next one, else the last one there was.
        let ahead = fresh.iter().map(|e| &e.start_date).filter(|d| **d >= today).min();
        let go = ahead.or(fresh.iter().map(|e| &e.start_date).max()).map(|d| rules::date(d));
        self.confirm(&format!("일정 {count}개를 가져올까요?"), &body, "가져오기", move |app| {
            let change = move |s: &mut State| {
                s.events.extend(fresh.into_iter().map(Arc::new));
                Ok(())
            };
            app.commit(change, move |app, saved| {
                if saved {
                    app.jump(go.unwrap_or(app.view.today));
                    app.undo_toast(&format!("일정 {count}개를 가져왔어요"), &file, "가져온 일정을 지웠어요");
                }
            });
        });
    }

    pub(super) fn export_ics(&mut self) {
        let state = self.view.state.clone();
        if state.events.is_empty() {
            return self.say("내보낼 일정이 없어요", "");
        }
        self.later(move || {
            let name = format!("펫캘린더-일정-{}.ics", zone::today().key());
            let Some(path) = files::save(&name, "ics", ICS) else { return };
            let text = ics::write(&state.events, |id| calendar::category_name(&state.settings, id).to_owned());
            let written = write_bytes(&path, text.as_bytes());
            host::with(|app| match written {
                Ok(()) => app.say(
                    &format!("일정 {}개를 내보냈어요", state.events.len()),
                    "구글 캘린더: 설정 → 가져오기 및 내보내기 → 가져오기에서 이 파일을 고르세요.",
                ),
                Err(e) => app.complain("내보내지 못했어요", &e.to_string()),
            });
        });
    }
}

/// What an import leaves out or changes.
fn notes(found: &ics::Import, known: usize) -> Vec<String> {
    let mut notes = Vec::new();
    if known > 0 {
        notes.push(format!("이미 있는 일정 {known}개는 건너뜁니다."));
    }
    let simplified = &found.simplified_titles;
    if !simplified.is_empty() {
        let mut titles: Vec<&String> = Vec::new();
        for t in simplified {
            if !titles.contains(&t) {
                titles.push(t);
            }
        }
        let short = |t: &&String| {
            let cut = rules::cut(t, 18);
            format!("‘{cut}{}’", if cut.len() < t.len() { "…" } else { "" })
        };
        let shown: Vec<String> = titles.iter().take(3).map(short).collect();
        let more = if titles.len() > 3 { " 외" } else { "" };
        let count = simplified.len();
        notes.push(format!("이 앱에 없는 반복 규칙 {count}개(3주마다, 월·수·금 등)는 첫 날짜만 가져옵니다: {}{more}", shown.join(", ")));
    }
    if found.skipped > 0 {
        notes.push(format!("반복 중 따로 바꾼 회차 등 {}개는 건너뜁니다.", found.skipped));
    }
    notes
}

struct Found {
    calendar: State,
    /// Everything, when the file is a backup of the whole app.
    whole: Option<Value>,
}

fn read_backup(path: &Path) -> Result<Found> {
    let bad = |message: &str| AppError::new(400, message);
    let size = std::fs::metadata(path).map_err(|e| bad(&e.to_string()))?.len();
    if size > 5 * 1024 * 1024 {
        return Err(bad("백업 파일은 5MB 이하여야 합니다."));
    }
    let text = std::fs::read_to_string(path).map_err(|_| bad("올바른 JSON 백업 파일이 아닙니다."))?;
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| bad("올바른 JSON 백업 파일이 아닙니다."))?;
    if !value.is_object() {
        return Err(bad("지원하는 펫 캘린더 백업 파일이 아닙니다."));
    }
    if value.get("calendar").is_some() {
        return Ok(Found { calendar: rules::validate_value(&value["calendar"])?, whole: Some(value) });
    }
    Ok(Found { calendar: rules::validate_value(&value)?, whole: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("petcalendar-backup-{}", petcalendar_core::store::new_id()))
    }

    #[test]
    fn only_the_newest_backups_stay() {
        let dir = folder();
        for i in 0..12 {
            write_backup(&dir, &format!("{PREFIX}2026-12-{:02}-000000000.json", i + 1), "{}").unwrap();
        }
        std::fs::write(dir.join("mine.json"), "{}").unwrap();
        let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!((names.len(), names[1].as_str()), (KEPT + 1, "펫캘린더-자동백업-2026-12-03-000000000.json"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn backup_files_are_told_apart() {
        let dir = folder();
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("b.json");
        let read = |text: &str| {
            std::fs::write(&file, text).unwrap();
            read_backup(&file)
        };
        let plain = petcalendar_core::store::to_json(&State::default());
        assert!(read(&plain).is_ok_and(|f| f.whole.is_none()));
        assert!(read(&format!("{{\"calendar\":{plain}}}")).is_ok_and(|f| f.whole.is_some()));
        assert!(read("[").is_err_and(|e| e.message.contains("JSON")));
        assert!(read("[]").is_err_and(|e| e.message.contains("지원하는")));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

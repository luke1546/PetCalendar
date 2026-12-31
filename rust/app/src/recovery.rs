//! Before the calendar starts: when calendar.json cannot be read, lets the user choose one of the
//! automatic backups. The unreadable file is always kept.
use crate::automation;
use crate::prompt::{self, Prompt};
use crate::shell;
use petcalendar_core::calendar::WEEKDAYS;
use petcalendar_core::model::{Settings, State};
use petcalendar_core::store::{candidates, preserve, read, to_json, write_atomic, Candidate};
use petcalendar_core::{AppError, Result};
use serde_json::json;
use std::path::Path;

/// False when the user closed the question instead of choosing.
pub fn run(dir: &Path, automated: bool) -> Result<bool> {
    let file = dir.join("calendar.json");
    if !file.exists() {
        return Ok(true);
    }
    let Err(error) = read(&file) else { return Ok(true) };
    let mut backups = candidates(dir);
    backups.truncate(30);
    if automated {
        let found =
            |b: &Candidate| json!({"file": b.path.file_name().unwrap_or_default().to_string_lossy(), "events": b.events, "tasks": b.tasks});
        automation::reply(&json!({"kind": "recovery", "error": error.message, "backups": backups.iter().map(found).collect::<Vec<_>>()}));
    }
    let reason = error.message.replace('\r', "").replace('\n', " ");
    let mut short: String = reason.chars().take(160).collect();
    if short.len() < reason.len() {
        short.push('…');
    }
    let what = if backups.is_empty() {
        "복구할 자동 백업이 없어요. 읽지 못한 파일은 따로 보관하고 빈 달력으로 시작할 수 있어요."
    } else {
        "자동으로 만들어 둔 백업 중 하나로 복구할 수 있어요. 읽지 못한 파일은 지우지 않고 따로 보관해요."
    };
    let row = |b: &Candidate| {
        let (day, at) = (b.when.date(), b.when);
        let (y, m, d) = day.ymd();
        let when = format!("{y}. {m}. {d}. ({}) {}:{:02}", WEEKDAYS[day.weekday() as usize], at.hhmm(), at.seconds() % 60);
        [when, format!("일정 {}개", b.events), format!("할 일 {}개", b.tasks)]
    };
    let buttons = if backups.is_empty() {
        vec!["닫기", "빈 달력으로 시작"]
    } else {
        vec!["닫기", "빈 달력으로 시작", "이 백업으로 복구"]
    };
    let chosen = loop {
        let answer = prompt::ask(
            Prompt {
                title: "펫 캘린더 · 일정 복구",
                heading: "일정 파일을 읽지 못했어요",
                text: format!("{what}\n\n원인: {short}"),
                rows: backups.iter().map(row).collect(),
                width: 560.0,
                buttons: buttons.clone(),
                enter: buttons.len() - 1,
                ..Prompt::default()
            },
            &Settings::default(),
        );
        match answer.button {
            prompt::CANCEL => return Ok(false),
            2 => break backups.get(answer.row),
            _ if prompt::confirm("빈 달력으로 시작할까요?\n읽지 못한 파일은 data 폴더에 따로 보관돼요.", "일정 복구") => {
                break None
            }
            _ => {}
        }
    };
    let failed = |e: std::io::Error| AppError::new(500, e.to_string());
    if preserve(&file).is_none() {
        return Err(AppError::new(500, "읽지 못한 일정 파일을 보관하지 못했습니다."));
    }
    let text = match chosen {
        Some(b) => std::fs::read_to_string(&b.path).map_err(failed)?,
        None => to_json(&State::default()),
    };
    write_atomic(&file, &text, None).map_err(failed)?;
    shell::notice(match chosen {
        Some(b) => {
            let day = b.when.date();
            let when = format!("{}월 {}일 {}", day.month(), day.day(), b.when.hhmm());
            format!("자동 백업({when})으로 일정 {}개, 할 일 {}개를 복구했어요.", b.events, b.tasks)
        }
        None => "빈 달력으로 새로 시작했어요.".into(),
    });
    Ok(true)
}

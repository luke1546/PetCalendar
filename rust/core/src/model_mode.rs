//! `--model-test`: one JSON request per line on standard input, one JSON answer per line. The Node
//! tests use it to compare this implementation with desktop/ui/model.mjs.
use crate::model::{Event, Occurrence};
use crate::{ics, rules, AppError, Result};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::sync::Arc;

pub fn run() -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let answer = match answer(&line?) {
            Ok(result) => json!({"ok": true, "result": result}),
            Err(error) => json!({"ok": false, "error": error.message}),
        };
        writeln!(out, "{answer}")?;
        out.flush()?;
    }
    Ok(())
}

fn value<T: serde::Serialize>(value: T) -> Result<Value> {
    serde_json::to_value(value).map_err(|e| AppError::new(400, e.to_string()))
}

fn answer(line: &str) -> Result<Value> {
    let bad = |e: serde_json::Error| AppError::new(400, e.to_string());
    let request: Value = serde_json::from_str(line).map_err(bad)?;
    let text = |key: &str| request[key].as_str().unwrap_or("");
    let events = || serde_json::from_value::<Vec<Arc<Event>>>(request["events"].clone()).map_err(bad);
    match text("action") {
        "validate" => value(rules::validate_value(&request["state"])?),
        "occurrences" => value(rules::occurrences(&events()?, text("from"), text("to"))),
        "dday" => value(rules::dday(text("date"), text("today"))),
        "selected-dday" => value(events()?.iter().find(|e| e.pinned).map(|e| rules::dday_occurrence(e, text("today")))),
        "reminder" => {
            let occurrence: Occurrence = serde_json::from_value(request["occurrence"].clone()).map_err(bad)?;
            value(rules::reminder_at(&occurrence))
        }
        "ics-import" => {
            let import = ics::parse(text("text"), text("category"), request["reminder"].as_i64().map(|n| n as i32));
            Ok(json!({
                "events": value(&import.events)?,
                "simplified": import.simplified_titles,
                "skipped": import.skipped,
                "cancelled": import.cancelled,
            }))
        }
        "ics-export" => value(ics::write(&events()?, |category| category.to_owned())),
        _ => Err(AppError::new(400, "Unknown model command")),
    }
}

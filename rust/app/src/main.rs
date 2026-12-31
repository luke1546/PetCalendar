#![windows_subsystem = "windows"]
mod access;
mod alarms;
mod app;
mod assets;
mod automation;
mod canvas;
mod clip;
mod dialog;
mod edit;
mod fields;
mod files;
mod focus;
mod host;
mod identity;
mod instance;
mod menu;
mod notes;
mod pages;
mod panel;
mod pets;
mod prompt;
mod recovery;
mod settings;
mod setup;
mod shell;
mod svg;
mod text;
mod theme;
mod timer;
mod toast;
mod ui;
mod update;
mod view;
mod widget;

use petcalendar_core::{model_mode, Result};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::exit;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};

/// `--name value` and `--flag`.
fn options() -> HashMap<String, String> {
    let mut options = HashMap::new();
    let mut args = std::env::args().skip(1).peekable();
    while let Some(arg) = args.next() {
        if let Some(name) = arg.strip_prefix("--") {
            let value = args.next_if(|next| !next.starts_with("--")).unwrap_or_else(|| "1".into());
            options.insert(name.to_owned(), value);
        }
    }
    options
}

/// Waits for the lock of this data folder. None when the calendar that has it was shown instead.
fn lock(dir: &std::path::Path, wait: bool) -> Result<Option<instance::Instance>> {
    for _ in 0..40 {
        if let Some(lock) = instance::Instance::acquire(dir) {
            return Ok(Some(lock));
        }
        if !wait && instance::control(dir, "show", 300) {
            return Ok(None);
        }
        std::thread::sleep(std::time::Duration::from_millis(if wait { 250 } else { 100 }));
    }
    let message = "캘린더의 응답을 기다리고 있습니다. 잠시 후 다시 실행해 주세요.";
    Err(petcalendar_core::AppError::new(503, message))
}

fn run(options: &HashMap<String, String>, dir: &std::path::Path) -> Result<()> {
    let automated = options.contains_key("automation");
    let scale = options.get("scale").and_then(|s| s.parse().ok()).filter(|s| (1.0..=4.0).contains(s));
    let Some(_lock) = lock(dir, options.contains_key("wait"))? else { return Ok(()) };
    if !recovery::run(dir, automated)? {
        return Ok(());
    }
    host::run(dir, scale, automated)
}

fn main() {
    let options = options();
    if options.contains_key("model-test") {
        let _ = model_mode::run();
        return;
    }
    let dir = options.get("data-dir").map_or_else(identity::default_data, PathBuf::from);
    if let Some(command) = options.get("control") {
        exit(if instance::control(&dir, command, 1000) { 0 } else { 2 });
    }
    if options.contains_key("licenses") {
        return setup::show_licenses();
    }
    unsafe {
        let _ = OleInitialize(None);
        let id = text::wide(identity::APP_ID);
        let _ = SetCurrentProcessExplicitAppUserModelID(PCWSTR(id.as_ptr()));
    }
    if let Some(code) = setup::run(&options, &dir) {
        exit(code);
    }
    shell::log_to(&dir);
    let brand = if options.contains_key("data-dir") { Ok(()) } else { setup::prepare_brand(&dir) };
    if let Err(error) = brand.and_then(|()| run(&options, &dir)) {
        shell::log(&error.message);
        if options.contains_key("automation") {
            automation::reply(&serde_json::json!({"kind": "fatal", "error": error.message}));
        } else {
            let message = format!("펫 캘린더를 시작하지 못했습니다. 기존 기록은 그대로 보존했습니다.\n\n{}", error.message);
            unsafe { MessageBoxW(None, PCWSTR(text::wide(&message).as_ptr()), w!("펫 캘린더"), MB_ICONERROR) };
        }
        exit(1);
    }
}

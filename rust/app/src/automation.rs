//! `--automation`: one JSON request per line on standard input, one JSON answer per line, as in 4.x.
//! The tests and benchmarks drive the app with it.
use crate::app::App;
use crate::canvas::Rect;
use crate::host::{self, preprocess, with, WM_REQUEST};
use crate::settings::parse_iso;
use crate::ui::{Action, Screen};
use crate::{alarms, focus, notes, pets, shell, widget};
use petcalendar_core::model::{Hotkey, State};
use petcalendar_core::rules;
use petcalendar_core::{AppError, Result};
use serde_json::{json, Map, Value};
use std::io::{BufRead, Write};
use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{GdiFlush, UpdateWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, VIRTUAL_KEY};
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn reply(value: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

pub fn start(hwnd: HWND, started: Instant) {
    let window = hwnd.0 as isize;
    std::thread::spawn(move || {
        let post = |message, l| unsafe { PostMessageW(Some(HWND(window as _)), message, WPARAM(0), LPARAM(l)) };
        for line in std::io::stdin().lock().lines().map_while(std::io::Result::ok) {
            if let Ok(request) = serde_json::from_str::<Value>(line.trim_start_matches('\u{feff}')) {
                let request = Box::into_raw(Box::new(request));
                if post(WM_REQUEST, request as isize).is_err() {
                    drop(unsafe { Box::from_raw(request) });
                    return;
                }
            }
        }
        // The test ended.
        host::run_across(shell::quit);
    });
    reply(&json!({"kind": "ready", "pid": std::process::id(), "elapsedMs": started.elapsed().as_secs_f64() * 1000.0}));
}

pub fn answer(hwnd: HWND, request: &Value) {
    let id = request["id"].clone();
    match command(hwnd, request) {
        Ok(None) => {}
        Ok(Some(extra)) => {
            let mut answer = Map::from_iter([("id".to_owned(), id), ("ok".to_owned(), json!(true))]);
            if let Value::Object(extra) = extra {
                answer.extend(extra);
            }
            reply(&Value::Object(answer));
        }
        Err(error) => reply(&json!({"id": id, "ok": false, "error": error.message})),
    }
}

fn text<'a>(request: &'a Value, key: &str) -> &'a str {
    request[key].as_str().unwrap_or("")
}

/// The rest of the answer, or None when it is given later.
fn command(hwnd: HWND, request: &Value) -> Result<Option<Value>> {
    let number = |key: &str| request[key].as_i64().map(|n| n as i32);
    let extra = match text(request, "action") {
        "api" => return api(request),
        "calendar-state" => json!({"calendar": with(|app| app.describe())}),
        "calendar-bench" => {
            if let (Some(w), Some(h)) = (number("width"), number("height")) {
                let _ = unsafe { SetWindowPos(hwnd, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) };
            }
            json!({"bench": bench(hwnd)})
        }
        "capture" => {
            let _ = unsafe { UpdateWindow(hwnd) };
            let saved = with(|app| capture(app, text(request, "path")));
            saved.unwrap_or_else(|| Err(AppError::new(500, "화면을 저장하지 못했습니다.")))?;
            json!({})
        }
        "inspect" => {
            let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
            let mut about = json!({"visible": unsafe { IsWindowVisible(hwnd) }.as_bool(), "window": hwnd.0 as i64, "ready": true,
                "executable": exe, "processIds": [std::process::id()]});
            if let (Value::Object(about), Value::Object(more)) = (&mut about, shell::inspect()) {
                about.extend(more);
            }
            about
        }
        "show" => {
            host::show();
            json!({})
        }
        "hide" | "close-window" => {
            with(|app| app.hide());
            json!({})
        }
        "menu" => match text(request, "item") {
            "show" => {
                host::show();
                json!({})
            }
            item => {
                reply(&json!({"id": request["id"], "ok": true}));
                if item == "restart" {
                    shell::restart()
                } else {
                    shell::quit()
                }
                return Ok(None);
            }
        },
        "widget" => widget::command(request)?,
        "notes" => notes::command(request),
        "focus" => {
            match request["minutes"].as_i64().unwrap_or(0) {
                0 => focus::stop(),
                minutes => focus::start(minutes),
            }
            json!({"active": focus::active(), "left": focus::left().unwrap_or("0분".into()), "tray": shell::tray_title()})
        }
        "calendar-import-ics" => {
            with(|app| app.import_ics(Path::new(text(request, "path"))));
            json!({})
        }
        "calendar-import-backup" => {
            with(|app| app.import_backup_file(Path::new(text(request, "path"))));
            json!({})
        }
        "calendar-overdue" => {
            let count = with(|app| {
                match text(request, "do") {
                    "move" => app.move_missed(None),
                    "complete" => app.complete_missed(),
                    _ => app.open_screen(Screen::Overdue),
                }
                app.missed_count()
            });
            json!({"count": count})
        }
        "pets-inspect" => json!({"pets": pets::diagnostic()}),
        "pets-speech" => {
            pets::speech_command(text(request, "command"), request["utc"].as_str(), text(request, "path"))?;
            json!({"pets": pets::diagnostic()})
        }
        "pets-send" => {
            pets::send_unnamed();
            json!({"pets": pets::diagnostic()})
        }
        "alarm-check" => {
            let now = parse_iso(text(request, "now")).ok_or_else(|| AppError::new(400, "시각을 확인해 주세요."))?;
            shell::check_alarms(now.0 * 1000);
            json!({})
        }
        "alarm-ack" => {
            shell::acknowledge(request["alarmId"].as_str());
            json!({})
        }
        "alarm-snooze" => {
            shell::snooze(text(request, "alarmId"), request["minutes"].as_i64().unwrap_or(0));
            json!({})
        }
        "popup-layout" => json!({"layout": alarms::layout()}),
        "capture-popup" => {
            alarms::capture(text(request, "path"))?;
            json!({})
        }
        // Input for the tests, without the real mouse and keyboard.
        "pointer" => {
            let (x, y) = (number("x").unwrap_or(0), number("y").unwrap_or(0));
            let _ = unsafe { windows::Win32::Graphics::Gdi::UpdateWindow(hwnd) };
            with(|app| match text(request, "do") {
                "down" => {
                    app.moved(x, y);
                    app.pressed(x, y);
                }
                "up" => app.released(x, y),
                "menu" => app.menu(x, y),
                "wheel" => app.wheel(x, y, number("delta").unwrap_or(-120)),
                _ => app.moved(x, y),
            });
            json!({})
        }
        // Keeps the app busy while messages come in, as a program that reads the screen can.
        "busy" => {
            let until = Instant::now() + Duration::from_millis(number("ms").unwrap_or(200) as u64);
            with(|_| {
                let mut m = MSG::default();
                while Instant::now() < until {
                    if unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                        unsafe { DispatchMessageW(&m) };
                    } else {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
            });
            json!({})
        }
        "key" => {
            let on = |key: &str| request[key].as_bool().unwrap_or(false);
            let target = Some(unsafe { GetFocus() }).filter(|h| !h.is_invalid()).unwrap_or(hwnd);
            let key = VIRTUAL_KEY(number("key").unwrap_or(0) as u16);
            let used = with(|app| app.key(target, key, on("ctrl"), on("shift"), on("alt"))).unwrap_or(false);
            if !used {
                unsafe { SendMessageW(target, WM_KEYDOWN, Some(WPARAM(key.0.into())), None) };
            }
            json!({"used": used})
        }
        "type" => {
            let _ = unsafe { UpdateWindow(hwnd) };
            let target = Some(unsafe { GetFocus() }).filter(|h| !h.is_invalid()).unwrap_or(hwnd);
            for unit in text(request, "text").encode_utf16() {
                unsafe { SendMessageW(target, WM_CHAR, Some(WPARAM(unit.into())), None) };
            }
            json!({})
        }
        "exit" => {
            reply(&json!({"id": request["id"], "ok": true}));
            shell::quit();
            return Ok(None);
        }
        _ => return Err(AppError::new(400, "지원하지 않는 명령입니다.")),
    };
    Ok(Some(extra))
}

/// The requests 4.x answered over HTTP once.
fn api(request: &Value) -> Result<Option<Value>> {
    if with(|_| ()).is_none() {
        return Err(AppError::new(503, "캘린더를 종료하고 있습니다."));
    }
    let id = request["id"].clone();
    let answer = move |result: Result<Value>| {
        let (status, body) = match result {
            Ok(body) => (200, body),
            Err(e) => (e.status, json!({"error": e.message})),
        };
        json!({"id": id, "ok": true, "status": status, "body": body})
    };
    let (method, path, body) = (text(request, "method"), text(request, "path"), &request["body"]);
    if method != "GET" && request["marker"].as_str().is_some_and(|m| m != "1") {
        return Ok(Some(answer(Err(AppError::new(403, "올바르지 않은 저장 요청입니다.")))));
    }
    // Saves answer once they are on disk.
    let result = match (method, path) {
        ("PUT", "/api/state") => match rules::validate_value(body).and_then(take_hotkey) {
            Ok((state, old)) => {
                let done = move |_: &mut App, result: Result<()>| {
                    if result.is_err() {
                        let _ = shell::set_hotkey(&old);
                    }
                    host::run_soon(move || reply(&answer(result.map(|()| json!(&*shell::state())))));
                };
                with(|app| app.replace(state, Box::new(done)));
                return Ok(None);
            }
            Err(e) => Err(e),
        },
        ("POST", "/api/backup") => {
            let revision = body["expectedRevision"].as_i64().unwrap_or(-1);
            shell::restore(body, revision, move |result| reply(&answer(result.map(|()| json!(&*shell::state())))));
            return Ok(None);
        }
        _ => read_or_change(method, path, body),
    };
    Ok(Some(answer(result)))
}

/// Uses the shortcut of a new state before it is saved, since it may be taken.
fn take_hotkey(state: State) -> Result<(State, Hotkey)> {
    let old = shell::state().settings.hotkey.clone();
    if state.settings.hotkey != old {
        shell::set_hotkey(&state.settings.hotkey)?;
    }
    Ok((state, old))
}

fn read_or_change(method: &str, path: &str, body: &Value) -> Result<Value> {
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let not_found = || AppError::new(404, "페이지를 찾을 수 없습니다.");
    let yes = |key: &str| body[key].as_bool();
    Ok(match (method, path) {
        ("GET", "/api/state") => json!(&*shell::state()),
        ("GET", "/api/health") => json!({"app": "pet-calendar-desktop-v2", "pid": std::process::id()}),
        ("GET", "/api/backup") => shell::backup(),
        ("GET", "/api/hotkey") => shell::hotkey_status(),
        ("GET", "/api/widget") => widget::inspect(),
        ("GET", "/api/pets") => pets::inspect(),
        ("GET", "/api/pets/diary") => json!({"entries": pets::diary()}),
        ("POST", "/api/widget") => {
            match text(body, "action") {
                "show" => widget::show(),
                "hide" => widget::hide(),
                "configure" => widget::configure(yes("topmost"), yes("locked"), yes("showDday")),
                _ => return Err(AppError::new(400, "위젯 동작을 확인해 주세요.")),
            }
            widget::inspect()
        }
        ("POST", "/api/pets") => {
            change_pets(body)?;
            pets::inspect()
        }
        ("POST", "/api/desktop/notification-test") => {
            shell::test_alarm();
            json!({"ok": true})
        }
        ("POST", "/api/window/show") => {
            host::show();
            json!({"ok": true})
        }
        ("POST", "/api/lifecycle") => {
            match query {
                "action=exit" => host::run_soon(shell::quit),
                "action=restart" => host::run_soon(shell::restart),
                _ => return Err(not_found()),
            }
            json!({"ok": true})
        }
        _ => return Err(not_found()),
    })
}

fn change_pets(body: &Value) -> Result<()> {
    let bad = |message: &str| AppError::new(400, message);
    let window = || body["window"].as_i64();
    match text(body, "action") {
        "enable" => pets::enable(true),
        "disable" => pets::enable(false),
        "spawn" => pets::spawn(body["species"].as_str().unwrap_or("cat")),
        "tour-spawn" => pets::add_cat(),
        "home" => {
            pets::home();
            Ok(())
        }
        "rename" => match (window(), body["name"].as_str()) {
            (Some(window), Some(name)) => pets::rename(window, name),
            _ => Err(bad("펫과 이름을 확인해 주세요.")),
        },
        "configureSpeech" => {
            let on = body["summaryEnabled"].as_bool().ok_or_else(|| bad("안내 사용 여부와 주기를 확인해 주세요."))?;
            let wrong = "안내 주기는 1~1,440분 사이의 정수로 입력해 주세요.";
            let minutes = body["summaryIntervalMinutes"].as_i64().ok_or_else(|| bad(wrong))?;
            pets::configure_speech(on, i32::try_from(minutes).unwrap_or(0))
        }
        "configureChatter" => {
            let on = body["chatterEnabled"].as_bool().ok_or_else(|| bad("일상 대화 사용 여부를 확인해 주세요."))?;
            pets::configure_chatter(on)
        }
        "configureBed" => {
            if let Some(title) = body["title"].as_str() {
                return pets::set_title(title);
            }
            pets::configure_life(body["bedEnabled"].as_bool(), body["toyEnabled"].as_bool(), body["diaryTime"].as_str())
        }
        "feed" => pets::feed(window().ok_or_else(|| bad("펫을 확인해 주세요."))?),
        "preview" => pets::preview(),
        _ => Err(bad("데스크톱 펫 동작을 확인해 주세요.")),
    }
}

fn capture(app: &mut App, path: &str) -> Result<()> {
    let (w, h) = app.canvas.size();
    app.paint(Rect::new(0, 0, w, h));
    let r = app.capture_area();
    let rows = app.canvas.pixels().chunks(w.max(1) as usize).skip(r.y as usize).take(r.h as usize);
    let pixels: Vec<u32> = rows.flat_map(|row| row[r.x as usize..r.right() as usize].iter().copied()).collect();
    crate::panel::save_png(path, r.w, r.h, &pixels, false)
}

/// Handles the messages that are waiting.
fn pump() {
    let mut m = MSG::default();
    while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
        if m.message == WM_QUIT {
            unsafe { PostQuitMessage(m.wParam.0 as i32) };
            return;
        }
        if !preprocess(&m) {
            unsafe {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}

/// Times what a user does most, each step with its repaint, under the names 4.x uses.
fn bench(hwnd: HWND) -> Value {
    let show = || unsafe {
        let _ = UpdateWindow(hwnd);
        let _ = GdiFlush();
    };
    let took = |work: &mut dyn FnMut()| {
        let from = Instant::now();
        work();
        show();
        from.elapsed().as_secs_f64() * 1000.0
    };
    let round = |ms: f64| (ms * 100.0).round() / 100.0;
    let time = |n: usize, step: &mut dyn FnMut(usize)| {
        let mut ms: Vec<f64> = Vec::new();
        for i in 0..n {
            ms.push(took(&mut || step(i)));
            pump();
        }
        ms.sort_by(f64::total_cmp);
        json!({"n": n, "median": round(ms[n / 2]), "p95": round(ms[n * 95 / 100 - 1]), "max": round(ms[n - 1])})
    };
    pump();
    show();
    let Some(selected) = with(|app| app.view.selected) else { return Value::Null };
    let open = || {
        with(|app| app.open_new(selected));
    };
    let close = || {
        with(|app| app.cancel_dialog());
    };
    let mut result = Map::new();
    result.insert("firstOpen".into(), json!(round(took(&mut || open()))));
    close();
    pump();
    let size = with(|app| app.capture_area()).unwrap_or_default();
    result.insert("size".into(), json!(format!("{}x{}", size.w, size.h)));
    result.insert(
        "fullRepaint".into(),
        time(20, &mut |_| {
            with(|app| app.invalidate_all());
        }),
    );
    result.insert(
        "monthMove".into(),
        time(20, &mut |i| {
            with(|app| app.page(if i % 2 == 0 { 1 } else { -1 }));
        }),
    );
    // Months not seen before, whose text is still to be drawn.
    result.insert(
        "monthFirst".into(),
        time(24, &mut |_| {
            with(|app| app.page(1));
        }),
    );
    with(|app| app.jump(selected));
    pump();
    let cells: Vec<Rect> = with(|app| {
        app.hits.iter().filter(|h| h.action.cell().is_some() || matches!(h.action, Action::Event { .. })).map(|h| h.rect).collect()
    })
    .unwrap_or_default();
    let hover = &mut |i: usize| {
        let r = cells[i * 5 % cells.len()];
        with(|app| app.moved(r.x + r.w / 2, r.y + r.h / 2));
    };
    result.insert("hoverMove".into(), time(40, hover));
    let days = with(|app| app.view.cells()).unwrap_or_default();
    result.insert(
        "selectDay".into(),
        time(20, &mut |i| {
            with(|app| app.jump(days[i * 3 % days.len()].0));
        }),
    );
    let mut window = Default::default();
    let _ = unsafe { GetWindowRect(hwnd, &mut window) };
    let (w, h) = (window.right - window.left, window.bottom - window.top);
    let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
    let resize = &mut |i: usize| {
        let (dx, dy) = if i % 2 == 0 { (12, 8) } else { (0, 0) };
        let _ = unsafe { SetWindowPos(hwnd, None, 0, 0, w + dx, h + dy, flags) };
    };
    result.insert("resize".into(), time(20, resize));
    let both = &mut |_| {
        open();
        show();
        pump();
        close();
    };
    result.insert("openClose".into(), time(8, both));
    let (mut opened, mut closed) = (0.0, 0.0);
    for _ in 0..8 {
        opened += took(&mut || open()) / 8.0;
        pump();
        closed += took(&mut || close()) / 8.0;
        pump();
    }
    result.insert("openParts".into(), json!({"open": round(opened), "close": round(closed)}));
    with(|app| app.jump(selected));
    with(|app| app.left());
    Value::Object(result)
}

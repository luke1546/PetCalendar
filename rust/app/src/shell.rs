//! What keeps running while the window is hidden: the tray icon, the shortcut, reminders and focus
//! mode, and passing changes on to the smaller windows.
use crate::app::Goto;
use crate::menu::Menu;

use crate::timer::{self, Timer};
use crate::{alarms, assets, focus, host, identity, instance, notes, pets, widget};
use petcalendar_core::alarms::{Alarm, Alarms};
use petcalendar_core::model::{Hotkey, State};
use petcalendar_core::store::new_id;
use petcalendar_core::zone::{epoch_ms, now_local, today};
use petcalendar_core::{rules, AppError, Result};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 10;
const HOTKEY: i32 = 0x4ca1;
const TAKEN: &str = "이 단축키는 다른 프로그램에서 사용 중이거나 Windows에서 허용하지 않습니다. 다른 키를 선택해 주세요.";

struct Shell {
    dir: PathBuf,
    state: Arc<State>,
    alarms: Alarms,
    next_check: Option<Timer>,
    hotkey: Hotkey,
    hotkey_error: Option<String>,
    /// Driven by a test: no sound, no update check.
    automated: bool,
    tray: bool,
    taskbar_created: u32,
    _focus: Timer,
}

thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
    /// What to tell once the window is there.
    static NOTICES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}
static LOG: Mutex<Option<PathBuf>> = Mutex::new(None);

fn with<T>(work: impl FnOnce(&mut Shell) -> T) -> Option<T> {
    SHELL.with(|s| s.try_borrow_mut().ok()?.as_mut().map(work))
}

/// Adds to desktop-errors.log.
pub fn log(message: &str) {
    let Ok(path) = LOG.lock() else { return };
    let Some(path) = &*path else { return };
    let now = now_local();
    if let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open(path) {
        let _ = writeln!(file, "{} {}:{:02} {message}", now.date().key(), now.hhmm(), now.seconds() % 60);
    }
}
pub fn log_to(dir: &Path) {
    *LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir.join("desktop-errors.log"));
}

pub fn notice(text: String) {
    NOTICES.with_borrow_mut(|n| n.push(text));
}
pub fn take_notices() -> Vec<String> {
    NOTICES.take()
}
/// Tells about a data file that could not be read and was put aside.
pub fn preserved(what: &str, copy: Option<PathBuf>) {
    if let Some(name) = copy.as_deref().and_then(Path::file_name) {
        let name = name.to_string_lossy();
        notice(format!("{what} 파일을 읽지 못해 원래 파일을 ‘{name}’로 보관하고 새로 시작했어요."));
    }
}

/// The calendar as it is on disk.
pub fn state() -> Arc<State> {
    SHELL.with(|s| s.try_borrow().ok().and_then(|s| s.as_ref().map(|s| s.state.clone()))).unwrap_or_default()
}
pub fn dir() -> PathBuf {
    with(|s| s.dir.clone()).unwrap_or_default()
}
pub fn automated() -> bool {
    with(|s| s.automated).unwrap_or(true)
}

pub fn start(hwnd: HWND, dir: &Path, state: Arc<State>, automated: bool, fresh: bool) {
    let created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    let shell = Shell {
        dir: dir.to_owned(),
        hotkey: state.settings.hotkey.clone(),
        state,
        alarms: Alarms::open(dir),
        next_check: None,
        hotkey_error: None,
        automated,
        tray: false,
        taskbar_created: created,
        _focus: Timer::every(5000, || {
            if focus::expired() {
                focus::stop();
            }
        }),
    };
    SHELL.with(|s| s.replace(Some(shell)));
    with(|s| {
        s.tray = tray(hwnd, NIM_ADD, &tray_title());
        let hotkey = s.hotkey.clone();
        s.hotkey_error = register(&hotkey, HOTKEY).err().map(|e| e.message);
        s.next_check = Some(Timer::once(10_000, || check_alarms(epoch_ms())));
    });
    instance::serve(dir, |command| {
        let run: fn() = match command {
            "show" => host::show,
            "widget" => widget::show,
            "exit" => quit,
            "restart" => restart,
            _ => return false,
        };
        host::run_across(run);
        true
    });
    widget::start(dir);
    notes::start(dir);
    pets::start(dir, fresh);
    // Reminders from before that were not seen yet.
    route(false, false);
}

pub fn stop() {
    let shell = SHELL.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.take()));
    pets::stop();
    alarms::stop();
    widget::stop();
    notes::stop();
    crate::panel::hide_tip();
    let _ = unsafe { UnregisterHotKey(Some(host::window()), HOTKEY) };
    if shell.is_some_and(|s| s.tray) {
        tray(host::window(), NIM_DELETE, "");
    }
}

pub fn quit() {
    host::quit(host::window());
}
pub fn restart() {
    let mut args: Vec<std::ffi::OsString> = vec!["--data-dir".into(), dir().into()];
    if automated() {
        // A test looks after its own process.
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        quit();
        // The new one waits for the lock of this one, which is about to end.
        args.push("--wait".into());
        let folder = exe.parent().map(Path::to_owned).unwrap_or_default();
        let _ = std::process::Command::new(&exe).args(args).current_dir(folder).spawn();
    }
}

/// The calendar was saved.
pub fn changed(before: &Arc<State>, after: &Arc<State>) {
    with(|s| {
        s.state = after.clone();
        s.alarms.changed(after);
    });
    if before.settings != after.settings {
        let current = with(|s| s.hotkey.clone());
        if current.is_some_and(|h| h != after.settings.hotkey) {
            let _ = set_hotkey(&after.settings.hotkey);
        }
        crate::text::configure(&after.settings);
        alarms::changed();
        notes::changed();
        pets::appearance_changed();
    }
    widget::changed();
    pets::calendar_changed(before, after);
    route(false, false);
    with(|s| s.next_check = Some(Timer::once(10, || check_alarms(epoch_ms()))));
}

// ---- Reminders ----
pub fn check_alarms(now: i64) {
    let Some(fresh) = with(|s| {
        let check = s.alarms.check(&s.state, now);
        if let Some(problem) = s.alarms.problem.take() {
            log(&format!("notifications.json: {problem}"));
        }
        s.next_check = Some(Timer::once(check.wait as u32, || check_alarms(epoch_ms())));
        check.fresh
    }) else {
        // Busy for a moment.
        return timer::after(100, move || check_alarms(epoch_ms()));
    };
    if fresh.is_empty() {
        return;
    }
    // A pet telling it is enough; otherwise the window shows it too.
    if !(pets::can_notify() && state().settings.desktop_popups) {
        for a in &fresh {
            let (title, body) = (a.title.clone(), a.body.clone());
            host::send(move |app| app.reminder(&title, &body));
        }
    }
    route(true, false);
}

/// Shows the reminders that wait, on a pet or in the window for them.
pub fn route(sound: bool, force: bool) {
    let Some((pending, settings, automated)) = with(|s| (s.alarms.pending(), s.state.settings.clone(), s.automated)) else { return };
    let show = !pending.is_empty() && (settings.desktop_popups || force);
    let by_pet = pets::can_notify();
    let (to_pet, to_window) = match (show, by_pet) {
        (true, true) => (pending, Vec::new()),
        (true, false) => (Vec::new(), pending),
        _ => (Vec::new(), Vec::new()),
    };
    pets::alarms(to_pet);
    alarms::show(to_window);
    if show && sound && settings.notification_sound && !automated {
        let _ = unsafe { PlaySoundW(PCWSTR(assets::sound().as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
    }
}

pub fn test_alarm() {
    with(|s| {
        let sound = s.state.settings.notification_sound;
        s.alarms.test(new_id().replace('-', ""), epoch_ms(), today().key(), sound);
    });
    route(true, true);
}
pub fn acknowledge(id: Option<&str>) {
    with(|s| s.alarms.acknowledge(id));
    route(false, true);
}
pub fn snooze(id: &str, minutes: i64) {
    with(|s| {
        s.alarms.snooze(id, minutes, epoch_ms());
        s.next_check = Some(Timer::once(10, || check_alarms(epoch_ms())));
    });
    route(false, true);
}
pub fn open_alarm(a: &Alarm) {
    acknowledge(Some(&a.id));
    open(if a.event_id.is_empty() { None } else { Some(Goto::Event(a.event_id.clone(), a.start_date.clone())) });
}

/// Brings the calendar to the front, at some place in it.
pub fn open(to: Option<Goto>) {
    host::run_soon(move || {
        host::show();
        if let Some(to) = to {
            host::send(move |app| app.go_to(to));
        }
    });
}

// ---- The shortcut ----
fn register(h: &Hotkey, id: i32) -> Result<()> {
    if !h.enabled {
        return Ok(());
    }
    let modifiers = HOT_KEY_MODIFIERS(h.modifiers as u32) | MOD_NOREPEAT;
    unsafe { RegisterHotKey(Some(host::window()), id, modifiers, h.key as u32) }.map_err(|_| AppError::new(422, TAKEN))
}

/// Whether no other program uses a shortcut.
pub fn hotkey_free(h: &Hotkey) -> bool {
    let free = register(h, HOTKEY + 1).is_ok();
    let _ = unsafe { UnregisterHotKey(Some(host::window()), HOTKEY + 1) };
    free
}

/// Uses another shortcut; the old one stays when that is taken.
pub fn set_hotkey(h: &Hotkey) -> Result<()> {
    rules::validate_hotkey(h)?;
    with(|s| {
        let _ = unsafe { UnregisterHotKey(Some(host::window()), HOTKEY) };
        let result = register(h, HOTKEY);
        if result.is_ok() {
            (s.hotkey, s.hotkey_error) = (h.clone(), None);
        } else {
            let old = s.hotkey.clone();
            s.hotkey_error = register(&old, HOTKEY).err().map(|e| e.message);
        }
        result
    })
    .unwrap_or(Ok(()))
}

/// What the settings say about the shortcut, and whether something is wrong with it.
pub fn hotkey_words() -> (String, bool) {
    with(|s| match &s.hotkey_error {
        Some(e) => (e.clone(), true),
        None if s.hotkey.enabled => (format!("사용 중 · {}", rules::hotkey_label(&s.hotkey)), false),
        None => ("창 단축키가 꺼져 있습니다.".into(), false),
    })
    .unwrap_or_default()
}
pub fn hotkey_status() -> Value {
    with(|s| {
        json!({"available": true, "active": s.hotkey.enabled && s.hotkey_error.is_none(), "error": s.hotkey_error,
            "label": rules::hotkey_label(&s.hotkey), "pid": std::process::id(), "tray": s.tray, "windowReady": true})
    })
    .unwrap_or_default()
}

/// Hides the calendar when it is in front, else shows it.
fn toggle() {
    let hwnd = host::window();
    let front = unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && GetForegroundWindow() == hwnd };
    if front {
        host::with(|app| app.hide());
    } else {
        host::show();
    }
}

// ---- Tray ----
fn tray(hwnd: HWND, what: NOTIFY_ICON_MESSAGE, title: &str) -> bool {
    let mut about = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        ..Default::default()
    };
    let units: Vec<u16> = title.encode_utf16().take(about.szTip.len() - 1).collect();
    about.szTip[..units.len()].copy_from_slice(&units);
    unsafe {
        let module: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let side = GetSystemMetrics(SM_CXSMICON);
        let icon = LoadImageW(Some(module), PCWSTR(1 as _), IMAGE_ICON, side, side, LR_SHARED).unwrap_or_default();
        about.hIcon = HICON(icon.0);
        Shell_NotifyIconW(what, &about).as_bool()
    }
}

pub fn tray_title() -> String {
    if focus::active() {
        format!("펫 캘린더 · 집중 중 ({}까지)", focus::until())
    } else {
        identity::NAME.into()
    }
}

fn tray_menu() -> Menu {
    let pets = pets::status();
    let mut kinds = Menu::new();
    for (id, name) in petcalendar_core::pets::SPECIES.into_iter().chain([("random", "랜덤")]) {
        kinds = kinds.item(name, move || {
            if let Err(e) = pets::spawn(id) {
                log(&e.message);
            }
        });
    }
    let on = pets.enabled;
    let pet_menu = Menu::new()
        .check("데스크톱 펫 사용", on, move || {
            if let Err(e) = pets::enable(!on) {
                log(&e.message);
            }
        })
        .sub_choice("펫 추가하기", false, on, kinds)
        .choice("펫 바닥으로 데려오기", false, on, pets::home);
    Menu::new()
        .item("캘린더 열기", host::show)
        .item("다가오는 7일", || open(Some(Goto::Upcoming)))
        .item("중요한 일정 · D-day", || open(Some(Goto::Dday)))
        .item("스티커 메모", || notes::request(None))
        .line()
        .check("바탕화면 위젯", widget::settings().enabled, widget::toggle)
        .sub("데스크톱 펫", pet_menu)
        .sub_choice("집중 모드", focus::active(), true, focus::menu())
        .line()
        .item("재시작", restart)
        .item("완전 종료", quit)
}

/// Focus mode was switched on or off.
pub fn focus_changed() {
    let on = focus::active();
    with(|s| {
        if s.tray {
            tray(host::window(), NIM_MODIFY, &tray_title());
        }
    });
    pets::focus(on);
    host::send(move |app| {
        app.view.focus_on = on;
        app.invalidate_all();
        if on {
            let detail = format!("{}까지 펫은 낮잠을 자고 잡담을 쉬어요. 일정 알림은 그대로 와요.", focus::until());
            app.say("집중 모드를 시작했어요", &detail);
        } else {
            app.say("집중 모드가 끝났어요", "펫들이 다시 일어났어요.");
        }
    });
}

/// Messages of the main window that belong here.
pub fn message(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_HOTKEY if w.0 == HOTKEY as usize => toggle(),
        WM_TRAY => match (l.0 & 0xffff) as u32 {
            WM_LBUTTONDBLCLK => host::show(),
            WM_RBUTTONUP => tray_menu().show_at_pointer(),
            _ => {}
        },
        // The clock jumped, by hand or by sleeping.
        WM_POWERBROADCAST if matches!(w.0 as u32, PBT_APMRESUMEAUTOMATIC | PBT_APMSUSPEND) => {
            let awake = w.0 as u32 == PBT_APMRESUMEAUTOMATIC;
            pets::suspend(!awake);
            if awake {
                check_alarms(epoch_ms());
            }
            return Some(LRESULT(1));
        }
        WM_TIMECHANGE => {
            pets::suspend(false);
            check_alarms(epoch_ms());
        }
        _ if msg != 0 && Some(msg) == with(|s| s.taskbar_created) => {
            // Explorer started again.
            with(|s| s.tray = tray(hwnd, NIM_ADD, &tray_title()));
        }
        _ => return None,
    }
    Some(LRESULT(0))
}

/// For tests.
pub fn inspect() -> Value {
    let (pending, sounds) = with(|s| (json!(s.alarms.pending()), s.alarms.sounds)).unwrap_or_default();
    json!({"tray": with(|s| s.tray), "applicationId": identity::APP_ID, "pending": pending, "soundBatches": sounds,
        "popupVisible": alarms::visible(), "popupWindow": alarms::window()})
}

// ---- Whole-app backup ----
pub fn backup() -> Value {
    json!({"version": 1, "calendar": &*state(), "pets": pets::backup(), "widget": widget::backup_settings(),
        "notes": notes::backup(), "diary": pets::diary()})
}

/// Puts everything of a backup in place, or leaves everything as it was. Nothing may be borrowed.
pub fn restore(body: &Value, revision: i64, done: impl FnOnce(Result<()>) + 'static) {
    let checked = (|| {
        if ["calendar", "pets", "widget"].iter().any(|k| !body[*k].is_object()) {
            return Err(AppError::new(400, "통합 백업 파일을 확인해 주세요."));
        }
        let mut calendar = rules::validate_value(&body["calendar"])?;
        calendar.revision = revision;
        let part = |key: &str| body.get(key).filter(|v| !v.is_null());
        Ok((
            calendar,
            pets::check_backup(&body["pets"])?,
            widget::check_backup(&body["widget"])?,
            part("notes").map(notes::check_backup).transpose()?,
            part("diary").map(petcalendar_core::pets::DiaryBook::from_backup).transpose()?,
        ))
    })();
    let (calendar, new_pets, new_widget, new_notes, new_diary) = match checked {
        Ok(parts) => parts,
        Err(e) => return done(Err(e)),
    };
    if revision != state().revision {
        let message = "다른 창에서 일정이 변경되었습니다. 최신 내용을 불러온 뒤 다시 복원해 주세요.";
        return done(Err(AppError::new(409, message)));
    }
    let (old_pets, old_widget, old_notes, old_diary) = (pets::backup(), widget::backup_settings(), notes::backup(), pets::diary());
    let (with_notes, with_diary) = (new_notes.is_some(), new_diary.is_some());
    let back = move |error: AppError| {
        let mut failed = Vec::new();
        let mut undo = |result: Result<()>| failed.extend(result.err().map(|e| e.message));
        if with_notes {
            undo(notes::replace(old_notes));
        }
        if with_diary {
            undo(pets::restore_diary(old_diary));
        }
        undo(pets::restore(old_pets));
        widget::restore(old_widget);
        let what = if failed.is_empty() {
            format!("백업을 복원하지 못해 원래 기록을 그대로 두었어요. {}", error.message)
        } else {
            format!("백업을 복원하지 못했고 일부를 되돌리지 못했어요: {} {}", failed.join(" "), error.message)
        };
        AppError::new(error.status, what)
    };
    let placed = new_notes
        .map_or(Ok(()), notes::replace)
        .and_then(|()| new_diary.map_or(Ok(()), pets::restore_diary))
        .and_then(|()| pets::restore(new_pets));
    if let Err(e) = placed {
        return done(Err(back(e)));
    }
    widget::restore(new_widget);
    host::with(move |app| {
        app.replace(
            calendar,
            Box::new(move |app, result| {
                app.later(move || done(result.map_err(back)));
            }),
        );
    });
}

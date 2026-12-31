//! What the installer asks of the calendar, and removing it. The installer puts the files in place; what
//! touches records, shortcuts and earlier versions is done here, where it can be tested.
use crate::identity::{self, NAME, OFFICIAL, UNINSTALL_KEY};
use crate::text::wide;
use crate::update::{registered, same_path, version_text};
use crate::{assets, instance, shell};
use petcalendar_core::store::{read, to_json, write_atomic};
use petcalendar_core::{AppError, Result};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::core::{w, Interface, GUID, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};
use windows::Win32::System::SystemInformation::GetSystemTime;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const EXE: &str = "PetCalendar.exe";
/// The files beside the exe.
const LICENSES: [&str; 3] = ["EMOJI-LICENSE.md", "FONT-LICENSE.md", "LIBRARY-LICENSES.md"];
/// Files only 4.x and earlier had. The installer removes them; so does removing the calendar.
const EARLIER: [&str; 16] = [
    "PetCalendar.exe.config",
    "RemovePetCalendar.exe",
    "calendar.ico",
    "notification.wav",
    "public\\index.html",
    "public\\app.mjs",
    "public\\model.mjs",
    "public\\styles.css",
    "public\\icon.svg",
    "public\\holidays.json",
    "public\\tour-cat.png",
    "webview2\\Microsoft.Web.WebView2.Core.dll",
    "webview2\\Microsoft.Web.WebView2.WinForms.dll",
    "webview2\\WebView2Loader.dll",
    "webview2\\LICENSE.txt",
    "webview2\\source.json",
];

fn io(error: std::io::Error) -> AppError {
    AppError::new(500, error.to_string())
}
fn failed<T>(message: &str) -> Result<T> {
    Err(AppError::new(500, message))
}

/// Does what was asked for and returns the exit code. None when the calendar should open.
pub fn run(options: &HashMap<String, String>, dir: &Path) -> Option<i32> {
    let has = |name: &str| options.contains_key(name);
    let done = if has("prepare-install") {
        prepare(dir)
    } else if has("rollback-install") {
        rollback(dir)
    } else if has("validate-install") {
        validate(&root())
    } else if has("stop-for-uninstall") {
        instance::stop_running(dir)
    } else if let Some(old) = options.get("finish-display-rename") {
        finish_rename(old, &root())
    } else if has("finish-brand-upgrade") {
        finish_brand(&root(), dir)
    } else if has("uninstall") {
        // Windows runs this without the data folder; the installer wrote it down.
        let silent = std::env::args().any(|a| a.eq_ignore_ascii_case("/S"));
        let done = uninstall(silent);
        if let (Err(error), false) = (&done, silent) {
            say(&error.message, MB_ICONERROR);
        }
        return Some(i32::from(done.is_err()));
    } else {
        return None;
    };
    let Err(error) = done else { return Some(0) };
    if has("silent") {
        use std::io::Write;
        let _ = fs::create_dir_all(dir);
        let log = fs::OpenOptions::new().append(true).create(true).open(dir.join("installer-errors.log"));
        let _ = log.and_then(|mut log| writeln!(log, "{}", error.message));
    } else {
        say(&error.message, MB_ICONERROR);
    }
    Some(1)
}

fn say(message: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let title = wide(NAME);
    unsafe { MessageBoxW(None, PCWSTR(wide(message).as_ptr()), PCWSTR(title.as_ptr()), style) }
}

/// Where this exe is.
fn root() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    exe.parent().map(Path::to_owned).unwrap_or_default()
}

fn known(folder: &GUID) -> Option<PathBuf> {
    unsafe {
        let text = SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None).ok()?;
        let path = text.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(text.0.cast()));
        path
    }
}
/// The shortcuts an upgrade must not lose, by the names 4.x keeps them under.
fn shortcuts() -> [(&'static str, Option<PathBuf>); 2] {
    let link = |folder| known(folder).map(|f| f.join(format!("{NAME}.lnk")));
    [("DesktopDirectory", link(&FOLDERID_Desktop)), ("Startup", link(&FOLDERID_Startup))]
}

// ---- Upgrading ----

/// Closes the running calendar and keeps copies of what the upgrade could harm.
fn prepare(dir: &Path) -> Result<()> {
    instance::stop_running(dir)?;
    prepare_brand(dir)?;
    fs::create_dir_all(dir).map_err(io)?;
    let calendar = dir.join("calendar.json");
    let backups = dir.join("backups");
    if calendar.exists() {
        read(&calendar)?;
    }
    let mut kept = BTreeMap::new();
    if same_path(dir, &identity::default_data()) {
        for (name, link) in shortcuts() {
            if let Some(link) = link.filter(|l| l.exists()) {
                let copy = dir.join(format!("upgrade-{name}.lnk"));
                fs::copy(&link, &copy).map_err(io)?;
                kept.insert(name, copy);
            }
        }
    }
    fs::create_dir_all(&backups).map_err(io)?;
    if calendar.exists() {
        let t = unsafe { GetSystemTime() };
        let (day, time) =
            (format!("{:04}{:02}{:02}", t.wYear, t.wMonth, t.wDay), format!("{:02}{:02}{:02}", t.wHour, t.wMinute, t.wSecond));
        fs::copy(&calendar, backups.join(format!("calendar-upgrade-{day}{time}{:03}.json", t.wMilliseconds))).map_err(io)?;
    }
    write_atomic(&dir.join("upgrade-rollback.json"), &to_json(&kept), None).map_err(io)
}

/// Puts the shortcuts back after an upgrade that failed.
fn rollback(dir: &Path) -> Result<()> {
    let Ok(text) = fs::read_to_string(dir.join("upgrade-rollback.json")) else { return Ok(()) };
    let kept: BTreeMap<String, PathBuf> = serde_json::from_str(&text).map_err(|e| AppError::new(500, e.to_string()))?;
    for (name, link) in shortcuts() {
        if let (Some(copy), Some(link)) = (kept.get(name), link) {
            fs::copy(copy, link).map_err(io)?;
        }
    }
    Ok(())
}

/// Whether the files arrived whole.
fn validate(root: &Path) -> Result<()> {
    if let Some(missing) = [EXE].iter().chain(&LICENSES).find(|f| !root.join(f).exists()) {
        return failed(&format!("설치 파일이 없습니다: {missing}"));
    }
    for (zip, what) in [(assets::PETS, "동물"), (assets::EMOJI, "이모지"), (assets::FONTS, "글꼴")] {
        if let Some(name) = zip.broken() {
            return failed(&format!("{what} 리소스를 읽지 못했습니다: {name}"));
        }
    }
    Ok(())
}

/// Removes the shortcuts of the time the calendar was called 업무 캘린더, when they lead to this one.
fn finish_rename(old: &str, root: &Path) -> Result<()> {
    if old != "업무 캘린더" && old != "업무 캘린더 QA" {
        return Ok(());
    }
    let programs = known(&FOLDERID_Programs).map(|p| p.join(old));
    for folder in [known(&FOLDERID_Desktop), known(&FOLDERID_Startup), programs].into_iter().flatten() {
        let link = folder.join(format!("{old}.lnk"));
        if link.exists() && target(&link).is_some_and(|t| same_path(&t, &root.join(EXE))) {
            fs::remove_file(link).map_err(io)?;
        }
    }
    Ok(())
}

/// What a shortcut opens.
fn target(link: &Path) -> Option<PathBuf> {
    let path = wide(&link.to_string_lossy());
    unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        shell.cast::<IPersistFile>().ok()?.Load(PCWSTR(path.as_ptr()), STGM_READ).ok()?;
        let mut text = [0u16; 1024];
        shell.GetPath(&mut text, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32).ok()?;
        let end = text.iter().position(|c| *c == 0)?;
        (end > 0).then(|| PathBuf::from(String::from_utf16_lossy(&text[..end])))
    }
}

// ---- Versions 1 and 2, called WorkCalendar ----

const OLD_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\WorkCalendarDesktop";
const OLD_FILES: [&str; 15] = [
    "WorkCalendar.exe",
    "WorkCalendar.exe.config",
    "RemoveWorkCalendar.exe",
    "calendar.ico",
    "notification.wav",
    "public\\index.html",
    "public\\app.mjs",
    "public\\model.mjs",
    "public\\styles.css",
    "public\\icon.svg",
    "webview2\\Microsoft.Web.WebView2.Core.dll",
    "webview2\\Microsoft.Web.WebView2.WinForms.dll",
    "webview2\\WebView2Loader.dll",
    "webview2\\LICENSE.txt",
    "webview2\\source.json",
];

/// Brings the records of version 2 along, once. Only the official calendar takes them.
pub fn prepare_brand(dir: &Path) -> Result<()> {
    if !OFFICIAL {
        return Ok(());
    }
    let old = identity::local().join(instance::LEGACY);
    if !same_path(dir, &identity::default_data()) {
        // A folder the user chose stays where it is.
        return instance::stop(instance::LEGACY, dir);
    }
    if !old.exists() {
        return Ok(());
    }
    instance::stop(instance::LEGACY, &old.join("data"))?;
    if dir.join("calendar.json").exists() {
        return Ok(());
    }
    move_home(&old, &identity::home())
}

fn is_empty(folder: &Path) -> bool {
    fs::read_dir(folder).is_ok_and(|mut f| f.next().is_none())
}

/// Tries again for a while: a virus scanner may still hold a file.
fn patiently(work: impl Fn() -> std::io::Result<()>) -> Result<()> {
    for _ in 0..29 {
        if work().is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    work().map_err(io)
}

fn move_home(from: &Path, to: &Path) -> Result<()> {
    if !from.exists() {
        return Ok(());
    }
    if to.exists() {
        if !is_empty(to) {
            return failed("새 캘린더 저장 폴더에 기록이 있어 기존 기록을 덮어쓰지 않았습니다.");
        }
        fs::remove_dir(to).map_err(io)?;
    }
    patiently(|| fs::rename(from, to))
}

/// Removes files and the folders they leave empty.
fn remove(root: &Path, files: &[&str]) -> Result<()> {
    for file in files.iter().map(|f| root.join(f)) {
        patiently(|| if file.exists() { fs::remove_file(&file) } else { Ok(()) })?;
    }
    for folder in [root.join("public"), root.join("webview2"), root.to_owned()] {
        if is_empty(&folder) {
            fs::remove_dir(&folder).map_err(io)?;
        }
    }
    Ok(())
}

fn forget(key: &str) -> Result<()> {
    let key = wide(key);
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr())) }.ok().map_err(|e| AppError::new(500, e.message()))
}

/// Takes the program files of version 2 away, with a copy beside the records.
fn finish_brand(root: &Path, dir: &Path) -> Result<()> {
    if !OFFICIAL {
        return Ok(());
    }
    if !registered(UNINSTALL_KEY, w!("InstallLocation")).is_some_and(|r| same_path(Path::new(&r), root)) {
        return failed("새 캘린더의 설치 정보를 확인하지 못했습니다.");
    }
    if registered(OLD_KEY, w!("DisplayName")).is_none() && registered(OLD_KEY, w!("InstallLocation")).is_none() {
        return Ok(());
    }
    let Some(old) = registered(OLD_KEY, w!("InstallLocation")).map(PathBuf::from).filter(|p| p.is_absolute() && !same_path(p, root)) else {
        return failed("이전 설치 폴더를 확인하지 못했습니다.");
    };
    let exe = old.join(OLD_FILES[0]);
    if exe.exists() && version_text(&exe, "ProductName").as_deref() != Some(instance::LEGACY) {
        return failed("이전 캘린더 파일이 일치하지 않아 정리를 중단했습니다.");
    }
    let backup = dir.parent().unwrap_or(dir).join("brand-upgrade-backup").join("previous-app");
    for file in OLD_FILES.iter().filter(|f| old.join(f).exists()) {
        let copy = backup.join(file);
        fs::create_dir_all(copy.parent().unwrap_or(&backup)).map_err(io)?;
        fs::copy(old.join(file), copy).map_err(io)?;
    }
    remove(&old, &OLD_FILES)?;
    forget(OLD_KEY)
}

// ---- Removing ----

/// Takes the installed calendar off this PC. Records and backups stay.
fn uninstall(silent: bool) -> Result<()> {
    let Some(place) = registered(UNINSTALL_KEY, w!("InstallLocation")) else { return Ok(()) };
    let Some(data) = registered(UNINSTALL_KEY, w!("DataDir")).filter(|d| !d.is_empty() && !place.is_empty()) else {
        return failed("설치 정보를 읽지 못했습니다.");
    };
    let root = root();
    if !same_path(Path::new(&place), &root) {
        return failed("설치 폴더의 제거 프로그램을 실행해 주세요.");
    }
    let question = format!("{NAME}를 제거할까요?\n일정·할 일·설정과 백업은 보존됩니다.");
    if !silent && say(&question, MB_YESNO | MB_ICONQUESTION) != IDYES {
        return Ok(());
    }
    instance::stop_running(Path::new(&data))?;
    step_aside(&root)?;

    let programs = known(&FOLDERID_Programs).map(|p| p.join(NAME));
    let started = programs.as_ref().map(|p| p.join(format!("{NAME}.lnk")));
    for link in shortcuts().into_iter().map(|s| s.1).chain([started]).flatten() {
        // A shortcut of the same name that leads elsewhere is not ours.
        if target(&link).is_some_and(|t| same_path(&t, &root.join(EXE))) {
            let _ = fs::remove_file(link);
        }
    }
    let _ = programs.map(fs::remove_dir);
    // Fonts and installers this or an earlier version put there.
    let (fonts, updates) = (identity::home().join("fonts"), identity::home().join("updates"));
    let ours = |f: &Path| {
        f.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            ["Jua-Regular.ttf", "SDChildfundkorea.ttf", "SDChildfundkorea-Compact.ttf"].contains(&n)
                || n.starts_with("PetCalendar-Setup-") && n.ends_with(".exe")
        })
    };
    for folder in [fonts, updates] {
        for file in fs::read_dir(&folder).into_iter().flatten().flatten().map(|f| f.path()).filter(|f| ours(f)) {
            let _ = fs::remove_file(file);
        }
        let _ = fs::remove_dir(folder);
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    forget(UNINSTALL_KEY)?;
    let files: Vec<&str> = LICENSES.iter().chain(&EARLIER).copied().collect();
    remove(&root, &files)?;
    if !silent {
        say(&format!("{NAME}를 제거했습니다. 일정과 백업은 그대로 있습니다."), MB_ICONINFORMATION);
    }
    Ok(())
}

/// Windows does not delete a running exe but lets it be moved, so this one goes to the folder for
/// temporary files, from where Windows cleans it up. The next installation does so too.
fn step_aside(root: &Path) -> Result<()> {
    let name = format!("PetCalendar-removed-{}.exe", petcalendar_core::store::new_id());
    let exe = root.join(EXE);
    if fs::rename(&exe, std::env::temp_dir().join(&name)).is_ok() {
        return Ok(());
    }
    // Another drive.
    let beside = root.parent().unwrap_or(root).join(".PetCalendarMaintenance");
    fs::create_dir_all(&beside).map_err(io)?;
    fs::rename(&exe, beside.join(name)).map_err(io)
}

/// Shows the licenses of what is inside the exe, for the portable version that comes alone.
pub fn show_licenses() {
    let text = concat!(
        include_str!("../../../desktop/EMOJI-LICENSE.md"),
        "\n\n",
        include_str!("../../../desktop/FONT-LICENSE.md"),
        "\n\n",
        include_str!("../../installer/LIBRARY-LICENSES.md")
    );
    let file = std::env::temp_dir().join("PetCalendar-licenses.txt");
    if fs::write(&file, format!("\u{feff}{}", text.replace('\r', "").replace('\n', "\r\n"))).is_ok() {
        let file = wide(&file.to_string_lossy());
        unsafe { ShellExecuteW(Some(HWND::default()), w!("open"), PCWSTR(file.as_ptr()), None, None, SW_SHOWNORMAL) };
    } else {
        shell::log("licenses could not be written");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("petcalendar-setup-{name}-{}", petcalendar_core::store::new_id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn records_of_version_2_move_and_never_overwrite() {
        let dir = folder("brand");
        let (old, new) = (dir.join("previous"), dir.join("current"));
        fs::create_dir_all(old.join("data")).unwrap();
        let names = ["calendar.json", "pets.json", "widget.json", "notifications.json"];
        for name in names {
            fs::write(old.join("data").join(name), format!("원본 {name}")).unwrap();
        }
        move_home(&old, &new).unwrap();
        assert!(!old.exists());
        for name in names {
            assert_eq!(fs::read_to_string(new.join("data").join(name)).unwrap(), format!("원본 {name}"));
        }
        move_home(&old, &new).unwrap();
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("old"), "old").unwrap();
        assert!(move_home(&old, &new).is_err());
        assert!(old.join("old").exists() && new.join("data").join("calendar.json").exists());
        let empty = dir.join("empty");
        fs::create_dir_all(&empty).unwrap();
        move_home(&old, &empty).unwrap();
        assert_eq!(fs::read_to_string(empty.join("old")).unwrap(), "old");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_upgrade_keeps_a_copy_and_refuses_broken_records() {
        let dir = folder("prepare");
        prepare(&dir).unwrap();
        assert_eq!(fs::read_to_string(dir.join("upgrade-rollback.json")).unwrap(), "{}");
        let calendar = to_json(&petcalendar_core::model::State::default());
        fs::write(dir.join("calendar.json"), &calendar).unwrap();
        prepare(&dir).unwrap();
        let copies: Vec<_> = fs::read_dir(dir.join("backups")).unwrap().flatten().collect();
        assert_eq!(copies.len(), 1);
        let name = copies[0].file_name().into_string().unwrap();
        assert!(name.starts_with("calendar-upgrade-") && name.len() == "calendar-upgrade-.json".len() + 17, "{name}");
        assert_eq!(fs::read_to_string(copies[0].path()).unwrap(), calendar);
        rollback(&dir).unwrap();
        fs::write(dir.join("calendar.json"), "{").unwrap();
        assert!(prepare(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_our_files_are_removed() {
        let dir = folder("remove");
        fs::create_dir_all(dir.join("public")).unwrap();
        for name in ["calendar.ico", "public\\app.mjs", "mine.txt"] {
            fs::write(dir.join(name), "x").unwrap();
        }
        remove(&dir, &EARLIER).unwrap();
        assert!(!dir.join("calendar.ico").exists() && !dir.join("public").exists() && dir.join("mine.txt").exists());
        fs::remove_file(dir.join("mine.txt")).unwrap();
        remove(&dir, &EARLIER).unwrap();
        assert!(!dir.exists());
    }

    #[test]
    fn a_missing_file_is_noticed() {
        let dir = folder("validate");
        assert!(validate(&dir).unwrap_err().message.contains(EXE));
        for name in [EXE].iter().chain(&LICENSES) {
            fs::write(dir.join(name), "x").unwrap();
        }
        validate(&dir).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
}

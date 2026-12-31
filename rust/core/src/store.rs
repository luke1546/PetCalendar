//! calendar.json on disk: atomic saves, automatic backups and recovery.
use crate::date::Moment;
use crate::model::State;
use crate::rules;
use crate::zone::{epoch_ms, iso_utc, now_local};
use crate::{AppError, Result};
use std::fs;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS};

/// Automatic backups kept.
const BACKUPS: usize = 30;

pub struct Store {
    pub dir: PathBuf,
    pub file: PathBuf,
    current: Arc<State>,
}

impl Store {
    pub fn open(dir: &Path) -> Result<Store> {
        let file = dir.join("calendar.json");
        fs::create_dir_all(dir.join("backups")).map_err(|e| AppError::new(500, e.to_string()))?;
        let current = if file.exists() {
            read(&file).map_err(|e| {
                let place = file.display();
                AppError::new(500, format!("저장 파일을 읽지 못했습니다. 원본을 보존했습니다.\n{place}\n{e}"))
            })?
        } else {
            let state = State::default();
            write_atomic(&file, &to_json(&state), None).map_err(|e| AppError::new(500, e.to_string()))?;
            state
        };
        Ok(Store { dir: dir.to_owned(), file, current: Arc::new(current) })
    }

    pub fn snapshot(&self) -> Arc<State> {
        self.current.clone()
    }

    /// Saves a checked state that was made from the current revision. The previous file becomes the
    /// newest automatic backup.
    pub fn save(&mut self, mut next: State) -> Result<Arc<State>> {
        if next.revision != self.current.revision {
            return Err(AppError::new(409, "다른 창에서 일정이 변경되었습니다. 최신 내용을 불러온 뒤 다시 저장해 주세요."));
        }
        let now = epoch_ms();
        next.revision += 1;
        next.updated_at = Some(iso_utc(now));
        let backups = self.dir.join("backups");
        let backup = backups.join(format!("calendar-{:010}-{now}.json", self.current.revision));
        write_atomic(&self.file, &to_json(&next), Some(&backup)).map_err(|e| AppError::new(500, e.to_string()))?;
        self.current = Arc::new(next);
        prune(&backups);
        Ok(self.current.clone())
    }
}

pub fn to_json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("the data model always serializes")
}

pub fn read(file: &Path) -> Result<State> {
    let bytes = fs::read(file).map_err(|e| AppError::new(500, e.to_string()))?;
    rules::validate(&String::from_utf8_lossy(&bytes))
}

/// Only the backups made by saving; upgrade and hand-made copies stay.
fn prune(backups: &Path) {
    let Ok(entries) = fs::read_dir(backups) else { return };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            let middle = n.strip_prefix("calendar-").and_then(|n| n.strip_suffix(".json"));
            middle.and_then(|m| m.split_once('-')).is_some_and(|(a, b)| digits(a) && digits(b))
        })
        .collect();
    names.sort();
    for old in &names[..names.len().saturating_sub(BACKUPS)] {
        let _ = fs::remove_file(backups.join(old));
    }
}

/// Replaces a file so that a crash or power loss leaves either the old or the new contents.
/// With `backup`, the old file is kept there.
pub fn write_atomic(path: &Path, text: &str, backup: Option<&Path>) -> std::io::Result<()> {
    replace(path, text.as_bytes(), backup)
}

pub fn write_bytes(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    replace(path, bytes, None)
}

fn replace(path: &Path, bytes: &[u8], backup: Option<&Path>) -> std::io::Result<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(format!(".{}.tmp", new_id().replace('-', "")));
    let temp = PathBuf::from(temp);
    let written = (|| {
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if !path.exists() {
            return fs::rename(&temp, path);
        }
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
        let (target, source, kept) = (wide(path), wide(&temp), backup.map(wide));
        let kept = kept.as_ref().map_or(PCWSTR::null(), |k| PCWSTR(k.as_ptr()));
        // A virus scanner or a sync program may hold the file for a moment.
        let mut tries = 0;
        loop {
            let (target, source) = (PCWSTR(target.as_ptr()), PCWSTR(source.as_ptr()));
            let result = unsafe { ReplaceFileW(target, source, kept, REPLACE_FILE_FLAGS(0), None, None) };
            let Err(_) = result else { return Ok(()) };
            let error = std::io::Error::last_os_error();
            // Access denied, in use, locked, and "the file to be replaced stays as it is".
            if tries == 15 || !matches!(error.raw_os_error(), Some(5 | 32 | 33 | 1175)) {
                return Err(error);
            }
            tries += 1;
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

/// A random version 4 UUID.
pub fn new_id() -> String {
    let mut b = [0u8; 16];
    let status = unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    assert!(status.is_ok(), "Windows did not provide random numbers");
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let hex: String = b.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// Copies an unreadable data file to `name.broken-date.json` before the app starts over.
pub fn preserve(path: &Path) -> Option<PathBuf> {
    let now = now_local();
    let stamp = format!("{}-{:02}{:02}{:02}", now.date().key().replace('-', ""), now.hour(), now.minute(), now.seconds() % 60);
    let extension = path.extension()?.to_string_lossy();
    let name = format!("{}.broken-{stamp}.{extension}", path.file_stem()?.to_string_lossy());
    let copy = path.with_file_name(name);
    fs::copy(path, &copy).ok()?;
    Some(copy)
}

/// An automatic backup that can be restored.
pub struct Candidate {
    pub path: PathBuf,
    pub when: Moment,
    pub events: usize,
    pub tasks: usize,
}

/// Readable automatic backups, newest first.
pub fn candidates(dir: &Path) -> Vec<Candidate> {
    let Ok(entries) = fs::read_dir(dir.join("backups")) else { return Vec::new() };
    let mut files: Vec<_> = entries
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with("calendar-") && name.ends_with(".json")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.0));
    let readable = files.into_iter().take(60).filter_map(|(modified, path)| {
        let state = read(&path).ok()?;
        let seconds = modified.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
        let when = crate::zone::Zone::local().from_utc(Moment(seconds));
        Some(Candidate { path, when, events: state.events.len(), tasks: state.tasks.len() })
    });
    readable.take(BACKUPS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Event, Task};

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("petcalendar-core-{name}-{}", new_id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn saves_keep_thirty_backups_and_reject_a_stale_revision() {
        let dir = folder("save");
        let mut store = Store::open(&dir).unwrap();
        fs::write(dir.join("backups/calendar-upgrade-20260101.json"), "{}").unwrap();
        for n in 0..35 {
            let mut next = (*store.snapshot()).clone();
            next.tasks = vec![Task { id: "t".into(), title: format!("할 일 {n}"), created_at: "x".into(), ..Task::default() }];
            store.save(next).unwrap();
        }
        assert_eq!(store.snapshot().revision, 35);
        assert_eq!(*Store::open(&dir).unwrap().snapshot(), *store.snapshot());
        assert_eq!(fs::read_dir(dir.join("backups")).unwrap().count(), 31);
        assert_eq!(candidates(&dir)[0].tasks, 1);
        let stale = State { revision: 3, ..State::default() };
        assert_eq!(store.save(stale).unwrap_err().status, 409);
        let leftovers = fs::read_dir(&dir).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "tmp"));
        assert_eq!(leftovers.count(), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_unreadable_file_is_never_overwritten() {
        let dir = folder("broken");
        fs::write(dir.join("calendar.json"), "{broken").unwrap();
        assert!(Store::open(&dir).is_err());
        assert_eq!(fs::read_to_string(dir.join("calendar.json")).unwrap(), "{broken");
        let copy = preserve(&dir.join("calendar.json")).unwrap();
        assert_eq!(fs::read_to_string(copy).unwrap(), "{broken");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn copying_a_state_shares_its_schedules() {
        let state = State { events: vec![Arc::new(Event::default())], ..State::default() };
        assert!(Arc::ptr_eq(&state.events[0], &state.clone().events[0]));
    }
}

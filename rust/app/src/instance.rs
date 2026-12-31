//! One calendar per data folder. A second start, the installer and the uninstaller talk to the running
//! one through a pipe, with the names 4.x uses.
use crate::text::wide;
use petcalendar_core::hash::sha256;
use petcalendar_core::{AppError, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;

/// The security identifier of the user.
fn sid() -> String {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return String::new();
        }
        let mut buffer = [0u64; 32];
        let mut size = 0;
        let got = GetTokenInformation(token, TokenUser, Some(buffer.as_mut_ptr().cast()), size_of_val(&buffer) as u32, &mut size);
        let _ = CloseHandle(token);
        let mut text = PWSTR::null();
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        if got.is_err() || ConvertSidToStringSidW(user.User.Sid, &mut text).is_err() {
            return String::new();
        }
        let sid = text.to_string().unwrap_or_default();
        LocalFree(Some(HLOCAL(text.0.cast())));
        sid
    }
}

/// The name 4.x and this version use, and the one version 2 had.
const PRODUCT: &str = "PetCalendar";
pub const LEGACY: &str = "WorkCalendar";

fn name(product: &str, dir: &Path) -> String {
    let full = std::path::absolute(dir).unwrap_or_else(|_| dir.to_owned());
    let folder = full.to_string_lossy().trim_end_matches('\\').to_uppercase();
    format!("{product}-{}", &sha256(format!("{}|{folder}", sid()).as_bytes()).to_uppercase()[..24])
}

/// Held while the calendar runs.
pub struct Instance(HANDLE);

impl Instance {
    /// None when a calendar with this folder is running.
    pub fn acquire(dir: &Path) -> Option<Instance> {
        Instance::of(PRODUCT, dir)
    }
    fn of(product: &str, dir: &Path) -> Option<Instance> {
        let name = wide(&format!("Local\\{}", name(product, dir)));
        unsafe {
            let mutex = CreateMutexW(None, true, PCWSTR(name.as_ptr())).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS && !matches!(WaitForSingleObject(mutex, 0), WAIT_OBJECT_0 | WAIT_ABANDONED) {
                let _ = CloseHandle(mutex);
                return None;
            }
            Some(Instance(mutex))
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

/// Reads one line from a pipe.
unsafe fn read_line(pipe: HANDLE) -> String {
    let mut line = Vec::new();
    while line.len() < 64 {
        let (mut byte, mut got) = ([0u8], 0);
        if ReadFile(pipe, Some(&mut byte), Some(&mut got), None).is_err() || got == 0 || byte[0] == b'\n' {
            break;
        }
        line.push(byte[0]);
    }
    String::from_utf8_lossy(&line).trim().trim_start_matches('\u{feff}').to_owned()
}

/// Asks the running calendar to do something. False when none answers in time.
pub fn control(dir: &Path, command: &str, ms: u64) -> bool {
    ask(PRODUCT, dir, command, ms)
}
fn ask(product: &str, dir: &Path, command: &str, ms: u64) -> bool {
    let path = wide(&format!("\\\\.\\pipe\\{}", name(product, dir)));
    let until = std::time::Instant::now() + Duration::from_millis(ms);
    unsafe {
        // The one that is asked may then come to the front.
        let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX);
        loop {
            let access = GENERIC_READ.0 | GENERIC_WRITE.0;
            let opened =
                CreateFileW(PCWSTR(path.as_ptr()), access, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None);
            if let Ok(pipe) = opened {
                let sent = WriteFile(pipe, Some(format!("{command}\r\n").as_bytes()), None, None).is_ok();
                let answer = if sent { read_line(pipe) } else { String::new() };
                let _ = CloseHandle(pipe);
                return answer == "ok";
            }
            if std::time::Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Asks the running calendar to exit and waits until it is gone.
pub fn stop_running(dir: &Path) -> Result<()> {
    stop(PRODUCT, dir)
}
pub fn stop(product: &str, dir: &Path) -> Result<()> {
    if Instance::of(product, dir).is_some() {
        return Ok(());
    }
    ask(product, dir, "exit", 500);
    for _ in 0..150 {
        if Instance::of(product, dir).is_some() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(AppError::new(500, "실행 중인 캘린더의 저장·종료를 완료하지 못했습니다."))
}

/// Answers other processes of this user until the app ends. `run` returns whether it knows a command.
pub fn serve(dir: &Path, run: impl Fn(&str) -> bool + Send + 'static) {
    let (path, dir): (Vec<u16>, PathBuf) = (wide(&format!("\\\\.\\pipe\\{}", name(PRODUCT, dir))), dir.to_owned());
    std::thread::spawn(move || unsafe {
        let _ = dir;
        let rules = wide(&format!("D:P(A;;GA;;;{})", sid()));
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        let made = ConvertStringSecurityDescriptorToSecurityDescriptorW(PCWSTR(rules.as_ptr()), SDDL_REVISION_1, &mut descriptor, None);
        let about = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let about = made.is_ok().then_some(&raw const about);
        loop {
            let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
            let pipe = CreateNamedPipeW(PCWSTR(path.as_ptr()), PIPE_ACCESS_DUPLEX, mode, PIPE_UNLIMITED_INSTANCES, 256, 256, 0, about);
            if pipe.is_invalid() {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            if ConnectNamedPipe(pipe, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED {
                let answer = if run(&read_line(pipe)) { "ok\r\n" } else { "unknown\r\n" };
                let _ = WriteFile(pipe, Some(answer.as_bytes()), None, None);
                let _ = FlushFileBuffers(pipe);
                let _ = DisconnectNamedPipe(pipe);
            }
            let _ = CloseHandle(pipe);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_runs_per_folder() {
        let dir = std::env::temp_dir().join(format!("petcalendar-one-{}", petcalendar_core::store::new_id()));
        assert_eq!(name(PRODUCT, &dir), name(PRODUCT, &PathBuf::from(format!("{}\\", dir.display()).to_lowercase())));
        let first = Instance::acquire(&dir).unwrap();
        let other = dir.clone();
        assert!(std::thread::spawn(move || Instance::acquire(&other).is_none()).join().unwrap());
        serve(&dir, |command| command == "show");
        assert!(control(&dir, "show", 1000) && !control(&dir, "dance", 1000));
        drop(first);
        assert!(!control(&dir.join("other"), "show", 0));
    }
}

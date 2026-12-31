//! New versions: looking for one, downloading its installer, checking it and running it.
use crate::identity::{self, UNINSTALL_KEY, VERSION};
use crate::text::wide;
use petcalendar_core::hash::sha256;
use std::fmt;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};

const REPOSITORY: &str = "/luke1546/PetCalendar/releases";
pub const PAGE: &str = "https://github.com/luke1546/PetCalendar/releases/latest";
const MOST: usize = 256 * 1024 * 1024;

type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let parts: Vec<u32> = text.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
        Some(Version(parts.try_into().ok()?))
    }
    pub fn current() -> Version {
        Version::parse(VERSION).expect("the package version has three parts")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Progress {
    Downloading(Option<u32>),
    Verifying,
    Installing,
}

/// Closes a WinHTTP handle.
struct Handle(*mut std::ffi::c_void);

impl Handle {
    fn new(handle: *mut std::ffi::c_void) -> Result<Handle> {
        if handle.is_null() {
            Err(windows::core::Error::from_win32().message())
        } else {
            Ok(Handle(handle))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// `https://host/path` in its parts, for the hosts releases come from.
fn split(address: &str) -> Result<(&str, &str)> {
    let rest = address.strip_prefix("https://").ok_or("릴리스 다운로드 주소를 확인하지 못했습니다.")?;
    let (host, _) = rest.split_once('/').ok_or("릴리스 다운로드 주소를 확인하지 못했습니다.")?;
    if !matches!(host, "github.com" | "release-assets.githubusercontent.com") {
        return Err("릴리스 다운로드 주소를 확인하지 못했습니다.".into());
    }
    Ok((host, &rest[host.len()..]))
}

struct Answer {
    status: u32,
    location: Option<String>,
    body: Vec<u8>,
}

/// One request, without following redirects. The body is read only when there is one to use.
fn get(address: &str, limit: usize, until: Instant, report: &mut dyn FnMut(Option<u32>)) -> Result<Answer> {
    let (host, path) = split(address)?;
    let problem = |e: windows::core::Error| e.message();
    let (agent, host, path) = (wide(&format!("PetCalendar/{VERSION}")), wide(host), wide(path));
    unsafe {
        let session = Handle::new(WinHttpOpen(PCWSTR(agent.as_ptr()), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 20_000).map_err(problem)?;
        let connection = Handle::new(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = WinHttpOpenRequest(connection.0, w!("GET"), PCWSTR(path.as_ptr()), None, None, std::ptr::null(), WINHTTP_FLAG_SECURE);
        let request = Handle::new(request)?;
        let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes();
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&never)).map_err(problem)?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(problem)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(problem)?;
        let number = |what: u32| {
            let (mut value, mut size) = (0u32, 4u32);
            let query = what | WINHTTP_QUERY_FLAG_NUMBER;
            WinHttpQueryHeaders(request.0, query, None, Some((&raw mut value).cast()), &mut size, std::ptr::null_mut()).ok().map(|()| value)
        };
        let status = number(WINHTTP_QUERY_STATUS_CODE).unwrap_or(0);
        let mut text = vec![0u16; 4096];
        let mut size = (text.len() * 2) as u32;
        let found =
            WinHttpQueryHeaders(request.0, WINHTTP_QUERY_LOCATION, None, Some(text.as_mut_ptr().cast()), &mut size, std::ptr::null_mut());
        let location = found.is_ok().then(|| String::from_utf16_lossy(&text[..size as usize / 2]));
        let mut body = Vec::new();
        if status == 200 {
            let length = number(WINHTTP_QUERY_CONTENT_LENGTH).filter(|n| *n > 0);
            let too_big = || "릴리스 파일 크기가 너무 큽니다.".to_owned();
            if length.is_some_and(|n| n as usize > limit) {
                return Err(too_big());
            }
            let mut shown = length.map(|_| 0);
            report(shown);
            let mut part = vec![0u8; 81_920];
            loop {
                let mut got = 0;
                WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut got).map_err(problem)?;
                if got == 0 {
                    break;
                }
                body.extend_from_slice(&part[..got as usize]);
                if body.len() > limit {
                    return Err(too_big());
                }
                if Instant::now() > until {
                    return Err("다운로드 시간이 너무 오래 걸립니다.".into());
                }
                let percent = length.map(|n| (body.len() as u64 * 100 / u64::from(n)).min(100) as u32);
                if percent != shown {
                    shown = percent;
                    report(shown);
                }
            }
            if length.is_some_and(|n| n as usize != body.len()) {
                return Err("파일을 끝까지 받지 못했습니다.".into());
            }
        }
        Ok(Answer { status, location, body })
    }
}

fn download(address: String, limit: usize, until: Instant, report: &mut dyn FnMut(Option<u32>)) -> Result<Vec<u8>> {
    let mut address = address;
    for _ in 0..5 {
        let answer = get(&address, limit, until, report)?;
        match (answer.status, answer.location) {
            (300..=399, Some(next)) if next.starts_with('/') => address = format!("https://{}{next}", split(&address)?.0),
            (300..=399, Some(next)) => address = next,
            (200, _) => return Ok(answer.body),
            (status, _) => return Err(format!("릴리스 파일을 받지 못했습니다. ({status})")),
        }
    }
    Err("릴리스 다운로드 주소가 너무 많이 변경되었습니다.".into())
}

/// The version in the address the latest release redirects to.
fn read_version(location: &str) -> Option<Version> {
    let path = location.strip_prefix("https://github.com").unwrap_or(location);
    Version::parse(path.strip_prefix(REPOSITORY)?.strip_prefix("/tag/v")?)
}

/// The newest published version. None when it could not be found out.
pub fn latest() -> Option<Version> {
    let answer = get(PAGE, 0, Instant::now() + Duration::from_secs(10), &mut |_| {}).ok()?;
    read_version(&answer.location.filter(|_| (300..400).contains(&answer.status))?)
}

/// A text the installer wrote down.
pub fn registered(key: &str, name: PCWSTR) -> Option<String> {
    let key = wide(key);
    let mut text = vec![0u16; 1024];
    let mut size = (text.len() * 2) as u32;
    let key = PCWSTR(key.as_ptr());
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) };
    read.is_ok().then(|| String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1)]))
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    let full = |p: &Path| std::path::absolute(p).ok().map(|p| p.to_string_lossy().trim_end_matches('\\').to_lowercase());
    full(a).is_some() && full(a) == full(b)
}

/// Whether this is the installed copy with its own data, which the installer can replace.
pub fn can_install(data: &Path) -> bool {
    let same =
        |name, actual: &Path| registered(UNINSTALL_KEY, name).filter(|r| !r.is_empty()).is_some_and(|r| same_path(Path::new(&r), actual));
    let exe = std::env::current_exe().unwrap_or_default();
    identity::UPDATES && exe.parent().is_some_and(|root| same(w!("InstallLocation"), root)) && same(w!("DataDir"), data)
}

fn expected_hash(manifest: &str, asset: &str) -> Option<String> {
    let lines = manifest.lines().map(|l| l.split_whitespace().collect::<Vec<_>>());
    let mut found = lines.filter(|p| p.len() == 2 && p[1] == asset);
    let hash = found.next()?[0].to_lowercase();
    (found.next().is_none() && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hash)
}

/// What an exe says about itself, such as its `FileVersion`.
pub fn version_text(path: &Path, what: &str) -> Option<String> {
    let path = wide(&path.to_string_lossy());
    let path = PCWSTR(path.as_ptr());
    unsafe {
        let mut info = vec![0u8; GetFileVersionInfoSizeW(path, None) as usize];
        GetFileVersionInfoW(path, None, info.len() as u32, info.as_mut_ptr().cast()).ok()?;
        let (mut value, mut size) = (std::ptr::null_mut(), 0);
        let query = |what: PCWSTR, value: &mut *mut std::ffi::c_void, size: &mut u32| {
            VerQueryValueW(info.as_ptr().cast(), what, value, size).as_bool() && !value.is_null()
        };
        if !query(w!("\\VarFileInfo\\Translation"), &mut value, &mut size) || size < 4 {
            return None;
        }
        let words = std::slice::from_raw_parts(value.cast::<u16>(), 2);
        let name = wide(&format!("\\StringFileInfo\\{:04x}{:04x}\\{what}", words[0], words[1]));
        if !query(PCWSTR(name.as_ptr()), &mut value, &mut size) {
            return None;
        }
        PWSTR(value.cast()).to_string().ok().map(|v| v.trim().to_owned())
    }
}

/// Downloads the installer of a version, checks it and runs it. It closes this calendar and opens the
/// new one, so this returns only when something went wrong or the installer left us running.
pub fn install(version: Version, mut report: impl FnMut(Progress)) -> Result<()> {
    if version <= Version::current() {
        return Err("업데이트 버전을 확인하지 못했습니다.".into());
    }
    let folder = identity::home().join("updates");
    let io = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(&folder).map_err(io)?;
    // Installers of earlier updates.
    for old in std::fs::read_dir(&folder).map_err(io)?.flatten() {
        let day = Duration::from_secs(24 * 3600);
        let age = old.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok());
        let name = old.file_name().to_string_lossy().into_owned();
        if name.starts_with("PetCalendar-Setup-") && name.ends_with(".exe") && age.is_some_and(|a| a > day) {
            let _ = std::fs::remove_file(old.path());
        }
    }
    let asset = format!("PetCalendar-Setup-{version}.exe");
    let release = format!("https://github.com{REPOSITORY}/download/v{version}/");
    let until = Instant::now() + Duration::from_secs(180);
    let manifest = download(format!("{release}SHA256SUMS.txt"), 16 * 1024, until, &mut |_| {})?;
    let expected = expected_hash(&String::from_utf8_lossy(&manifest), &asset).ok_or("설치 파일의 체크섬을 확인하지 못했습니다.")?;
    let bytes = download(release + &asset, MOST, until, &mut |n| report(Progress::Downloading(n)))?;
    report(Progress::Verifying);
    if sha256(&bytes) != expected {
        return Err("설치 파일의 체크섬이 일치하지 않습니다.".into());
    }
    let id = petcalendar_core::store::new_id().replace('-', "");
    let installer = folder.join(format!("PetCalendar-Setup-{version}-{id}.exe"));
    let mut run = || {
        std::fs::write(&installer, &bytes).map_err(io)?;
        if version_text(&installer, "FileVersion") != Some(format!("{version}.0")) {
            return Err("설치 파일의 버전이 일치하지 않습니다.".to_owned());
        }
        report(Progress::Installing);
        let done = std::process::Command::new(&installer).args(["/S", "/UPDATE=1"]).current_dir(&folder).status().map_err(io)?;
        if done.success() {
            Ok(())
        } else {
            Err("펫 캘린더 설치에 실패했습니다.".into())
        }
    };
    let result = run();
    if result.is_err() {
        let _ = std::fs::remove_file(&installer);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_our_releases() {
        assert_eq!(read_version("https://github.com/luke1546/PetCalendar/releases/tag/v5.1.12"), Version::parse("5.1.12"));
        assert_eq!(read_version("/luke1546/PetCalendar/releases/tag/v5.0.0"), Version::parse("5.0.0"));
        for bad in ["https://evil.example/luke1546/PetCalendar/releases/tag/v9.0.0", "/luke1546/PetCalendar/releases", "/x/tag/v1.0.0"] {
            assert_eq!(read_version(bad), None);
        }
        assert!(["5.0", "5.0.0.1", "5.0.x", ""].iter().all(|v| Version::parse(v).is_none()));
        assert!(Version::parse("5.0.10") > Version::parse("5.0.9"));
        assert!(split("http://github.com/a").is_err() && split("https://github.com.evil.example/a").is_err());
    }

    #[test]
    fn a_checksum_must_be_listed_once() {
        let hash = "A".repeat(64);
        let list = format!("{hash}  PetCalendar-Setup-5.0.1.exe\r\n{hash}  other.exe\r\n");
        assert_eq!(expected_hash(&list, "PetCalendar-Setup-5.0.1.exe"), Some("a".repeat(64)));
        assert_eq!(expected_hash(&list, "missing.exe"), None);
        assert_eq!(expected_hash(&(list.clone() + &list), "other.exe"), None);
        assert_eq!(expected_hash("abc other.exe", "other.exe"), None);
    }
}

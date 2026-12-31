//! Who this build is. While 5.0.0 is being tried out it lives beside 4.x: another name, folder and
//! uninstall entry. The `official` feature gives it the names 4.x has, to take over from it, and `qa`
//! those of the test installers, which upgrade like the official one without touching it.
use std::path::PathBuf;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const OFFICIAL: bool = cfg!(feature = "official");
const QA: bool = cfg!(feature = "qa");
/// Releases replace only what carries the official name; the preview is replaced by hand.
pub const UPDATES: bool = OFFICIAL || QA;

const fn choose(official: &'static str, preview: &'static str, qa: &'static str) -> &'static str {
    if OFFICIAL {
        official
    } else if QA {
        qa
    } else {
        preview
    }
}

/// Also the name of the shortcuts.
pub const NAME: &str = choose("펫 캘린더", "펫 캘린더 5.0.0 시제품", "펫 캘린더 QA");
pub const APP_ID: &str = choose("PetCalendar.Desktop", "PetCalendar.Desktop.Preview5", "PetCalendar.Desktop.QA");
const HOME: &str = choose("PetCalendar", "PetCalendar-5-preview", "PetCalendar-5-qa");
/// Under `Software\Microsoft\Windows\CurrentVersion\Uninstall` of the user.
pub const UNINSTALL_KEY: &str = choose(
    "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\PetCalendarDesktop",
    "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\PetCalendarPreview5",
    "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\PetCalendarDesktopQA",
);

/// What the user's programs keep on this PC.
pub fn local() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
}
/// Everything the app keeps on this PC.
pub fn home() -> PathBuf {
    local().join(HOME)
}
pub fn default_data() -> PathBuf {
    home().join("data")
}

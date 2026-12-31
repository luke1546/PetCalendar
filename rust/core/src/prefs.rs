//! ui-state.json: what this PC remembers about the window, apart from the calendar itself.
use crate::store::{to_json, write_atomic};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    pub quick_tour_done: bool,
    pub hotkey_moved: bool,
    pub week_view: bool,
    pub backup_folder: String,
    /// `off`, `daily` or `weekly`.
    pub backup_interval: String,
    pub last_auto_backup: String,
    /// Unsaved schedule editors: `new:date`, `edit:id` or `duplicate:id` to the fields as JSON.
    pub drafts: BTreeMap<String, String>,
    #[serde(skip)]
    path: PathBuf,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            quick_tour_done: false,
            hotkey_moved: false,
            week_view: false,
            backup_folder: String::new(),
            backup_interval: "off".into(),
            last_auto_backup: String::new(),
            drafts: BTreeMap::new(),
            path: PathBuf::new(),
        }
    }
}

impl Prefs {
    /// An unreadable file only loses these conveniences, so it starts over.
    pub fn open(dir: &Path) -> Prefs {
        let path = dir.join("ui-state.json");
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let mut prefs: Prefs = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
        if !matches!(prefs.backup_interval.as_str(), "daily" | "weekly") {
            prefs.backup_interval = "off".into();
        }
        prefs.path = path;
        prefs
    }

    pub fn save(&self) {
        let _ = write_atomic(&self.path, &to_json(self), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_4x_file_and_survives_a_broken_one() {
        let dir = std::env::temp_dir().join(format!("petcalendar-prefs-{}", crate::store::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("ui-state.json");
        std::fs::write(&file, r#"{"quickTourDone":true,"backupInterval":"daily","drafts":{"new:2026-12-30":"{}"}}"#).unwrap();
        let prefs = Prefs::open(&dir);
        assert!(prefs.quick_tour_done && prefs.backup_interval == "daily" && prefs.drafts.len() == 1);
        prefs.save();
        assert_eq!(Prefs::open(&dir), prefs);
        assert!(!std::fs::read_to_string(&file).unwrap().contains("path"));
        std::fs::write(&file, "{").unwrap();
        assert!(!Prefs::open(&dir).quick_tour_done);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

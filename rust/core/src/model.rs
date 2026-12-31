//! The contents of calendar.json. Field names and the version number are the file format, shared
//! with 4.x: a file saved here must still open there.
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkey {
    pub enabled: bool,
    /// 1 = Alt, 2 = Ctrl, 4 = Shift.
    pub modifiers: i32,
    pub key: i32,
}

impl Default for Hotkey {
    /// Alt + ` (backtick).
    fn default() -> Self {
        Hotkey { enabled: true, modifiers: 1, key: 192 }
    }
}

/// A schedule category the user made.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Category {
    pub id: String,
    pub name: String,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub hide_completed: bool,
    pub notifications: bool,
    pub desktop_popups: bool,
    pub notification_sound: bool,
    pub default_reminder: Option<i32>,
    pub text_scale: i32,
    pub font_family: String,
    pub bold_text: bool,
    pub categories: Vec<Category>,
    /// Built-in categories the user removed.
    pub hidden_categories: Vec<String>,
    pub hotkey: Hotkey,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            hide_completed: true,
            notifications: false,
            desktop_popups: true,
            notification_sound: true,
            default_reminder: Some(10),
            text_scale: 0,
            font_family: "default".into(),
            bold_text: false,
            categories: Vec::new(),
            hidden_categories: Vec::new(),
            hotkey: Hotkey::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Event {
    pub id: String,
    pub title: String,
    pub start_date: String,
    pub end_date: String,
    pub start_time: String,
    pub end_time: String,
    pub category: String,
    pub note: String,
    pub repeat: String,
    pub repeat_until: String,
    pub reminder: Option<i32>,
    pub pinned: bool,
    pub pinned_date: String,
    pub completed_dates: Vec<String>,
    pub excluded_dates: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub title: String,
    pub due_date: String,
    pub created_at: String,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct State {
    pub version: i32,
    pub revision: i64,
    pub updated_at: Option<String>,
    /// Shared, so copying a state to edit it does not copy every schedule (Arc::make_mut).
    pub events: Vec<Arc<Event>>,
    pub tasks: Vec<Task>,
    pub settings: Settings,
}

impl Default for State {
    fn default() -> Self {
        State { version: 1, revision: 0, updated_at: None, events: Vec::new(), tasks: Vec::new(), settings: Settings::default() }
    }
}

/// One date of a schedule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Occurrence {
    pub event: Arc<Event>,
    pub key: String,
    pub start_date: String,
    pub end_date: String,
}

//! Schedule rules, storage and iCalendar support. Nothing here opens a window.
pub mod alarms;
pub mod calendar;
pub mod changes;
pub mod date;
pub mod hash;
pub mod history;
pub mod ics;
pub mod model;
pub mod model_mode;
pub mod pets;
pub mod prefs;
pub mod rules;
pub mod store;
pub mod zone;

/// An error whose message is shown to the user as is.
#[derive(Debug, Clone, PartialEq)]
pub struct AppError {
    pub status: u16,
    pub message: String,
}

impl AppError {
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        Self { status, message: message.into() }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AppError {}

pub type Result<T> = std::result::Result<T, AppError>;

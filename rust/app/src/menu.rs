//! Right-click menus, drawn by Windows.
use crate::text::wide;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

enum Entry {
    Item { text: String, checked: bool, enabled: bool, run: Option<Box<dyn FnOnce()>> },
    Line,
    Sub { text: String, checked: bool, enabled: bool, menu: Menu },
}

#[derive(Default)]
pub struct Menu(Vec<Entry>);

impl Menu {
    pub fn new() -> Menu {
        Menu::default()
    }
    /// Words that cannot be chosen.
    pub fn label(mut self, text: &str) -> Menu {
        self.0.push(Entry::Item { text: text.into(), checked: false, enabled: false, run: None });
        self
    }
    pub fn item(self, text: &str, run: impl FnOnce() + 'static) -> Menu {
        self.choice(text, false, true, run)
    }
    pub fn check(self, text: &str, checked: bool, run: impl FnOnce() + 'static) -> Menu {
        self.choice(text, checked, true, run)
    }
    pub fn choice(mut self, text: &str, checked: bool, enabled: bool, run: impl FnOnce() + 'static) -> Menu {
        self.0.push(Entry::Item { text: text.into(), checked, enabled, run: Some(Box::new(run)) });
        self
    }
    pub fn line(mut self) -> Menu {
        self.0.push(Entry::Line);
        self
    }
    pub fn sub(self, text: &str, menu: Menu) -> Menu {
        self.sub_choice(text, false, true, menu)
    }
    pub fn sub_choice(mut self, text: &str, checked: bool, enabled: bool, menu: Menu) -> Menu {
        self.0.push(Entry::Sub { text: text.into(), checked, enabled, menu });
        self
    }

    fn build(self, runs: &mut Vec<Option<Box<dyn FnOnce()>>>) -> Option<HMENU> {
        unsafe {
            let handle = CreatePopupMenu().ok()?;
            for entry in self.0 {
                let look = |checked, enabled| {
                    let on = if checked { MF_CHECKED } else { MF_UNCHECKED };
                    MF_STRING | on | if enabled { MF_ENABLED } else { MF_GRAYED }
                };
                // An ampersand would underline the next letter.
                let words = |text: String| wide(&text.replace('&', "&&"));
                let _ = match entry {
                    Entry::Line => AppendMenuW(handle, MF_SEPARATOR, 0, None),
                    Entry::Item { text, checked, enabled, run } => {
                        runs.push(run);
                        AppendMenuW(handle, look(checked, enabled), runs.len(), PCWSTR(words(text).as_ptr()))
                    }
                    Entry::Sub { text, checked, enabled, menu } => match menu.build(runs) {
                        Some(sub) => AppendMenuW(handle, look(checked, enabled) | MF_POPUP, sub.0 as usize, PCWSTR(words(text).as_ptr())),
                        None => Ok(()),
                    },
                };
            }
            Some(handle)
        }
    }

    /// Opens at a point of the screen and runs what is chosen. Messages keep being handled meanwhile,
    /// so nothing may be borrowed.
    /// `owner` comes to the front with the menu; without one nothing else does.
    pub fn show(self, owner: Option<HWND>, at: (i32, i32), right: bool) {
        let owner = owner.unwrap_or_else(helper);
        let mut runs = Vec::new();
        let Some(handle) = self.build(&mut runs) else { return };
        let side = if right { TPM_RIGHTALIGN } else { TPM_LEFTALIGN };
        let chosen = unsafe {
            // Without this a menu of the tray stays open when something else is clicked.
            let _ = SetForegroundWindow(owner);
            let chosen = TrackPopupMenu(handle, side | TPM_RETURNCMD | TPM_RIGHTBUTTON, at.0, at.1, None, owner, None);
            let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(handle);
            chosen.0
        };
        if let Some(run) = runs.get_mut((chosen - 1) as usize).filter(|_| chosen > 0).and_then(Option::take) {
            run();
        }
    }
    pub fn show_at_pointer(self) {
        self.show(None, crate::panel::cursor(), false);
    }
}

extern "system" fn plain(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// An invisible window for menus that belong to none of ours, such as the one of the tray.
fn helper() -> HWND {
    thread_local! {
        static HELPER: HWND = crate::panel::window(
            windows::core::w!("PetCalendarHelper"),
            "",
            WS_EX_TOOLWINDOW,
            WINDOW_STYLE(0),
            None,
            plain,
        );
    }
    HELPER.with(|h| *h)
}

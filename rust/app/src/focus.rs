//! Focus mode: for a while the pets nap and do not chat. Kept only in memory.
use crate::menu::Menu;
use crate::shell;
use petcalendar_core::zone::now_local;
use std::cell::Cell;

thread_local! {
    /// Local time in seconds; 0 when off.
    static UNTIL: Cell<i64> = const { Cell::new(0) };
}

pub fn active() -> bool {
    now_local().0 < UNTIL.get()
}

/// Whether it ran out since it was switched on.
pub fn expired() -> bool {
    UNTIL.get() > 0 && !active()
}

fn words(seconds: i64) -> String {
    let minutes = (seconds.max(0) + 59) / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}분"),
        (h, 0) => format!("{h}시간"),
        (h, m) => format!("{h}시간 {m}분"),
    }
}

/// How long it still lasts.
pub fn left() -> Option<String> {
    active().then(|| words(UNTIL.get() - now_local().0))
}

/// `17:50`
pub fn until() -> String {
    petcalendar_core::date::Moment(UNTIL.get()).hhmm()
}

fn set(until: i64) {
    UNTIL.set(until);
    shell::focus_changed();
}

pub fn start(minutes: i64) {
    set(now_local().0 + minutes * 60);
}
fn today() {
    set(now_local().date().add(1).at(0, 0).0);
}
fn extend(minutes: i64) {
    set(if active() { UNTIL.get() } else { now_local().0 } + minutes * 60);
}
pub fn stop() {
    set(0);
}

pub fn menu() -> Menu {
    match left() {
        Some(left) => {
            Menu::new().label(&format!("집중 중 · {}까지 ({left} 남음)", until())).item("15분 더", || extend(15)).item("집중 끝내기", stop)
        }
        None => Menu::new()
            .label("펫은 낮잠, 잡담은 쉬어요 · 일정 알림은 그대로")
            .item("25분 집중", || start(25))
            .item("50분 집중", || start(50))
            .item("1시간 30분 집중", || start(90))
            .item("오늘 하루 (자정까지)", today),
    }
}

#[cfg(test)]
mod tests {
    use super::words;

    #[test]
    fn time_left_is_rounded_up() {
        let shown = [(1, "1분"), (60, "1분"), (61, "2분"), (3600, "1시간"), (5401, "1시간 31분")];
        assert!(shown.iter().all(|(s, w)| words(*s) == *w));
    }
}

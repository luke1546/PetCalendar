//! Timers that call a function on the window thread.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

type Work = Rc<dyn Fn()>;

thread_local! {
    static WORK: RefCell<HashMap<usize, (Work, bool)>> = RefCell::default();
}

/// Stops when dropped.
pub struct Timer(usize);

fn start(ms: u32, once: bool, work: Work) -> usize {
    let id = unsafe { SetTimer(None, 0, ms, Some(tick)) };
    WORK.with_borrow_mut(|w| w.insert(id, (work, once)));
    id
}

fn stop(id: usize) {
    let _ = unsafe { KillTimer(None, id) };
    let _ = WORK.try_with(|w| w.borrow_mut().remove(&id));
}

impl Timer {
    pub fn every(ms: u32, work: impl Fn() + 'static) -> Timer {
        Timer(start(ms, false, Rc::new(work)))
    }
    pub fn once(ms: u32, work: impl Fn() + 'static) -> Timer {
        Timer(start(ms, true, Rc::new(work)))
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        stop(self.0);
    }
}

/// Runs something once, without a way to stop it.
pub fn after(ms: u32, work: impl Fn() + 'static) {
    start(ms, true, Rc::new(work));
}

extern "system" fn tick(_: HWND, _: u32, id: usize, _: u32) {
    let found = WORK.with_borrow(|w| w.get(&id).cloned());
    if let Some((work, once)) = found {
        if once {
            stop(id);
        }
        work();
    }
}

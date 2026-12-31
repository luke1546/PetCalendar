//! What makes the pets move: a thread that asks the window thread for the next frame, as often as
//! something moves and no more. It sleeps while there is nothing to do.
use crate::panel::{self, Proc};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The message for the next frame.
pub const WM_FRAME: u32 = WM_APP + 1;
/// Between frames while something moves, in microseconds.
pub const MOVING: u32 = 16_667;

struct Shared {
    gap: AtomicU32,
    waiting: AtomicBool,
    end: AtomicBool,
}

pub struct Clock {
    window: HWND,
    wake: HANDLE,
    shared: &'static Shared,
    thread: Option<JoinHandle<()>>,
}

impl Clock {
    pub fn new(proc: Proc) -> Clock {
        let window = panel::window(w!("PetCalendarClock"), "", WS_EX_TOOLWINDOW, WINDOW_STYLE(0), None, proc);
        let wake = unsafe { CreateEventW(None, false, false, None) }.unwrap_or_default();
        let shared: &'static Shared =
            Box::leak(Box::new(Shared { gap: AtomicU32::new(0), waiting: AtomicBool::new(false), end: AtomicBool::new(false) }));
        Clock { window, wake, shared, thread: None }
    }

    /// Time until the next frame in microseconds; 0 stops.
    pub fn pace(&mut self, gap: u32) {
        let old = self.shared.gap.swap(gap, Ordering::SeqCst);
        if gap > 0 && self.thread.is_none() {
            let (window, wake, shared) = (self.window.0 as isize, self.wake.0 as isize, self.shared);
            self.thread = Some(std::thread::spawn(move || run(HWND(window as _), HANDLE(wake as _), shared)));
        } else if gap > 0 && (gap < old || old == 0) {
            let _ = unsafe { SetEvent(self.wake) };
        }
    }
    /// To be called when a frame begins.
    pub fn arrived(&self) {
        self.shared.waiting.store(false, Ordering::SeqCst);
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        self.shared.end.store(true, Ordering::SeqCst);
        unsafe {
            let _ = SetEvent(self.wake);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
            let _ = CloseHandle(self.wake);
            let _ = DestroyWindow(self.window);
        }
    }
}

fn run(window: HWND, wake: HANDLE, shared: &Shared) {
    unsafe {
        // The exact kind needs Windows 10 1803; the other one is good enough.
        let timer = CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)
            .or_else(|_| CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0));
        let Ok(timer) = timer else { return };
        let mut next = Instant::now();
        let mut last = next;
        while !shared.end.load(Ordering::SeqCst) {
            let gap = Duration::from_micros(shared.gap.load(Ordering::SeqCst).into());
            if gap.is_zero() {
                WaitForSingleObject(wake, INFINITE);
                last = Instant::now();
                next = last;
                continue;
            }
            // The pace may have become quicker since the last frame.
            let due = next.min(last + gap);
            let now = Instant::now();
            if due > now {
                let left = -((due - now).as_nanos() as i64 / 100).max(1);
                let _ = SetWaitableTimer(timer, &left, 0, None, None, false);
                if WaitForMultipleObjects(&[wake, timer], false, INFINITE) == WAIT_OBJECT_0 {
                    continue;
                }
            }
            last = Instant::now();
            next = (due + gap).max(last + gap / 2);
            // A frame that is still waiting will do.
            if !shared.waiting.swap(true, Ordering::SeqCst) && PostMessageW(Some(window), WM_FRAME, WPARAM(0), LPARAM(0)).is_err() {
                shared.waiting.store(false, Ordering::SeqCst);
            }
        }
        let _ = CloseHandle(timer);
    }
}

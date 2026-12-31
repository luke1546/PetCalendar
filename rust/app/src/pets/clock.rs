//! What makes the pets move: a thread that asks the window thread for the next frame, as often as
//! something moves and no more. It sleeps while there is nothing to do.
use crate::panel::{self, Proc};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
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
/// Left free after every frame. Windows hands over posted messages before the mouse, so frames that
/// follow each other without a gap would keep every click waiting.
const BREATH: Duration = Duration::from_millis(5);
/// A frame that takes longer than this has got lost.
const LOST: u32 = 250;

struct Shared {
    gap: AtomicU32,
    /// A frame was asked for and is not finished.
    waiting: AtomicBool,
    /// The thread would like to know when it is.
    late: AtomicBool,
    /// When the last one was finished, in microseconds since `start`.
    done: AtomicU64,
    start: Instant,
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
        let shared: &'static Shared = Box::leak(Box::new(Shared {
            gap: AtomicU32::new(0),
            waiting: AtomicBool::new(false),
            late: AtomicBool::new(false),
            done: AtomicU64::new(0),
            start: Instant::now(),
            end: AtomicBool::new(false),
        }));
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
    /// To be called when a frame is finished.
    pub fn done(&self) {
        self.shared.done.store(self.shared.start.elapsed().as_micros() as u64, Ordering::SeqCst);
        self.shared.waiting.store(false, Ordering::SeqCst);
        if self.shared.late.swap(false, Ordering::SeqCst) {
            let _ = unsafe { SetEvent(self.wake) };
        }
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
            if shared.waiting.load(Ordering::SeqCst) {
                // `done` clears one before it looks at the other, so it is not missed.
                shared.late.store(true, Ordering::SeqCst);
                if shared.waiting.load(Ordering::SeqCst) && WaitForSingleObject(wake, LOST) == WAIT_TIMEOUT {
                    shared.waiting.store(false, Ordering::SeqCst);
                }
                continue;
            }
            // The pace may have become quicker since the last frame.
            let free = shared.start + Duration::from_micros(shared.done.load(Ordering::SeqCst)) + BREATH;
            let due = next.min(last + gap).max(free);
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
            shared.waiting.store(true, Ordering::SeqCst);
            if PostMessageW(Some(window), WM_FRAME, WPARAM(0), LPARAM(0)).is_err() {
                shared.waiting.store(false, Ordering::SeqCst);
            }
        }
        let _ = CloseHandle(timer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static SEEN: RefCell<(Option<Clock>, u32, u32)> = const { RefCell::new((None, 0, 0)) };
    }

    /// Every frame takes longer than there is time for.
    extern "system" fn slow(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match msg {
            WM_FRAME => SEEN.with_borrow_mut(|s| {
                s.1 += 1;
                std::thread::sleep(Duration::from_millis(40));
                s.0.as_ref().unwrap().done();
            }),
            // Timers have to wait for posted messages even longer than the mouse.
            WM_TIMER => SEEN.with_borrow_mut(|s| s.2 += 1),
            _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
        }
        LRESULT(0)
    }

    #[test]
    fn slow_frames_leave_room_for_the_mouse() {
        let clock = Clock::new(slow);
        // The first test to make such a window has decided what all of them do.
        unsafe { SetWindowLongPtrW(clock.window, GWLP_WNDPROC, slow as *const () as isize) };
        unsafe { SetTimer(Some(clock.window), 1, 10, None) };
        SEEN.with_borrow_mut(|s| s.0 = Some(clock));
        SEEN.with_borrow_mut(|s| s.0.as_mut().unwrap().pace(MOVING));
        let start = Instant::now();
        let mut m = MSG::default();
        while start.elapsed() < Duration::from_millis(900) && unsafe { GetMessageW(&mut m, None, 0, 0) }.as_bool() {
            unsafe { DispatchMessageW(&m) };
        }
        let (clock, frames, others) = SEEN.take();
        drop(clock);
        assert!(frames >= 10, "{frames} frames");
        assert!(others + 3 >= frames, "{others} others between {frames} frames");
    }
}

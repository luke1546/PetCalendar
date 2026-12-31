//! The monitors and windows around the pets.
use super::motion::Surface;
use crate::canvas::Rect;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Monitor {
    /// Always below zero, so it is never a window.
    id: i64,
    pub bounds: Rect,
    pub work: Rect,
    pub primary: bool,
    pub dpi: f64,
}

/// How things were at one moment. All pets share it.
#[derive(Default)]
pub struct World {
    pub monitors: Vec<Monitor>,
    pub screens: Rc<Vec<Rect>>,
    windows: Vec<(i64, Rect)>,
    front: Rect,
    surfaces: RefCell<HashMap<i32, Rc<Vec<Surface>>>>,
}

fn rect(r: RECT) -> Rect {
    Rect::ltrb(r.left, r.top, r.right, r.bottom)
}

/// Where a window seems to be, without its shadow.
fn bounds(hwnd: HWND) -> Rect {
    let mut r = RECT::default();
    let size = size_of::<RECT>() as u32;
    unsafe {
        if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size).is_err() {
            let _ = GetWindowRect(hwnd, &mut r);
        }
    }
    rect(r)
}
fn cloaked(hwnd: HWND) -> bool {
    let mut value = 0u32;
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut value).cast(), 4) }.is_ok() && value != 0
}
fn of_shell(hwnd: HWND) -> bool {
    let mut name = [0u16; 32];
    let length = unsafe { GetClassNameW(hwnd, &mut name) } as usize;
    let name = String::from_utf16_lossy(&name[..length]);
    ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&name.as_str())
}
fn shown(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() }
}

extern "system" fn add_monitor(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
    let list = unsafe { &mut *(list.0 as *mut Vec<Monitor>) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let (mut dpi, mut other) = (96, 96);
    unsafe {
        if GetMonitorInfoW(monitor, (&raw mut info).cast()).as_bool() {
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut other);
            // The device keeps its name while others come and go.
            let id = info.szDevice.iter().fold(7i64, |h, c| (h * 31 + i64::from(*c)) % 1_000_000_007);
            let m = info.monitorInfo;
            let primary = m.dwFlags & MONITORINFOF_PRIMARY != 0;
            list.push(Monitor { id: -id - 1, bounds: rect(m.rcMonitor), work: rect(m.rcWork), primary, dpi: f64::from(dpi) / 96.0 });
        }
    }
    true.into()
}
extern "system" fn add_window(hwnd: HWND, list: LPARAM) -> BOOL {
    let list = unsafe { &mut *(list.0 as *mut Vec<(i64, Rect)>) };
    let tool = |h| unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_TOOLWINDOW.0 != 0;
    if shown(hwnd) && !tool(hwnd) && !cloaked(hwnd) && !of_shell(hwnd) {
        let r = bounds(hwnd);
        if r.w >= 2 && r.h >= 2 {
            list.push((hwnd.0 as i64, r));
        }
    }
    true.into()
}

impl World {
    pub fn capture() -> World {
        let mut monitors: Vec<Monitor> = Vec::new();
        let mut windows: Vec<(i64, Rect)> = Vec::new();
        let front = unsafe {
            let _ = EnumDisplayMonitors(None, None, Some(add_monitor), LPARAM(&raw mut monitors as isize));
            let _ = EnumWindows(Some(add_window), LPARAM(&raw mut windows as isize));
            GetForegroundWindow()
        };
        let front = if !front.is_invalid() && shown(front) && !of_shell(front) { bounds(front) } else { Rect::default() };
        if monitors.is_empty() {
            // Between two display settings there may be none for a moment.
            let r = Rect::new(0, 0, 1024, 768);
            monitors.push(Monitor { id: -1, bounds: r, work: r, primary: true, dpi: 1.0 });
        }
        let screens = Rc::new(monitors.iter().map(|m| m.work).collect());
        World { monitors, screens, windows, front, surfaces: RefCell::default() }
    }

    /// Whether anything a pet notices is different.
    pub fn same(&self, other: &World) -> bool {
        let screen = |a: &Monitor, b: &Monitor| (a.id, a.bounds, a.work, a.dpi) == (b.id, b.bounds, b.work, b.dpi);
        self.windows == other.windows
            && self.front == other.front
            && self.monitors.len() == other.monitors.len()
            && self.monitors.iter().zip(&other.monitors).all(|(a, b)| screen(a, b))
    }

    pub fn primary(&self) -> &Monitor {
        self.monitors.iter().find(|m| m.primary).unwrap_or(&self.monitors[0])
    }
    pub fn monitor_at(&self, x: f64, y: f64) -> &Monitor {
        let (x, y) = (x as i32, y as i32);
        let far = |r: Rect| {
            let (dx, dy) = ((r.x - x).max(x - r.right() + 1).max(0), (r.y - y).max(y - r.bottom() + 1).max(0));
            i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy)
        };
        self.monitors.iter().min_by_key(|m| far(m.bounds)).unwrap_or(&self.monitors[0])
    }
    /// Whether a game or a film covers that monitor.
    pub fn covered(&self, x: f64, y: f64) -> bool {
        let (f, r) = (self.front, self.monitor_at(x, y).bounds);
        !f.empty() && f.x <= r.x && f.y <= r.y && f.right() >= r.right() && f.bottom() >= r.bottom()
    }
    pub fn floor(&self, monitor: &Monitor) -> Surface {
        let r = monitor.work;
        let (left, right, y) = (r.x.into(), r.right().into(), r.bottom().into());
        Surface { id: (monitor.id, 0), anchor: left, left, right, y, floor: true }
    }

    pub fn surfaces(&self, size: f64) -> Rc<Vec<Surface>> {
        let key = size.ceil() as i32;
        self.surfaces.borrow_mut().entry(key).or_insert_with(|| Rc::new(self.build(key.into()))).clone()
    }

    /// The floors, and the tops of windows where nothing in front is in the way.
    fn build(&self, size: f64) -> Vec<Surface> {
        let mut result: Vec<Surface> = self.monitors.iter().map(|m| self.floor(m)).collect();
        for (i, (id, r)) in self.windows.iter().enumerate() {
            if f64::from(r.w) < size * 0.65 || r.h < 40 {
                continue;
            }
            let top = f64::from(r.y);
            let mut spans: Vec<(f64, f64)> = vec![(r.x.into(), r.right().into())];
            for (_, b) in &self.windows[..i] {
                if b.y >= r.y + 2 || f64::from(b.bottom()) <= top - size * 0.85 {
                    continue;
                }
                let (left, right) = (f64::from(b.x), f64::from(b.right()));
                let split = |(from, to): (f64, f64)| {
                    let parts = if right <= from || left >= to { [(from, to), (0.0, 0.0)] } else { [(from, left), (right, to)] };
                    parts.into_iter().filter(|p| p.1 > p.0)
                };
                spans = spans.into_iter().flat_map(split).collect();
            }
            let mut part = 0;
            for (from, to) in spans {
                for m in &self.monitors {
                    let (left, right) = (from.max(m.work.x.into()), to.min(m.work.right().into()));
                    if right - left < size * 0.65 || top - size * 0.85 < m.work.y.into() || r.y > m.work.bottom() {
                        continue;
                    }
                    result.push(Surface { id: (*id, part), anchor: r.x.into(), left, right, y: top, floor: false });
                    part += 1;
                }
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covered_tops_are_no_place_to_stand() {
        let r = Rect::new(0, 0, 1920, 1080);
        let work = Rect::new(0, 0, 1920, 1040);
        let monitors = vec![Monitor { id: -1, bounds: r, work, primary: true, dpi: 1.0 }];
        // The first window is in front.
        let windows = vec![(1, Rect::new(300, 100, 200, 600)), (2, Rect::new(100, 400, 800, 300)), (3, Rect::new(0, 20, 900, 300))];
        let world = World { monitors, windows, ..World::default() };
        let tops: Vec<_> = world.surfaces(96.0).iter().filter(|s| !s.floor).map(|s| (s.id, s.left, s.right)).collect();
        // The third is too high for a pet to fit under the top of the screen.
        assert_eq!(tops, [((1, 0), 300.0, 500.0), ((2, 0), 100.0, 300.0), ((2, 1), 500.0, 900.0)]);
        assert!(!world.covered(5.0, 5.0));
    }

    #[test]
    fn this_desktop_can_be_read() {
        let world = World::capture();
        assert!(world.primary().work.w > 0 && world.surfaces(96.0).iter().any(|s| s.floor));
        assert!(world.primary().dpi >= 1.0);
    }
}

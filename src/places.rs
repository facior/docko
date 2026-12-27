//! The remembered window layout: which apps, on which monitor and where. One per profile, only on this computer.
use crate::apps::{same_app, Win};
use crate::{monitors, widgets, work_area, zones};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub program: String,
    /// 0 = main
    pub monitor: usize,
    /// parts of the work area: left, top, right, bottom
    #[serde(alias = "miejsce")]
    pub area: [f64; 4],
    #[serde(alias = "cale")]
    pub maximized: bool,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(alias = "okno")]
    window: Vec<Place>,
}

fn path(profile: &str) -> PathBuf {
    widgets::per_profile("layouts", profile)
}

pub fn valid(text: &str) -> bool {
    toml::from_str::<File>(text).is_ok()
}

pub fn load(profile: &str) -> Vec<Place> {
    let f: File = std::fs::read_to_string(path(profile)).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default();
    f.window.into_iter().take(40).filter(|p| p.area.iter().all(|v| v.is_finite())).collect()
}

pub fn forget(profile: &str) {
    let _ = std::fs::remove_file(path(profile));
}

/// Work areas: the main monitor, then the others
fn areas() -> Vec<(HMONITOR, RECT)> {
    let main = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
    std::iter::once((main, work_area())).chain(monitors().into_iter().map(|m| {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe { let _ = GetMonitorInfoW(m, &mut i); }
        (m, i.rcWork)
    })).collect()
}

fn part(r: RECT, a: RECT) -> [f64; 4] {
    let (w, h) = ((a.right - a.left).max(1) as f64, (a.bottom - a.top).max(1) as f64);
    let f = |v: i32, from: i32, size: f64| ((v - from) as f64 / size * 10_000.0).round() / 10_000.0;
    [f(r.left, a.left, w), f(r.top, a.top, h), f(r.right, a.left, w), f(r.bottom, a.top, h)]
}

fn rect(p: [f64; 4], a: RECT) -> RECT {
    let (w, h) = ((a.right - a.left) as f64, (a.bottom - a.top) as f64);
    let f = |v: f64, from: i32, size: f64| from + (v * size).round() as i32;
    RECT { left: f(p[0], a.left, w), top: f(p[1], a.top, h), right: f(p[2], a.left, w), bottom: f(p[3], a.top, h) }
}

fn read(windows: &[Win]) -> Vec<Place> {
    let areas = areas();
    windows
        .iter()
        .filter_map(|w| unsafe {
            let h = HWND(w.hwnd as _);
            if IsIconic(h).as_bool() {
                return None;
            }
            let maximized = IsZoomed(h).as_bool();
            let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
            let monitor = areas.iter().position(|a| a.0 == m)?;
            let mut r = RECT::default();
            if maximized {
                let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                GetWindowPlacement(h, &mut p).ok()?;
                r = p.rcNormalPosition;
            } else if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).is_err() {
                GetWindowRect(h, &mut r).ok()?;
            }
            Some(Place { program: w.app.clone(), monitor, area: part(r, areas[monitor].1), maximized })
        })
        .collect()
}

/// Remembers visible windows; skips minimized ones
pub fn save(profile: &str, windows: &[Win]) -> Result<usize, String> {
    let window = read(windows);
    if window.is_empty() {
        return Err("Nie ma okien do zapamiętania".into());
    }
    let n = window.len();
    let err = |e: std::io::Error| format!("Nie udało się zapisać: {e}");
    std::fs::create_dir_all(widgets::folder("layouts")).map_err(err)?;
    let text = toml::to_string(&File { window }).map_err(|e| e.to_string())?;
    std::fs::write(path(profile), text).map_err(err)?;
    Ok(n)
}

struct Slot {
    place: Place,
    /// (window, how many seconds it has been there)
    window: Option<(isize, u8)>,
    done: bool,
    failed: bool,
}

/// Arranging in progress. Apps take different times to start, so the dock looks after it every second.
pub struct Job {
    slots: Vec<Slot>,
    launched: bool,
    ticks: u32,
}

/// Matches open windows; also returns the apps that have to be launched
pub fn plan(list: Vec<Place>, windows: &[Win]) -> (Job, Vec<String>) {
    let mut j = Job { slots: list.into_iter().map(|place| Slot { place, window: None, done: false, failed: false }).collect(), launched: false, ticks: 0 };
    // windows that are already open don't have to wait
    j.fill(windows, 2);
    let run: Vec<String> = j.slots.iter().filter(|s| s.window.is_none()).map(|s| s.place.program.clone()).collect();
    j.launched = !run.is_empty();
    (j, run)
}

impl Job {
    fn fill(&mut self, windows: &[Win], age: u8) {
        for i in 0..self.slots.len() {
            // an app's splash window disappears and the real one shows up after it
            if self.slots[i].window.is_some_and(|w| !windows.iter().any(|o| o.hwnd == w.0)) {
                (self.slots[i].window, self.slots[i].done) = (None, false);
            }
            if self.slots[i].window.is_none() {
                let free = windows.iter().find(|w| same_app(&w.app, &self.slots[i].place.program) && !self.slots.iter().any(|s| s.window.is_some_and(|o| o.0 == w.hwnd)));
                self.slots[i].window = free.map(|w| (w.hwnd, age));
            }
        }
    }

    /// One step; Some((arranged, failed)) = the end
    pub fn step(&mut self, windows: &[Win]) -> Option<(usize, usize)> {
        self.ticks += 1;
        self.fill(windows, 0);
        let areas = areas();
        for s in self.slots.iter_mut().filter(|s| !s.done) {
            let Some((h, age)) = &mut s.window else { continue };
            *age += 1;
            let h = HWND(*h as _);
            if *age < 3 || unsafe { IsHungAppWindow(h) }.as_bool() {
                continue;
            }
            // a disconnected monitor: the window goes to the main one
            let a = areas.get(s.place.monitor).unwrap_or(&areas[0]).1;
            // Windows doesn't allow moving windows of apps run as administrator
            s.failed = !zones::place(h, rect(s.place.area, a));
            if s.place.maximized && !s.failed {
                unsafe { let _ = ShowWindow(h, SW_MAXIMIZE); }
            }
            s.done = true;
        }
        let ready = self.slots.iter().all(|s| s.done);
        let good = self.slots.iter().filter(|s| s.done && !s.failed).count();
        ((ready && (!self.launched || self.ticks >= 15)) || self.ticks >= 45).then_some((good, self.slots.len() - good))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polish_layout_still_loads() {
        let f: File = toml::from_str("[[okno]]\nprogram = 'a.exe'\nmonitor = 1\nmiejsce = [0.0, 0.0, 0.5, 1.0]\ncale = true").unwrap();
        assert!(f.window[0].maximized && f.window[0].area[2] == 0.5);
        let t = toml::to_string(&f).unwrap();
        assert!(t.contains("[[window]]") && t.contains("area = ") && t.contains("maximized = true"), "{t}");
    }

    use windows::core::w;

    fn win(hwnd: isize, app: &str) -> Win {
        Win { hwnd, title: "x".into(), app: app.into() }
    }

    #[test]
    fn matches_open_windows_and_lists_missing() {
        let p = |a: &str| Place { program: a.into(), monitor: 0, area: [0.0, 0.0, 0.5, 1.0], maximized: false };
        let (mut j, run) = plan(vec![p("C:\\a.exe"), p("C:\\a.exe"), p("C:\\b.exe")], &[win(1, "C:\\a.exe"), win(2, "D:\\a.exe")]);
        assert_eq!(run, ["C:\\b.exe"]);
        assert_eq!(j.slots.iter().map(|s| s.window.map(|w| w.0)).collect::<Vec<_>>(), [Some(1), Some(2), None]);
        // the splash window was replaced by the real one
        j.fill(&[win(1, "C:\\a.exe"), win(2, "C:\\a.exe"), win(3, "C:\\b.exe")], 0);
        j.fill(&[win(1, "C:\\a.exe"), win(2, "C:\\a.exe"), win(4, "C:\\b.exe")], 0);
        assert_eq!(j.slots[2].window, Some((4, 0)));
    }

    /// A real window: remembered, moved and put back exactly in its place
    #[test]
    fn window_returns_to_its_place() {
        unsafe {
            let h = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("Static"), w!("place test"), WS_OVERLAPPEDWINDOW, 40, -9000, 500, 300, None, None, None, None).unwrap();
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            let seen = || { let mut r = RECT::default(); DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).unwrap(); r };
            let from = seen();
            let list = read(&[win(h.0 as isize, "C:\\t.exe")]);
            SetWindowPos(h, None, 300, -8000, 700, 500, SWP_NOZORDER | SWP_NOACTIVATE).unwrap();
            let (mut j, run) = plan(list, &[win(h.0 as isize, "C:\\t.exe")]);
            assert!(run.is_empty());
            assert_eq!(j.step(&[win(h.0 as isize, "C:\\t.exe")]), Some((1, 0)));
            let now = seen();
            let _ = DestroyWindow(h);
            for (a, b) in [(from.left, now.left), (from.top, now.top), (from.right, now.right), (from.bottom, now.bottom)] {
                assert!((a - b).abs() <= 1, "{from:?} {now:?}");
            }
        }
    }
}

//! Strefy: okno przeciągane z klawiszem Shift wskakuje w wybraną część ekranu.
//! Windows sam zgłasza początek i koniec przeciągania, więc poza nim nic tu nie działa.
use crate::config::{color, Config};
use crate::draw::Canvas;
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

type Part = (f32, f32, f32, f32);
const T: f32 = 1.0 / 3.0;
/// (nazwa w pliku, strefy jako części ekranu: x, y, szerokość, wysokość)
pub const LAYOUTS: [(&str, &[Part]); 5] = [
    ("polowy", &[(0.0, 0.0, 0.5, 1.0), (0.5, 0.0, 0.5, 1.0)]),
    ("kolumny", &[(0.0, 0.0, T, 1.0), (T, 0.0, T, 1.0), (2.0 * T, 0.0, T, 1.0)]),
    ("srodek", &[(0.0, 0.0, 0.25, 1.0), (0.25, 0.0, 0.5, 1.0), (0.75, 0.0, 0.25, 1.0)]),
    ("cwiartki", &[(0.0, 0.0, 0.5, 0.5), (0.5, 0.0, 0.5, 0.5), (0.0, 0.5, 0.5, 0.5), (0.5, 0.5, 0.5, 0.5)]),
    ("glowne", &[(0.0, 0.0, 2.0 * T, 1.0), (2.0 * T, 0.0, T, 0.5), (2.0 * T, 0.5, T, 0.5)]),
];
pub const TIMER: usize = 5;

struct Drag {
    window: HWND,
    from: RECT,
    zoomed: bool,
    monitor: HMONITOR,
    area: RECT,
    overlay: Option<(HWND, Canvas)>,
    zones: Vec<RECT>,
    active: Option<usize>,
}

thread_local! {
    static HOOK: RefCell<Option<HWINEVENTHOOK>> = const { RefCell::new(None) };
    static DRAG: RefCell<Option<Drag>> = const { RefCell::new(None) };
}

/// Włącza albo wyłącza nasłuch przeciągania okien
pub fn watch(on: bool) {
    HOOK.with(|h| {
        let mut h = h.borrow_mut();
        unsafe {
            if on && h.is_none() {
                let n = SetWinEventHook(EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND, None, Some(moved), 0, 0, WINEVENT_OUTOFCONTEXT);
                *h = (!n.is_invalid()).then_some(n);
            } else if !on {
                if let Some(n) = h.take() {
                    let _ = UnhookWinEvent(n);
                }
            }
        }
    });
}

/// Strefy na danym obszarze, z odstępem między nimi. Na pionowym monitorze układ jest obrócony.
pub fn rects(layout: &str, a: RECT, gap: i32) -> Vec<RECT> {
    let parts = LAYOUTS.iter().find(|l| l.0 == layout).unwrap_or(&LAYOUTS[0]).1;
    let (w, h) = ((a.right - a.left - gap) as f32, (a.bottom - a.top - gap) as f32);
    parts
        .iter()
        .map(|&(x, y, pw, ph)| if h > w { (y, x, ph, pw) } else { (x, y, pw, ph) })
        .map(|(x, y, pw, ph)| RECT {
            left: a.left + gap + (x * w).round() as i32,
            top: a.top + gap + (y * h).round() as i32,
            right: a.left + ((x + pw) * w).round() as i32,
            bottom: a.top + ((y + ph) * h).round() as i32,
        })
        .collect()
}

/// Strefa pod kursorem; w odstępie między strefami najbliższa
fn at(zones: &[RECT], p: POINT) -> Option<usize> {
    let far = |r: &RECT| (r.left - p.x).max(p.x - r.right).max(0) + (r.top - p.y).max(p.y - r.bottom).max(0);
    (0..zones.len()).min_by_key(|i| far(&zones[*i]))
}

fn window_rect(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe { let _ = GetWindowRect(h, &mut r); }
    r
}

unsafe extern "system" fn moved(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 {
        return;
    }
    let Some(dock) = crate::with(|d| d.hwnd) else { return };
    if event == EVENT_SYSTEM_MOVESIZESTART {
        let d = Drag { window: h, from: window_rect(h), zoomed: IsZoomed(h).as_bool(), monitor: HMONITOR::default(), area: RECT::default(), overlay: None, zones: vec![], active: None };
        DRAG.with(|x| *x.borrow_mut() = Some(d));
        SetTimer(Some(dock), TIMER, 30, None);
    } else {
        let _ = KillTimer(Some(dock), TIMER);
        let Some(d) = DRAG.with(|x| x.borrow_mut().take()) else { return };
        if let Some((o, _)) = d.overlay {
            let _ = DestroyWindow(o);
        }
        if let Some(z) = d.active.filter(|_| GetAsyncKeyState(VK_ESCAPE.0 as i32) >= 0) {
            place(d.window, d.zones[z]);
        }
    }
}

/// Wołane co chwilę, ale tylko w czasie przeciągania
pub fn tick(cfg: &Config) {
    DRAG.with(|x| {
        if let Some(d) = x.borrow_mut().as_mut() {
            d.tick(cfg)
        }
    });
}

impl Drag {
    fn tick(&mut self, cfg: &Config) {
        unsafe {
            let r = window_rect(self.window);
            // zmiana rozmiaru zgłasza się tak samo jak przesuwanie; zmaksymalizowane okno zmniejsza się samo
            let resized = !self.zoomed && (r.right - r.left != self.from.right - self.from.left || r.bottom - r.top != self.from.bottom - self.from.top);
            let still = r.left == self.from.left && r.top == self.from.top;
            // okno wjeżdżające na monitor z inną skalą też zmienia rozmiar, ale wtedy strefy są już widoczne
            if GetAsyncKeyState(VK_SHIFT.0 as i32) >= 0 || (self.overlay.is_none() && (resized || still)) {
                self.active = None;
                if let Some((o, _)) = self.overlay.take() {
                    let _ = DestroyWindow(o);
                }
                return;
            }
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let m = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
            if self.overlay.is_none() || m != self.monitor {
                self.open(m, cfg);
            }
            let now = at(&self.zones, p);
            if now != self.active {
                self.active = now;
                self.paint(cfg);
            }
        }
    }

    fn open(&mut self, m: HMONITOR, cfg: &Config) {
        unsafe {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(m, &mut i);
            (self.monitor, self.area, self.active) = (m, i.rcWork, None);
            self.zones = rects(&cfg.narzedzia.uklad_stref, self.area, (8.0 * crate::scale(m)) as i32);
            if let Some((o, _)) = self.overlay.take() {
                let _ = DestroyWindow(o);
            }
            let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            if let Ok(o) = CreateWindowExW(ex, w!("Static"), w!("Zones"), WS_POPUP, 0, 0, 1, 1, None, None, None, None) {
                let _ = ShowWindow(o, SW_SHOWNOACTIVATE);
                self.overlay = Some((o, Canvas::new(self.area.right - self.area.left, self.area.bottom - self.area.top)));
            }
        }
    }

    fn paint(&self, cfg: &Config) {
        let Some((o, c)) = &self.overlay else { return };
        c.clear();
        draw(c, &self.zones, self.area, self.active, cfg);
        c.show(*o, self.area.left, self.area.top);
    }
}

/// Wybrana strefa różni się nie tylko kolorem, ale też grubszą ramką
fn draw(c: &Canvas, zones: &[RECT], a: RECT, active: Option<usize>, cfg: &Config) {
    for (i, z) in zones.iter().enumerate() {
        let (x, y, w, h) = ((z.left - a.left) as f32, (z.top - a.top) as f32, (z.right - z.left) as f32, (z.bottom - z.top) as f32);
        let on = active == Some(i);
        c.fill(x, y, w, h, 12.0, if on { color(&cfg.akcent, 120) } else { color(&cfg.tlo, 130) });
        let t = if on { 4.0 } else { 1.5 };
        c.outline(x + t / 2.0, y + t / 2.0, w - t, h - t, 12.0, if on { color(&cfg.akcent, 255) } else { color(&cfg.tekst, 130) }, t);
    }
}

/// false = Windows nie pozwolił ruszyć okna
pub fn place(h: HWND, z: RECT) -> bool {
    unsafe {
        if IsZoomed(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let set = |r: RECT| SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
        // najpierw samo przejście na właściwy monitor, bo inna skala zmienia rozmiar okna
        if set(z).is_err() {
            return false;
        }
        // okna mają niewidoczną ramkę, więc bez poprawki zostałaby szpara
        let (r, mut seen) = (window_rect(h), RECT::default());
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut seen as *mut _ as _, size_of::<RECT>() as u32).is_err() {
            seen = r;
        }
        let _ = set(RECT { left: z.left - (seen.left - r.left), top: z.top - (seen.top - r.top), right: z.right + (r.right - seen.right), bottom: z.bottom + (r.bottom - seen.bottom) });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_fill_the_screen_without_overlap() {
        for a in [RECT { left: 0, top: 0, right: 1920, bottom: 1032 }, RECT { left: -1080, top: -300, right: 0, bottom: 1620 }] {
            for (name, parts) in LAYOUTS {
                let z = rects(name, a, 8);
                assert_eq!(z.len(), parts.len());
                assert!((parts.iter().map(|p| p.2 * p.3).sum::<f32>() - 1.0).abs() < 0.001, "{name}");
                for (i, r) in z.iter().enumerate() {
                    assert!(r.left >= a.left + 8 && r.top >= a.top + 8 && r.right <= a.right - 8 && r.bottom <= a.bottom - 8, "{name} {r:?}");
                    assert!(z[..i].iter().all(|o| r.left >= o.right || o.left >= r.right || r.top >= o.bottom || o.top >= r.bottom), "{name}");
                    assert_eq!(at(&z, POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 }), Some(i));
                }
            }
        }
        // pionowy monitor: połowy jedna nad drugą
        let z = rects("polowy", RECT { left: 0, top: 0, right: 1000, bottom: 2000 }, 0);
        assert_eq!((z[0].right, z[0].bottom, z[1].top), (1000, 1000, 1000));
    }

    /// Prawdziwe okno trafia dokładnie w strefę, licząc widoczne krawędzie
    #[test]
    fn window_lands_in_the_zone() {
        unsafe {
            let h = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("Static"), w!("zone test"), WS_OVERLAPPEDWINDOW, 0, -9000, 300, 200, None, None, None, None).unwrap();
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            let z = RECT { left: 100, top: -9000, right: 900, bottom: -8400 };
            place(h, z);
            let mut seen = RECT::default();
            DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut seen as *mut _ as _, size_of::<RECT>() as u32).unwrap();
            let _ = DestroyWindow(h);
            assert_eq!(seen, z);
        }
    }
}

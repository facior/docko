//! A reminder before an event: a small window in the top right corner. It disappears on a click or after the given time.
use crate::config::{color, Config};
use crate::draw::Canvas;
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

thread_local!(static OPEN: RefCell<Vec<(HWND, Canvas)>> = const { RefCell::new(vec![]) });

pub fn register(module: HINSTANCE) {
    unsafe {
        let c = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: w!("DockInfo"), hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&c);
    }
}

pub fn any() -> bool {
    OPEN.with(|o| o.borrow().len()) > 0
}

pub fn show(title: &str, when: &str, bar: &str, cfg: &Config, s: f32, ms: u32, test: bool) {
    let (w, h) = (340.0, 78.0);
    let c = Canvas::new((w * s) as i32, (h * s) as i32);
    c.clear();
    c.fill(0.0, 0.0, w * s, h * s, 14.0 * s, color(&cfg.background, 250));
    c.outline(0.5, 0.5, w * s - 1.0, h * s - 1.0, 14.0 * s, color(&cfg.border, 220), 1.0);
    c.fill(16.0 * s, 18.0 * s, 4.0 * s, 42.0 * s, 2.0 * s, color(bar, 255));
    c.label(title, 30.0 * s, 14.0 * s, (w - 76.0) * s, 26.0 * s, 15.0 * s, true, color(&cfg.text, 255));
    c.label(when, 30.0 * s, 39.0 * s, (w - 76.0) * s, 22.0 * s, 13.0 * s, false, color(&cfg.text, 180));
    c.glyph("\u{E711}", (w - 38.0) * s, 10.0 * s, 28.0 * s, 28.0 * s, 10.0 * s, color(&cfg.text, 160));
    unsafe {
        let ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let Ok(hwnd) = CreateWindowExW(ex, w!("DockInfo"), w!("Reminder"), WS_POPUP, 0, 0, 1, 1, None, None, None, None) else { return };
        let a = crate::work_area();
        let n = OPEN.with(|o| o.borrow().len()) as f32;
        c.show(hwnd, a.right - ((w + 16.0) * s) as i32, a.top + ((16.0 + n * (h + 10.0)) * s) as i32 - if test { 10_000 } else { 0 });
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(Some(hwnd), 1, ms, None);
        OPEN.with(|o| o.borrow_mut().push((hwnd, c)));
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONUP | WM_TIMER => { let _ = DestroyWindow(hwnd); }
        WM_NCDESTROY => OPEN.with(|o| {
            if let Ok(mut o) = o.try_borrow_mut() {
                o.retain(|x| x.0 != hwnd);
            }
        }),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

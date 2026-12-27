//! Blur of what is behind the dock. A layered window can't blur anything, so a second, empty window lies right below it.
use std::cell::RefCell;
use windows::core::{s, w};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

#[repr(C)]
struct Accent {
    state: u32,
    flags: u32,
    color: u32,
    animation: u32,
}
#[repr(C)]
struct Data {
    attribute: u32,
    data: *mut Accent,
    size: usize,
}
const ACRYLIC: u32 = 4;
/// Windows 11 can round the corners of a window, but only by this much (at 100% scale)
const ROUND: f32 = 8.0;

struct State {
    hwnd: HWND,
    /// rounding of the corners, 0 on Windows 10
    round: f32,
}
thread_local!(static WINDOW: RefCell<Option<State>> = const { RefCell::new(None) });

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_ERASEBKGND { LRESULT(1) } else { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn create() -> Option<State> {
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module.into(), lpszClassName: w!("DockBlur"), ..Default::default() });
        let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, w!("DockBlur"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(module.into()), None).ok()?;
        // not in the headers, but the Windows taskbar itself uses it; without it the dock is simply not blurred
        type Set = unsafe extern "system" fn(HWND, *mut Data) -> i32;
        if let Some(f) = GetProcAddress(GetModuleHandleW(w!("user32.dll")).ok()?, s!("SetWindowCompositionAttribute")) {
            // color 0 would turn the effect off
            let mut a = Accent { state: ACRYLIC, flags: 0, color: 0x01000000, animation: 0 };
            std::mem::transmute::<_, Set>(f)(hwnd, &mut Data { attribute: 19, data: &mut a, size: size_of::<Accent>() });
        }
        // no thin line around it; the dock has its own border
        let none = 0xFFFFFFFEu32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &none as *const _ as _, 4);
        let rounded = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND as *const _ as _, 4).is_ok();
        Some(State { hwnd, round: if rounded { ROUND } else { 0.0 } })
    }
}

/// The blur ignores the shape of its window, so with rounder corners it has to be a little smaller to stay inside the dock
fn inset(dock: f32, blur: f32) -> i32 {
    ((dock - blur).max(0.0) * (1.0 - std::f32::consts::FRAC_1_SQRT_2)).ceil() as i32
}

/// `at` = left, top, width, height and rounding on the screen; None = no blur right now
pub fn place(dock: HWND, at: Option<(i32, i32, i32, i32, i32)>) {
    WINDOW.with_borrow_mut(|b| unsafe {
        let Some((x, y, w, h, r)) = at.filter(|a| a.2 > 2 && a.3 > 2) else {
            if let Some(s) = b { let _ = ShowWindow(s.hwnd, SW_HIDE); }
            return;
        };
        if b.is_none() {
            *b = create();
        }
        let Some(s) = b else { return };
        let d = inset(r as f32, s.round * GetDpiForWindow(s.hwnd) as f32 / 96.0);
        let _ = SetWindowPos(s.hwnd, Some(dock), x + d, y + d, (w - 2 * d).max(1), (h - 2 * d).max(1), SWP_NOACTIVATE | SWP_SHOWWINDOW);
    });
}

pub fn close() {
    WINDOW.with_borrow_mut(|b| if let Some(s) = b.take() { unsafe { let _ = DestroyWindow(s.hwnd); } });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_inside_the_dock() {
        assert_eq!((inset(4.0, 8.0), inset(8.0, 8.0), inset(18.0, 8.0), inset(18.0, 0.0)), (0, 0, 3, 6));
    }

    /// Shows the blur for a moment, to be looked at: cargo test on_screen -- --ignored
    #[test]
    #[ignore = "pokazuje rozmycie na ekranie"]
    fn on_screen() {
        place(HWND::default(), Some((8, 8, 300, 62, 18)));
        unsafe {
            let end = windows::Win32::System::SystemInformation::GetTickCount64() + 1500;
            let mut m = MSG::default();
            while windows::Win32::System::SystemInformation::GetTickCount64() < end {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        }
        close();
    }
}

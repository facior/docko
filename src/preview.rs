//! Window previews after hovering over an icon. Windows (DWM) draws the thumbnails, so they don't use the dock's memory.
use crate::config::{color, Config};
use crate::draw::Canvas;
use crate::Edge;
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::UI::WindowsAndMessaging::*;

const TW: f32 = 208.0;
const TH: f32 = 152.0;
const MAX: usize = 6;

struct Popup {
    hwnd: HWND,
    canvas: Canvas,
    windows: Vec<(isize, String)>,
    thumbs: Vec<isize>,
    cfg: Config,
    s: f32,
    tall: bool,
    /// (tile, whether over the close button)
    hot: Option<(usize, bool)>,
    away: u8,
}

thread_local!(static POPUP: RefCell<Option<Popup>> = const { RefCell::new(None) });

fn with<R>(f: impl FnOnce(&mut Popup) -> R) -> Option<R> {
    POPUP.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.as_mut().map(f)))
}

pub fn register(module: HINSTANCE) {
    unsafe {
        let c = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: w!("DockPodglad"), hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&c);
    }
}

pub fn shown() -> bool {
    POPUP.with(|p| p.try_borrow().map_or(true, |p| p.is_some()))
}

pub fn close() {
    if let Some(p) = POPUP.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.take())) {
        unsafe {
            for t in p.thumbs {
                let _ = DwmUnregisterThumbnail(t);
            }
            let _ = DestroyWindow(p.hwnd);
        }
    }
}

/// `at` is the point at the icon that the window keeps away from; `area` is the screen it has to fit on.
pub fn show(windows: Vec<(isize, String)>, at: POINT, edge: Edge, area: RECT, cfg: &Config, s: f32) {
    if with(|p| p.windows.iter().map(|w| w.0).eq(windows.iter().take(MAX).map(|w| w.0))) == Some(true) {
        return;
    }
    close();
    let windows: Vec<_> = windows.into_iter().take(MAX).collect();
    let (n, tall) = (windows.len() as f32, edge != Edge::Bottom);
    let (w, h) = if tall { (TW + 12.0, n * TH + 12.0) } else { (n * TW + 12.0, TH + 12.0) };
    let (w, h) = ((w * s) as i32, (h * s) as i32);
    let (x, y) = match edge {
        Edge::Bottom => (at.x - w / 2, at.y - h),
        Edge::Left => (at.x, at.y - h / 2),
        Edge::Right => (at.x - w, at.y - h / 2),
    };
    let (x, y) = (x.min(area.right - w - 4).max(area.left + 4), y.min(area.bottom - h - 4).max(area.top + 4));
    unsafe {
        let Ok(hwnd) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("DockPodglad"), w!("Window previews"), WS_POPUP, x, y, w, h, None, None, None, None) else { return };
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let mut p = Popup { hwnd, canvas: Canvas::new(w, h), windows, thumbs: vec![], cfg: cfg.clone(), s, tall, hot: None, away: 0 };
        for i in 0..p.windows.len() {
            if let Some(t) = p.thumbnail(i) {
                p.thumbs.push(t);
            }
        }
        p.paint();
        POPUP.with(|c| *c.borrow_mut() = Some(p));
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(Some(hwnd), 1, 100, None);
    }
}

impl Popup {
    fn tile(&self, i: usize) -> (f32, f32) {
        if self.tall { (6.0, 6.0 + i as f32 * TH) } else { (6.0 + i as f32 * TW, 6.0) }
    }

    unsafe fn thumbnail(&self, i: usize) -> Option<isize> {
        let t = DwmRegisterThumbnail(self.hwnd, HWND(self.windows[i].0 as _)).ok()?;
        let size = DwmQueryThumbnailSourceSize(t).unwrap_or(SIZE { cx: 16, cy: 9 });
        let (x, y) = self.tile(i);
        let (aw, ah) = ((TW - 20.0) * self.s, (TH - 44.0) * self.s);
        let k = (aw / size.cx.max(1) as f32).min(ah / size.cy.max(1) as f32).min(1.0);
        let (w, h) = (size.cx as f32 * k, size.cy as f32 * k);
        let (l, t0) = ((x + 10.0) * self.s + (aw - w) / 2.0, (y + 34.0) * self.s + (ah - h) / 2.0);
        let p = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE,
            rcDestination: RECT { left: l as i32, top: t0 as i32, right: (l + w) as i32, bottom: (t0 + h) as i32 },
            fVisible: true.into(),
            ..Default::default()
        };
        let _ = DwmUpdateThumbnailProperties(t, &p);
        Some(t)
    }

    fn paint(&self) {
        let (c, s) = (&self.canvas, self.s);
        let ink = color(&self.cfg.text, 255);
        c.fill(-2.0, -2.0, c.w as f32 + 4.0, c.h as f32 + 4.0, 0.0, color(&self.cfg.background, 255));
        for (i, (_, title)) in self.windows.iter().enumerate() {
            let (x, y) = self.tile(i);
            let hot = self.hot.filter(|h| h.0 == i);
            if hot.is_some() {
                c.fill(x * s, y * s, TW * s, TH * s, 8.0 * s, color(&self.cfg.text, 34));
            }
            c.label(title, (x + 8.0) * s, (y + 5.0) * s, (TW - 44.0) * s, 24.0 * s, 12.0 * s, false, ink);
            if hot == Some((i, true)) {
                c.fill((x + TW - 31.0) * s, (y + 5.0) * s, 26.0 * s, 24.0 * s, 6.0 * s, 0xffd13438);
            }
            c.glyph("\u{E711}", (x + TW - 31.0) * s, (y + 5.0) * s, 26.0 * s, 24.0 * s, 10.0 * s, if hot == Some((i, true)) { 0xffffffff } else { color(&self.cfg.text, 170) });
        }
        unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
    }

    fn hit(&self, lp: LPARAM) -> Option<(usize, bool)> {
        let (x, y) = (lp.0 as i16 as f32 / self.s, (lp.0 >> 16) as i16 as f32 / self.s);
        (0..self.windows.len()).find_map(|i| {
            let (tx, ty) = self.tile(i);
            let (dx, dy) = (x - tx, y - ty);
            (dx >= 0.0 && dx < TW && dy >= 0.0 && dy < TH).then_some((i, dx > TW - 33.0 && dy < 31.0))
        })
    }
}

/// The cursor is over the preview (with some room for moving there from the dock)
pub fn near(p: POINT) -> bool {
    with(|o| unsafe {
        let mut r = RECT::default();
        let _ = GetWindowRect(o.hwnd, &mut r);
        let m = (14.0 * o.s) as i32;
        p.x >= r.left - m && p.x <= r.right + m && p.y >= r.top - m && p.y <= r.bottom + m
    })
    .unwrap_or(false)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            if with(|p| p.canvas.blit(dc)).is_none() {
                crate::draw::blit_last(hwnd, dc);
            }
            let _ = EndPaint(hwnd, &ps);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => {
            with(|p| {
                let h = p.hit(lp);
                if h != p.hot {
                    p.hot = h;
                    p.paint();
                }
            });
        }
        WM_LBUTTONUP | WM_MBUTTONUP => {
            let Some(Some((w, cross))) = with(|p| p.hit(lp).map(|(i, x)| (p.windows[i].0, x))) else { return LRESULT(0) };
            close();
            if cross || msg == WM_MBUTTONUP {
                let _ = PostMessageW(Some(HWND(w as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
            } else {
                crate::activate(w);
            }
        }
        WM_TIMER => {
            let mut q = POINT::default();
            let _ = GetCursorPos(&mut q);
            let keep = near(q) || crate::with(|d| d.hovering()).unwrap_or(true);
            let gone = with(|p| {
                p.away = if keep { 0 } else { p.away + 1 };
                p.away >= 3
            });
            if gone == Some(true) {
                close();
            }
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

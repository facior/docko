//! A macOS-style top bar: app name, widgets, search, quick settings and the clock.
use crate::config::{color, Config};
use crate::draw::Canvas;
use crate::widgets::{self, Live, Shown};
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const HEIGHT: f32 = 30.0;

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Menu,
    Start,
    Search,
    Quick,
    Clock,
    Link(String),
    Live(Live),
}

struct Bar {
    hwnd: HWND,
    canvas: Canvas,
    areas: Vec<(f32, f32, Act)>,
    hover: Option<Act>,
    key: String,
    reserved: bool,
}

pub struct View<'a> {
    pub cfg: &'a Config,
    pub widgets: &'a [Shown],
    pub program: String,
    pub clock: String,
    pub scale: f32,
    pub hidden: bool,
    pub test: bool,
    /// takes up space on the screen, so that windows end below the bar
    pub reserve: bool,
    /// the whole monitor that the bar is on
    pub area: RECT,
    /// top edge of the space for windows on this monitor
    pub top: i32,
}

thread_local!(static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) });

fn with<R>(f: impl FnOnce(&mut Bar) -> R) -> Option<R> {
    BAR.with(|b| b.try_borrow_mut().ok().and_then(|mut b| b.as_mut().map(f)))
}

pub fn register(module: HINSTANCE) {
    unsafe {
        let c = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: w!("DockGora"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&c);
    }
}

fn data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APP + 1, uEdge: ABE_TOP, ..Default::default() }
}

/// true = the bar was drawn again
pub fn sync(v: &View) -> bool {
    if !v.cfg.top_bar {
        close();
        return false;
    }
    BAR.with(|b| {
        let Ok(mut b) = b.try_borrow_mut() else { return false };
        if b.is_none() {
            let ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let Ok(hwnd) = (unsafe { CreateWindowExW(ex, w!("DockGora"), w!("Top bar"), WS_POPUP, 0, 0, 1, 1, None, None, None, None) }) else { return false };
            *b = Some(Bar { hwnd, canvas: Canvas::new(1, 1), areas: vec![], hover: None, key: String::new(), reserved: false });
        }
        b.as_mut().unwrap().update(v)
    })
}

pub fn close() {
    BAR.with(|b| {
        if let Some(b) = b.try_borrow_mut().ok().and_then(|mut b| b.take()) {
            unsafe {
                if b.reserved {
                    SHAppBarMessage(ABM_REMOVE, &mut data(b.hwnd));
                }
                let _ = DestroyWindow(b.hwnd);
            }
        }
    });
}

pub fn snapshot(path: &str) {
    with(|b| b.canvas.save_png(&format!("{path}-pasek.png")));
}

/// The bar in the preview in the settings window
pub fn preview(c: &Canvas, x: f32, y: f32, w: f32, h: f32) {
    with(|b| c.canvas(&b.canvas, x, y, w / b.canvas.w as f32, (x, y, w, h)));
}

impl Bar {
    fn update(&mut self, v: &View) -> bool {
        let s = v.scale;
        let (sw, h) = (v.area.right - v.area.left, (HEIGHT * s).round() as i32);
        // Explorer forgets the reservation after it restarts
        if v.reserve && (!self.reserved || v.top < v.area.top + h) {
            unsafe {
                let mut d = data(self.hwnd);
                SHAppBarMessage(ABM_REMOVE, &mut d);
                SHAppBarMessage(ABM_NEW, &mut d);
                d.rc = RECT { bottom: v.area.top + h, ..v.area };
                SHAppBarMessage(ABM_QUERYPOS, &mut d);
                d.rc.bottom = d.rc.top + h;
                SHAppBarMessage(ABM_SETPOS, &mut d);
            }
            self.reserved = true;
        }
        let cfg = v.cfg;
        let shown: Vec<String> = v.widgets.iter().map(Shown::key).collect();
        let key = format!("{:?} {} {} {} {} {} {} {sw} {s} {} {:?} {:?}", cfg.style, cfg.background, cfg.opacity, cfg.border, cfg.accent, cfg.text, v.clock, v.hidden, (&v.program, v.test), (&self.hover, shown, v.area.left, v.area.top));
        if key == self.key {
            return false;
        }
        self.key = key;
        if (sw, h) != (self.canvas.w, self.canvas.h) {
            self.canvas = Canvas::new(sw, h);
        }
        let c = &self.canvas;
        c.font(&cfg.style);
        let (w, h) = (sw as f32, h as f32);
        let (ink, accent) = (color(&cfg.text, 255), color(&cfg.accent, 255));
        c.clear();
        c.fill(-2.0, -2.0, w + 4.0, h + 2.0, 0.0, color(&cfg.background, (cfg.opacity * 255 / 100).max(2)));
        c.fill(0.0, h - 1.0, w, 1.0, 0.0, color(&cfg.border, 120));
        let mut areas = vec![];
        let mut area = |x: f32, aw: f32, act: Act| {
            if self.hover.as_ref() == Some(&act) {
                c.fill(x, 3.0 * s, aw, h - 7.0 * s, 6.0 * s, color(&cfg.text, 38));
            }
            areas.push((x, aw, act));
        };
        let measure = |t: &str, bold: bool| c.text(t, 0.0, 0.0, 4000.0, 60.0, 13.0 * s, bold, 0, false);

        area(8.0 * s, 32.0 * s, Act::Menu);
        for (i, k) in [7.0, 13.0, 10.0].into_iter().enumerate() {
            c.fill((17.0 + i as f32 * 5.5) * s, h / 2.0 + (6.0 - k) * s, 4.0 * s, k * s, 1.5 * s, if i == 1 { accent } else { ink });
        }
        area(42.0 * s, 30.0 * s, Act::Start);
        c.glyph("\u{E71D}", 42.0 * s, 0.0, 30.0 * s, h, 13.0 * s, ink);
        c.label(&v.program, 80.0 * s, 0.0, w * 0.35, h - 1.0, 13.0 * s, true, ink);

        let mut x = w - 10.0 * s;
        let tw = measure(&v.clock, true) + 14.0 * s;
        x -= tw;
        area(x, tw, Act::Clock);
        c.text(&v.clock, x, 0.0, tw, h - 1.0, 13.0 * s, true, ink, true);
        for (g, act) in [("\u{E9E9}", Act::Quick), ("\u{E721}", Act::Search)] {
            x -= 34.0 * s;
            area(x, 32.0 * s, act);
            c.glyph(g, x, 0.0, 32.0 * s, h, 14.0 * s, ink);
        }
        x -= 6.0 * s;
        for i in v.widgets.iter().rev() {
            let (glyph, text) = (i.widget.glyph(), i.line());
            let iw = if glyph.is_empty() { 0.0 } else { 20.0 * s };
            let ww = (measure(&text, false) + iw + 14.0 * s).min(260.0 * s);
            x -= ww + 2.0 * s;
            // widgets don't run into the app name
            if x < w * 0.4 {
                break;
            }
            if let Some(k) = i.live {
                area(x, ww, Act::Live(k));
            } else if widgets::safe_link(&i.widget.link) {
                area(x, ww, Act::Link(i.widget.link.clone()));
            }
            if iw > 0.0 {
                c.glyph(&glyph, x + 5.0 * s, 0.0, 20.0 * s, h, 13.0 * s, accent);
            }
            c.label(&text, x + iw + 6.0 * s, 0.0, ww - iw - 4.0 * s, h - 1.0, 13.0 * s, false, ink);
        }
        self.areas = areas;
        c.show(self.hwnd, v.area.left, v.area.top - if v.test { 10_000 } else { 0 });
        unsafe { let _ = ShowWindow(self.hwnd, if v.hidden { SW_HIDE } else { SW_SHOWNOACTIVATE }); }
        true
    }

    fn hit(&self, lp: LPARAM) -> Option<Act> {
        let x = lp.0 as i16 as f32;
        self.areas.iter().find(|a| x >= a.0 && x < a.0 + a.1).map(|a| a.2.clone())
    }

    fn set_hover(&mut self, a: Option<Act>) -> bool {
        let changed = a != self.hover;
        self.hover = a;
        changed
    }
}

/// A system hotkey, e.g. Win+S
pub fn keys(v: &[VIRTUAL_KEY]) {
    let key = |k: &VIRTUAL_KEY, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: *k, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } } };
    let all: Vec<INPUT> = v.iter().map(|k| key(k, false)).chain(v.iter().rev().map(|k| key(k, true))).collect();
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
}

fn menu(hwnd: HWND) {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (i, t) in ["Ustawienia Docko", "Ustawienia Windows", "O tym komputerze"].into_iter().enumerate() {
            let _ = AppendMenuW(m, MF_STRING, i + 1, &crate::lang::wide(t));
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, MF_STRING, 4, &crate::lang::wide("Zakończ Docko"));
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD, r.left + 8, r.bottom, None, hwnd, None).0;
        let _ = DestroyMenu(m);
        match cmd {
            1 => crate::settings(),
            2 => crate::open("ms-settings:"),
            3 => crate::open("ms-settings:about"),
            4 => crate::quit(),
            _ => {}
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEMOVE | WM_MOUSELEAVE => {
            if with(|b| { let a = if msg == WM_MOUSEMOVE { b.hit(lp) } else { None }; b.set_hover(a) }) == Some(true) {
                crate::with(|d| d.extras(false));
            }
            if msg == WM_MOUSEMOVE {
                let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 });
            }
        }
        WM_LBUTTONUP => match with(|b| b.hit(lp)).flatten() {
            Some(Act::Menu) => menu(hwnd),
            Some(Act::Start) => keys(&[VK_LWIN]),
            Some(Act::Search) => keys(&[VK_LWIN, VK_S]),
            Some(Act::Quick) => keys(&[VK_LWIN, VK_A]),
            Some(Act::Clock) => keys(&[VK_LWIN, VK_N]),
            Some(Act::Link(k)) => crate::open(&k),
            Some(Act::Live(k)) => {
                crate::live::click(k, false);
                crate::with(|d| d.refresh_live());
            }
            None => {}
        },
        WM_MOUSEWHEEL => {
            // screen coordinates
            let mut p = POINT { x: lp.0 as i16 as i32, y: 0 };
            let _ = ScreenToClient(hwnd, &mut p);
            if matches!(with(|b| b.hit(LPARAM(p.x as isize))).flatten(), Some(Act::Live(Live::Volume | Live::Music))) {
                crate::live::change_volume((wp.0 >> 16) as i16 as i32 / 120);
                crate::with(|d| d.refresh_live());
            }
        }
        WM_RBUTTONUP => menu(hwnd),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

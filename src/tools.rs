//! The Tools tab. Search, the color picker and text from the screen run in a separate process that lives only as long
//! as its window, so they use no memory when idle. The dock itself handles always on top and keeping the computer awake.
use crate::config::{color, Config};
use crate::draw::{Canvas, Image};
use crate::lang::{self, tr};
use crate::{apps, notice};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;
use windows::core::{w, HSTRING, PWSTR};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::System::{Com::*, DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, Power::SetSuspendState, Shutdown::LockWorkStation};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const SEARCH: usize = 0;
pub const COLOR: usize = 1;
pub const TEXT: usize = 2;
pub const PIN: usize = 3;
pub const CLIP: usize = 4;
const NAMES: [&str; 3] = ["szukajka", "kolory", "tekst"];

// ---------- hotkeys

/// "Ctrl+Alt+F" -> (modifiers, key)
pub fn parse_key(s: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut m = HOT_KEY_MODIFIERS(0);
    let mut key = None;
    for p in s.split('+').map(|p| p.trim().to_uppercase()) {
        match p.as_str() {
            "CTRL" => m |= MOD_CONTROL,
            "ALT" => m |= MOD_ALT,
            "SHIFT" => m |= MOD_SHIFT,
            "WIN" => m |= MOD_WIN,
            _ if key.is_some() => return None,
            "SPACE" => key = Some(VK_SPACE.0 as u32),
            _ if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => key = Some(p.as_bytes()[0] as u32),
            _ => key = Some(p.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n))? + VK_F1.0 as u32 - 1),
        }
    }
    // Shift alone with a letter is ordinary typing
    key.filter(|_| m.0 & (MOD_CONTROL | MOD_ALT | MOD_WIN).0 != 0).map(|k| (m, k))
}

fn key_name(m: HOT_KEY_MODIFIERS, k: u32) -> Option<String> {
    let key = match k {
        0x20 => "Space".into(),
        0x30..=0x39 | 0x41..=0x5a => (k as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", k - 0x6f),
        _ => return None,
    };
    let mods = [(MOD_WIN, "Win"), (MOD_CONTROL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift")];
    Some(mods.iter().filter(|x| m.0 & x.0 .0 != 0).map(|x| x.1).chain([key.as_str()]).collect::<Vec<_>>().join("+"))
}

/// The letter that Ctrl+Alt (that is AltGr) types with this key on this keyboard, e.g. ą
fn altgr(m: HOT_KEY_MODIFIERS, k: u32) -> Option<String> {
    if m.0 & (MOD_CONTROL | MOD_ALT).0 != (MOD_CONTROL | MOD_ALT).0 || m.0 & MOD_WIN.0 != 0 {
        return None;
    }
    let mut state = [0u8; 256];
    state[VK_CONTROL.0 as usize] = 0x80;
    state[VK_MENU.0 as usize] = 0x80;
    if m.0 & MOD_SHIFT.0 != 0 {
        state[VK_SHIFT.0 as usize] = 0x80;
    }
    let mut b = [0u16; 8];
    // 4 = doesn't change the keyboard state
    let n = unsafe { ToUnicodeEx(k, 0, &state, &mut b, 4, Some(GetKeyboardLayout(0))) };
    (n != 0).then(|| apps::wide(&b)).filter(|s| s.chars().all(|c| !c.is_control()))
}

/// The hotkey pressed in the settings. None = only Ctrl, Alt, Shift or Win were pressed so far.
pub fn pressed(key: u32) -> Option<Result<String, String>> {
    if [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].iter().any(|k| k.0 as u32 == key) {
        return None;
    }
    let mut m = HOT_KEY_MODIFIERS(0);
    for (k, f) in [(VK_CONTROL, MOD_CONTROL), (VK_MENU, MOD_ALT), (VK_SHIFT, MOD_SHIFT), (VK_LWIN, MOD_WIN), (VK_RWIN, MOD_WIN)] {
        if unsafe { GetKeyState(k.0 as i32) } < 0 {
            m |= f;
        }
    }
    let name = key_name(m, key).filter(|n| parse_key(n).is_some());
    Some(match (name, altgr(m, key)) {
        (None, _) => Err("Użyj Ctrl, Alt lub Win razem z literą, cyfrą, spacją albo F1-F24".into()),
        (_, Some(l)) => Err(format!("Ten skrót wpisuje na Twojej klawiaturze znak {l}. Wybierz inny")),
        (Some(n), _) => Ok(n),
    })
}

// ---------- launching from the dock

/// A tool's hotkey. Pressing the same one again closes the open window.
pub fn run(i: usize, cfg: &Config, s: f32, test: bool) {
    if i == PIN {
        return pin(cfg, s, test);
    }
    if i == CLIP {
        return crate::clip::open(cfg, test);
    }
    unsafe {
        if let Ok(h) = FindWindowW(w!("DockNarzedzie"), None) {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            // without a title it is hidden and only waits for the app it launched
            if GetWindowTextLengthW(h) != 0 {
                return;
            }
        }
        let Ok(exe) = std::env::current_exe() else { return };
        let mut c = std::process::Command::new(exe);
        c.args(["--narzedzie", NAMES[i]]);
        if test {
            c.arg("--test");
        }
        if let Ok(p) = c.spawn() {
            // the dock received the hotkey, so it is the one that can hand the foreground over to the new window
            let _ = AllowSetForegroundWindow(p.id());
        }
    }
}

// ---------- always on top

thread_local!(static PINNED: RefCell<Vec<isize>> = const { RefCell::new(vec![]) });

fn set_top(h: HWND, on: bool, border: u32) -> bool {
    unsafe {
        if SetWindowPos(h, Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE).is_err() {
            return false;
        }
        // Windows 11 draws the frame color itself; older versions ignore it
        let c = if on { bgr(border).0 } else { DWMWA_COLOR_DEFAULT };
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &c as *const _ as _, 4);
        true
    }
}

fn pin(cfg: &Config, s: f32, test: bool) {
    let h = unsafe { GetForegroundWindow() };
    let (title, sub) = toggle(h, cfg);
    notice::show(&lang::message(&title), &sub, &cfg.accent, cfg, s, 2500, test);
}

fn toggle(h: HWND, cfg: &Config) -> (String, String) {
    let (mut class, mut t, mut pid) = ([0u16; 64], [0u16; 200], 0);
    unsafe {
        GetClassNameW(h, &mut class);
        GetWindowTextW(h, &mut t);
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    if h.is_invalid() || pid == std::process::id() || ["Progman", "WorkerW", "Shell_TrayWnd", "XamlExplorerHostIslandWindow"].contains(&apps::wide(&class).as_str()) {
        return ("Najpierw kliknij okno, które chcesz przypiąć".into(), String::new());
    }
    let on = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 == 0;
    let title = apps::wide(&t);
    if !set_top(h, on, color(&cfg.accent, 255)) {
        // an app run as administrator
        return ("Windows nie pozwala przypiąć tego okna".into(), title);
    }
    PINNED.with(|p| {
        let mut p = p.borrow_mut();
        p.retain(|x| *x != h.0 as isize);
        if on {
            p.push(h.0 as isize);
        }
    });
    (if on { "Okno jest zawsze na wierzchu" } else { "Okno nie jest już na wierzchu" }.into(), title)
}

/// Turning off the tool or the dock: pinned windows return to the normal order.
pub fn release() {
    for h in PINNED.with(|p| std::mem::take(&mut *p.borrow_mut())) {
        set_top(HWND(h as _), false, 0);
    }
}

// ---------- shared by the tool windows

pub fn bgr(argb: u32) -> COLORREF {
    COLORREF((argb & 255) << 16 | argb & 0xff00 | argb >> 16 & 255)
}

pub fn copy(text: &str, test: bool) -> bool {
    if test {
        return std::fs::write(crate::config::path().with_file_name("narzedzie.txt"), text).is_ok();
    }
    let t: Vec<u16> = text.replace('\n', "\r\n").encode_utf16().chain([0]).collect();
    unsafe {
        // the clipboard may be busy for a moment with another program
        if !(0..10).any(|i| OpenClipboard(None).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(20 * i)); false }) {
            return false;
        }
        let ok = EmptyClipboard().is_ok()
            && GlobalAlloc(GMEM_MOVEABLE, t.len() * 2).is_ok_and(|m| {
                let p = GlobalLock(m) as *mut u16;
                if p.is_null() {
                    return false;
                }
                std::ptr::copy_nonoverlapping(t.as_ptr(), p, t.len());
                let _ = GlobalUnlock(m);
                SetClipboardData(13 /* CF_UNICODETEXT */, Some(HANDLE(m.0))).is_ok()
            });
        let _ = CloseClipboard();
        ok
    }
}

/// The monitor with the cursor: (whole, without taskbars, scale)
pub fn screen() -> (RECT, RECT, f32) {
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let m = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut i);
        (i.rcMonitor, i.rcWork, crate::scale(m))
    }
}

/// The `--narzedzie name` process
pub fn main(name: &str, test: bool) {
    let cfg = std::fs::read_to_string(crate::config::path()).ok().and_then(|t| crate::config::parse(&t).ok()).unwrap_or_default();
    let cfg = crate::auto::themed(cfg, crate::auto::light());
    let Ok(module) = (unsafe { GetModuleHandleW(None) }) else { return };
    let (_, _, s) = screen();
    let (title, sub, bar) = match NAMES.iter().position(|n| *n == name) {
        Some(SEARCH) => return search(cfg, module.into(), test),
        Some(COLOR) => {
            let Some((shot, r)) = overlay(false, &cfg, module.into(), test) else { return };
            let c = shot.pixel(r.left, r.top) & 0xffffff;
            let hex = format!("#{c:06X}");
            if copy(&hex, test) { (format!("Skopiowano {hex}"), rgb(c), hex) } else { ("Schowek jest zajęty, spróbuj jeszcze raz".into(), hex.clone(), hex) }
        }
        Some(TEXT) => {
            let Some((shot, r)) = overlay(true, &cfg, module.into(), test) else { return };
            let px = part(&shot, r);
            drop(shot);
            // recognition waits for its result, which only a thread without windows may do
            let bar = cfg.accent.clone();
            match std::thread::spawn(move || recognize(px)).join().unwrap_or_else(|_| Err(String::new())) {
                Ok(t) if t.is_empty() => ("Nie znaleziono tekstu".into(), tr("Zaznacz większy fragment albo powiększ tekst").into(), bar),
                Ok(t) if copy(&t, test) => ("Skopiowano tekst".into(), t.lines().next().unwrap_or("").into(), bar),
                Ok(_) => ("Schowek jest zajęty, spróbuj jeszcze raz".into(), String::new(), bar),
                Err(_) => ("Nie udało się rozpoznać tekstu".into(), tr("Sprawdź języki w Ustawieniach Windows").into(), bar),
            }
        }
        _ => return,
    };
    notice::register(module.into());
    notice::show(&lang::message(&title), &sub, &bar, &cfg, s, 2500, test);
    let mut m = MSG::default();
    unsafe {
        while notice::any() && GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    }
}

fn rgb(c: u32) -> String {
    format!("rgb({}, {}, {})", c >> 16 & 255, c >> 8 & 255, c & 255)
}

// ---------- text from the screen

/// The selected area, enlarged, with a margin in the background color: this way the engine reads small letters better.
fn part(shot: &Canvas, r: RECT) -> (i32, i32, Vec<u8>) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let k = (4000.0 / w.max(h) as f32).min(2.0);
    let c = Canvas::new((w as f32 * k) as i32 + 40, (h as f32 * k) as i32 + 40);
    c.fill(-9.0, -9.0, c.w as f32 + 18.0, c.h as f32 + 18.0, 0.0, 0xff000000 | shot.pixel(r.left, r.top));
    c.canvas(shot, 20.0 - r.left as f32 * k, 20.0 - r.top as f32 * k, k, (20.0, 20.0, w as f32 * k, h as f32 * k));
    (c.w, c.h, c.bytes())
}

fn recognize((w, h, px): (i32, i32, Vec<u8>)) -> Result<String, String> {
    let read = || -> windows::core::Result<String> {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let d = DataWriter::new()?;
        d.WriteBytes(&px)?;
        let b = SoftwareBitmap::CreateCopyFromBuffer(&d.DetachBuffer()?, BitmapPixelFormat::Bgra8, w, h)?;
        let e = OcrEngine::TryCreateFromUserProfileLanguages().or_else(|_| OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&HSTRING::from("en"))?))?;
        let lines: Vec<String> = e.RecognizeAsync(&b)?.get()?.Lines()?.into_iter().filter_map(|l| l.Text().ok()).map(|t| t.to_string()).collect();
        Ok(lines.join("\n"))
    };
    read().map_err(|e| e.message())
}

// ---------- choosing a point or an area of the screen

/// magnifier: this many screen pixels per side, each of this size
const CELLS: i32 = 11;
const CELL: i32 = 13;

struct Overlay {
    hwnd: HWND,
    /// selecting an area instead of a point
    area: bool,
    cfg: Config,
    s: f32,
    shot: Canvas,
    dim: Option<Canvas>,
    origin: POINT,
    from: Option<POINT>,
    at: POINT,
    /// the magnifier with the color, or the hint at the top
    tip: HWND,
    done: Option<RECT>,
    test: bool,
}

thread_local!(static OVERLAY: RefCell<Option<Overlay>> = const { RefCell::new(None) });

fn over<R>(f: impl FnOnce(&mut Overlay) -> R) -> Option<R> {
    OVERLAY.with(|o| o.try_borrow_mut().ok().and_then(|mut o| o.as_mut().map(f)))
}

fn between(a: POINT, b: POINT) -> RECT {
    RECT { left: a.x.min(b.x), top: a.y.min(b.y), right: a.x.max(b.x), bottom: a.y.max(b.y) }
}

impl Overlay {
    /// The monitor under the cursor in window coordinates
    fn monitor(&self) -> RECT {
        unsafe {
            let m = MonitorFromPoint(POINT { x: self.at.x + self.origin.x, y: self.at.y + self.origin.y }, MONITOR_DEFAULTTONEAREST);
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(m, &mut i);
            let r = i.rcMonitor;
            RECT { left: r.left - self.origin.x, top: r.top - self.origin.y, right: r.right - self.origin.x, bottom: r.bottom - self.origin.y }
        }
    }

    fn show_tip(&self, c: &Canvas, x: i32, y: i32) {
        if self.test {
            c.save_png(&crate::config::path().with_file_name("dymek.png").to_string_lossy());
        }
        c.show(self.tip, x + self.origin.x, y + self.origin.y - if self.test { 10_000 } else { 0 });
    }

    fn card(&self, w: f32, h: f32) -> Canvas {
        let s = self.s;
        let c = Canvas::new((w * s) as i32, (h * s) as i32);
        c.fill(0.0, 0.0, w * s, h * s, 12.0 * s, color(&self.cfg.background, 255));
        c.outline(0.5, 0.5, w * s - 1.0, h * s - 1.0, 12.0 * s, color(&self.cfg.border, 255), 1.0);
        c
    }

    fn tip(&self) {
        let (s, text) = (self.s, color(&self.cfg.text, 255));
        let m = self.monitor();
        if self.area {
            let t = tr("Zaznacz fragment z tekstem   •   Enter: cały ekran   •   Esc: anuluj");
            let w = Canvas::new(1, 1).text(t, 0.0, 0.0, 4000.0, 50.0, 13.0, false, 0, false) + 40.0;
            let c = self.card(w, 40.0);
            c.text(t, 0.0, 0.0, c.w as f32, c.h as f32, 13.0 * s, false, text, true);
            return self.show_tip(&c, (m.left + m.right - c.w) / 2, m.top + (24.0 * s) as i32);
        }
        let side = CELLS * (CELL as f32 * s) as i32;
        let w = side as f32 / s + 20.0;
        let c = self.card(w, w + 72.0);
        let (p, cell) = ((10.0 * s) as i32, side / CELLS);
        c.zoom(&self.shot, self.at.x - CELLS / 2, self.at.y - CELLS / 2, CELLS, cell, p, p);
        // the middle pixel: a dark and a light frame, visible on any background
        let mid = (p + CELLS / 2 * cell) as f32;
        c.outline(mid - 1.5, mid - 1.5, cell as f32 + 3.0, cell as f32 + 3.0, 1.0, 0xff000000, 1.0);
        c.outline(mid - 0.5, mid - 0.5, cell as f32 + 1.0, cell as f32 + 1.0, 1.0, 0xffffffff, 1.0);
        let col = self.shot.pixel(self.at.x, self.at.y) & 0xffffff;
        let y = w * s;
        c.fill(10.0 * s, y + 3.0 * s, 34.0 * s, 34.0 * s, 8.0 * s, 0xff000000 | col);
        c.outline(10.0 * s, y + 3.0 * s, 34.0 * s, 34.0 * s, 8.0 * s, color(&self.cfg.text, 90), 1.0);
        c.label(&format!("#{col:06X}"), 50.0 * s, y, (w - 54.0) * s, 22.0 * s, 15.0 * s, true, text);
        c.label(&rgb(col), 50.0 * s, y + 20.0 * s, (w - 54.0) * s, 20.0 * s, 12.0 * s, false, color(&self.cfg.text, 190));
        c.text(tr("Klik kopiuje, Esc anuluje"), 0.0, y + 42.0 * s, w * s, 22.0 * s, 12.0 * s, false, color(&self.cfg.text, 190), true);
        // on the other side of the cursor when there is no room
        let gap = (22.0 * s) as i32;
        let x = if self.at.x + gap + c.w > m.right { self.at.x - gap - c.w } else { self.at.x + gap };
        let y = if self.at.y + gap + c.h > m.bottom { self.at.y - gap - c.h } else { self.at.y + gap };
        self.show_tip(&c, x, y);
    }

    fn mark(&self) -> Option<RECT> {
        self.from.map(|f| between(f, self.at))
    }

    fn moved(&mut self, p: POINT) {
        let old = self.mark();
        self.at = POINT { x: p.x.clamp(0, self.shot.w - 1), y: p.y.clamp(0, self.shot.h - 1) };
        if !self.area {
            return self.tip();
        }
        for r in [old, self.mark()].into_iter().flatten() {
            let r = RECT { left: r.left - 3, top: r.top - 3, right: r.right + 3, bottom: r.bottom + 3 };
            unsafe { let _ = InvalidateRect(Some(self.hwnd), Some(&r), false); }
        }
    }

    fn paint(&self, dc: HDC, r: RECT) {
        let Some(dim) = &self.dim else { return self.shot.blit_part(dc, r) };
        unsafe {
            let sel = self.mark().filter(|m| m.right > m.left && m.bottom > m.top);
            if let Some(m) = sel {
                self.shot.blit_part(dc, m);
                let b = CreateSolidBrush(bgr(color(&self.cfg.accent, 255)));
                for i in 1..=2 {
                    FrameRect(dc, &RECT { left: m.left - i, top: m.top - i, right: m.right + i, bottom: m.bottom + i }, b);
                }
                let _ = DeleteObject(b.into());
                // the rest goes around the selection, so nothing flickers
                ExcludeClipRect(dc, m.left - 2, m.top - 2, m.right + 2, m.bottom + 2);
            }
            dim.blit_part(dc, r);
        }
    }

    fn pick(&mut self) {
        if !self.area {
            self.done = Some(RECT { left: self.at.x, top: self.at.y, right: self.at.x + 1, bottom: self.at.y + 1 });
        } else if let Some(m) = self.mark().filter(|m| m.right - m.left > 5 && m.bottom - m.top > 5) {
            self.done = Some(m);
        }
        self.from = None;
    }
}

/// A frozen picture of the screen on which a point or an area is chosen. None = cancelled.
fn overlay(area: bool, cfg: &Config, module: HINSTANCE, test: bool) -> Option<(Canvas, RECT)> {
    unsafe {
        let g = |i| GetSystemMetrics(i);
        let origin = POINT { x: g(SM_XVIRTUALSCREEN), y: g(SM_YVIRTUALSCREEN) };
        let shot = Canvas::new(g(SM_CXVIRTUALSCREEN), g(SM_CYVIRTUALSCREEN));
        shot.grab(origin.x, origin.y);
        if test {
            shot.load(&crate::config::path().with_file_name("narzedzie.png").to_string_lossy());
        }
        let class = WNDCLASSW { lpfnWndProc: Some(overlay_proc), hInstance: module, lpszClassName: w!("DockNarzedzie"), hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&class);
        let y = origin.y - if test { 10_000 } else { 0 };
        let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class.lpszClassName, &lang::wide(if area { "Tekst z ekranu" } else { "Próbnik kolorów" }), WS_POPUP, origin.x, y, shot.w, shot.h, None, None, Some(module), None).ok()?;
        let tip = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Static"), w!("Docko tip"), WS_POPUP, 0, 0, 1, 1, Some(hwnd), None, None, None).ok()?;
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let dim = area.then(|| shot.dimmed());
        let o = Overlay { hwnd, area, cfg: cfg.clone(), s: screen().2, shot, dim, origin, from: None, at: POINT { x: at.x - origin.x, y: at.y - origin.y }, tip, done: None, test };
        o.tip();
        OVERLAY.with(|x| *x.borrow_mut() = Some(o));
        let _ = ShowWindow(hwnd, if test { SW_SHOWNOACTIVATE } else { SW_SHOW });
        let _ = ShowWindow(tip, SW_SHOWNOACTIVATE);
        if !test {
            let _ = SetForegroundWindow(hwnd);
        }
        let mut m = MSG::default();
        while IsWindow(Some(hwnd)).as_bool() && GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        let o = OVERLAY.with(|x| x.borrow_mut().take())?;
        o.done.map(|r| (o.shot, r))
    }
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
    let finish = || {
        if over(|o| { o.pick(); o.done.is_some() }) == Some(true) {
            let _ = DestroyWindow(hwnd);
        } else {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    };
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            over(|o| o.paint(dc, ps.rcPaint));
            let _ = EndPaint(hwnd, &ps);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => { over(|o| o.moved(p)); }
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            over(|o| { o.moved(p); o.from = o.area.then_some(o.at); });
        }
        WM_LBUTTONUP => {
            over(|o| o.moved(p));
            let _ = ReleaseCapture();
            finish();
        }
        WM_RBUTTONUP | WM_CLOSE => { let _ = DestroyWindow(hwnd); }
        WM_KEYDOWN => match VIRTUAL_KEY(wp.0 as u16) {
            VK_ESCAPE => { let _ = DestroyWindow(hwnd); }
            VK_RETURN | VK_SPACE => {
                over(|o| if o.area && o.from.is_none() {
                    let m = o.monitor();
                    o.from = Some(POINT { x: m.left, y: m.top });
                    o.at = POINT { x: m.right, y: m.bottom };
                });
                finish();
            }
            k @ (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) => {
                let step = if GetKeyState(VK_SHIFT.0 as i32) < 0 { 10 } else { 1 };
                let (dx, dy) = match k { VK_LEFT => (-step, 0), VK_RIGHT => (step, 0), VK_UP => (0, -step), _ => (0, step) };
                let to = over(|o| {
                    o.moved(POINT { x: o.at.x + dx, y: o.at.y + dy });
                    (!o.test).then_some(POINT { x: o.at.x + o.origin.x, y: o.at.y + o.origin.y })
                });
                if let Some(Some(p)) = to {
                    let _ = SetCursorPos(p.x, p.y);
                }
            }
            _ => {}
        },
        // switching to another program cancels
        WM_ACTIVATE if wp.0 & 0xffff == 0 && over(|o| o.test) == Some(false) => { let _ = DestroyWindow(hwnd); }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

// ---------- search

const SW: f32 = 620.0;
const INPUT: f32 = 60.0;
const LINE: f32 = 44.0;
const SHOWN: usize = 8;
const FOOT: f32 = 34.0;
const SH: f32 = INPUT + 8.0 + SHOWN as f32 * LINE + 6.0 + FOOT;

/// The kind of result and what Enter will do
#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    App,
    File,
    Sum,
    Command(usize),
    Profile(usize),
}

#[derive(Clone)]
struct Hit {
    what: What,
    name: String,
    note: String,
    /// a path, or text for the clipboard
    target: String,
}

/// Commands: (name, icon)
const COMMANDS: [(&str, &str); 5] = [("Zablokuj komputer", "\u{E72E}"), ("Uśpij komputer", "\u{E708}"), ("Uruchom ponownie komputer", "\u{E777}"), ("Wyłącz komputer", "\u{E7E8}"), ("Ustawienia Docko", "\u{E713}")];
/// (name to compare, path); grows during the search
static FILES: Mutex<Vec<(String, String)>> = Mutex::new(vec![]);
const MAX_FILES: usize = 150_000;

struct Search {
    hwnd: HWND,
    edit: HWND,
    cfg: Config,
    s: f32,
    canvas: Canvas,
    brush: HBRUSH,
    /// (name, what to launch)
    all: Vec<(String, String)>,
    pins: Vec<(String, String)>,
    profiles: Vec<String>,
    hits: Vec<Hit>,
    /// file search: 0 = not started, 1 = running, 2 = done
    files: u8,
    ready: bool,
    empty: bool,
    sel: usize,
    icons: HashMap<String, Option<Image>>,
    /// the last mouse position; a list that changes under a still cursor doesn't move the selection
    mouse: (i32, i32),
    test: bool,
}

thread_local!(static FIND: RefCell<Option<Search>> = const { RefCell::new(None) });
static INSTALLED: Mutex<Vec<(String, String)>> = Mutex::new(vec![]);

fn find<R>(f: impl FnOnce(&mut Search) -> R) -> Option<R> {
    FIND.with(|o| o.try_borrow_mut().ok().and_then(|mut o| o.as_mut().map(f)))
}

/// Lowercase without Polish diacritics, so that "zdjecia" finds "Zdjęcia"
fn plain(s: &str) -> String {
    s.to_lowercase().chars().map(|c| match c { 'ą' => 'a', 'ć' => 'c', 'ę' => 'e', 'ł' => 'l', 'ń' => 'n', 'ó' => 'o', 'ś' => 's', 'ź' | 'ż' => 'z', c => c }).collect()
}

/// How well a name matches the typed text; less = better, None = not at all.
fn rank(name: &str, q: &str) -> Option<u32> {
    let (n, q) = (plain(name), plain(q.trim()));
    let words: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let base = if n == q {
        0
    } else if n.starts_with(&q) {
        1
    } else if q.split_whitespace().all(|p| words.iter().any(|w| w.starts_with(p))) {
        2
    } else if q.len() > 1 && words.iter().filter_map(|w| w.chars().next()).collect::<String>().starts_with(&q) {
        3
    } else if q.split_whitespace().all(|p| n.contains(p)) {
        4
    } else {
        return None;
    };
    // uninstallers and help are rarely what someone is looking for
    Some(base + if ["uninstall", "odinstaluj", "readme", "help", "pomoc"].iter().any(|b| n.contains(b) && !q.contains(b)) { 10 } else { 0 })
}

/// The result of a calculation, e.g. "125*1,23" or "(2+3)^2"; None = this is not a calculation
fn sum(q: &str) -> Option<f64> {
    struct P<'a>(&'a [u8]);
    impl P<'_> {
        fn eat(&mut self, c: &[u8]) -> Option<u8> {
            let f = *self.0.first()?;
            c.contains(&f).then(|| { self.0 = &self.0[1..]; f })
        }
        fn add(&mut self) -> Option<f64> {
            let mut v = self.mul()?;
            while let Some(o) = self.eat(b"+-") {
                let r = self.mul()?;
                v = if o == b'+' { v + r } else { v - r };
            }
            Some(v)
        }
        fn mul(&mut self) -> Option<f64> {
            let mut v = self.sign()?;
            while let Some(o) = self.eat(b"*/") {
                let r = self.sign()?;
                v = if o == b'*' { v * r } else { v / r };
            }
            Some(v)
        }
        fn sign(&mut self) -> Option<f64> {
            if self.eat(b"-").is_some() { self.sign().map(|v| -v) } else { self.power() }
        }
        fn power(&mut self) -> Option<f64> {
            let mut v = self.one()?;
            while self.eat(b"%").is_some() {
                v /= 100.0;
            }
            if self.eat(b"^").is_some() { Some(v.powf(self.sign()?)) } else { Some(v) }
        }
        fn one(&mut self) -> Option<f64> {
            if self.eat(b"(").is_some() {
                let v = self.add()?;
                return self.eat(b")").map(|_| v);
            }
            let n = self.0.iter().take_while(|c| c.is_ascii_digit() || **c == b'.').count();
            let v = std::str::from_utf8(&self.0[..n]).ok()?.parse().ok()?;
            self.0 = &self.0[n..];
            Some(v)
        }
    }
    let q: String = q.chars().filter(|c| !c.is_whitespace()).map(|c| match c { ',' => '.', '×' => '*', '÷' | ':' => '/', '−' => '-', c => c }).collect();
    if !q.contains(['+', '-', '*', '/', '^', '%']) {
        return None;
    }
    let mut p = P(q.as_bytes());
    p.add().filter(|v| p.0.is_empty() && v.is_finite())
}

/// Without tails like 0.30000000000000004
fn number(v: f64, comma: bool) -> String {
    let t = if v != 0.0 && !(1e-6..1e15).contains(&v.abs()) { format!("{v:e}") } else {
        let digits = (11 - v.abs().max(1.0).log10() as i32).clamp(0, 10) as usize;
        let t = format!("{v:.digits$}");
        let t = if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.') } else { &t };
        if t == "-0" { "0".into() } else { t.to_string() }
    };
    if comma { t.replace('.', ",") } else { t }
}

/// File names from the user's folders. Shallow folders first, because that's where the wanted file usually is.
fn walk(roots: Vec<std::path::PathBuf>, mut found: impl FnMut(Vec<(String, String)>) -> bool) {
    use std::os::windows::fs::MetadataExt;
    let mut dirs: std::collections::VecDeque<_> = roots.into_iter().collect();
    let (mut part, mut total, mut last) = (vec![], 0, std::time::Instant::now());
    while let Some(d) = dirs.pop_front() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(m) = e.metadata() else { continue };
            // hidden and system ones
            if m.file_attributes() & 6 != 0 || name.starts_with('.') || ["node_modules", "target", "__pycache__"].contains(&name.as_str()) {
                continue;
            }
            // links could make the search loop
            if m.is_dir() && !m.file_type().is_symlink() {
                dirs.push_back(e.path());
            }
            part.push((plain(&name), e.path().to_string_lossy().into_owned()));
            total += 1;
        }
        if last.elapsed().as_millis() > 300 || total >= MAX_FILES {
            if !found(std::mem::take(&mut part)) || total >= MAX_FILES {
                return;
            }
            last = std::time::Instant::now();
        }
    }
    found(part);
}

/// Everything from the Windows app list: apps from the Start menu and the Store
fn installed() -> windows::core::Result<Vec<(String, String)>> {
    unsafe {
        let text = |p: PWSTR| {
            let t = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as _));
            t
        };
        let dir: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
        let list: IEnumShellItems = dir.BindToHandler(None, &BHID_EnumItems)?;
        let mut v = vec![];
        loop {
            let (mut one, mut n) = ([None], 0);
            if list.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                break;
            }
            if let Some(i) = &one[0] {
                if let (Ok(name), Ok(id)) = (i.GetDisplayName(SIGDN_NORMALDISPLAY), i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)) {
                    v.push((text(name), format!("shell:AppsFolder\\{}", text(id))));
                }
            }
        }
        v.sort_by_key(|a| a.0.to_lowercase());
        Ok(v)
    }
}

impl Hit {
    fn pictured(&self) -> bool {
        matches!(self.what, What::App | What::File)
    }
}

impl Search {
    /// `keep`: new results came in, so the selection stays on the same one
    fn filter(&mut self, keep: bool) {
        let old = self.hits.get(self.sel).filter(|_| keep).map(|h| (h.what, h.target.clone()));
        let mut b = [0u16; 200];
        unsafe { GetWindowTextW(self.edit, &mut b) };
        let q = apps::wide(&b);
        self.empty = q.trim().is_empty();
        self.hits = if self.empty {
            self.pins.iter().take(SHOWN).map(|p| Hit { what: What::App, name: p.0.clone(), note: String::new(), target: p.1.clone() }).collect()
        } else {
            self.results(q.trim())
        };
        self.sel = old.and_then(|o| self.hits.iter().position(|h| (h.what, &h.target) == (o.0, &o.1))).unwrap_or(0);
        self.paint();
        self.more();
    }

    fn results(&mut self, q: &str) -> Vec<Hit> {
        let t = self.cfg.tools.clone();
        let n = q.chars().count();
        let mut v: Vec<(u32, usize, Hit)> = self.all.iter().filter_map(|a| rank(&a.0, q).map(|r| (r, a.0.chars().count(), Hit { what: What::App, name: a.0.clone(), note: String::new(), target: a.1.clone() }))).collect();
        if t.search_commands && n > 1 {
            let mut add = |what, name: &str, other: &str| {
                if let Some(r) = rank(name, q).into_iter().chain(rank(other, q)).min() {
                    let note = if matches!(what, What::Profile(_)) { "Przełącz profil" } else { "Polecenie" };
                    v.push((r, name.chars().count(), Hit { what, name: name.into(), note: tr(note).into(), target: other.into() }));
                }
            };
            COMMANDS.iter().enumerate().for_each(|(i, c)| add(What::Command(i), tr(c.0), c.0));
            self.profiles.iter().enumerate().for_each(|(i, p)| add(What::Profile(i), p, &format!("{} {p}", tr("Profil"))));
        }
        v.sort_by_key(|x| (x.0, x.1));
        let mut files = vec![];
        if t.search_files && n > 2 {
            if self.files == 0 {
                self.files = 1;
                self.look();
            }
            let p = plain(q);
            let words: Vec<&str> = p.split_whitespace().collect();
            if let Ok(all) = FILES.lock() {
                let mut f: Vec<_> = all.iter().filter(|f| words.iter().all(|w| f.0.contains(w))).filter_map(|f| rank(&f.0, q).map(|r| (r, f.1.matches('\\').count(), f.0.len(), f))).collect();
                f.sort_by_key(|x| (x.0, x.1, x.2));
                // many files with the same name don't flood the list
                let mut same = HashMap::new();
                f.retain(|x| { let n = same.entry(x.3 .0.as_str()).or_insert(0); *n += 1; *n < 3 });
                files = f.into_iter().take(SHOWN).map(|x| {
                    let path = std::path::Path::new(&x.3 .1);
                    let part = |p: Option<&std::ffi::OsStr>| p.map_or(String::new(), |s| s.to_string_lossy().into_owned());
                    Hit { what: What::File, name: part(path.file_name()), note: part(path.parent().and_then(|p| p.file_name())), target: x.3 .1.clone() }
                }).collect();
            }
        }
        let sum = if t.search_math { sum(q) } else { None }.map(|v| number(v, lang::polish()));
        let mut out: Vec<Hit> = sum.into_iter().map(|t| Hit { what: What::Sum, name: format!("= {t}"), note: tr("Enter kopiuje wynik").into(), target: t }).collect();
        // files always get some room, but apps come first
        let room = SHOWN - out.len() - files.len().min(3);
        out.extend(v.into_iter().take(room).map(|x| x.2));
        out.extend(files);
        out.truncate(SHOWN);
        out
    }

    fn look(&self) {
        let to = self.hwnd.0 as isize;
        let roots = [FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures, FOLDERID_Music, FOLDERID_Videos].iter().filter_map(crate::setup::known).collect();
        std::thread::spawn(move || {
            let tell = |done: usize| unsafe { PostMessageW(Some(HWND(to as _)), WM_APP + 2, WPARAM(done), LPARAM(0)).is_ok() };
            walk(roots, |p| {
                if let Ok(mut f) = FILES.lock() {
                    f.extend(p);
                }
                tell(0)
            });
            tell(1);
        });
    }

    /// Icons come in one by one, so typing doesn't have to wait
    fn more(&self) {
        if self.hits.iter().any(|h| h.pictured() && !self.icons.contains_key(&h.target)) {
            unsafe { let _ = PostMessageW(Some(self.hwnd), WM_APP + 1, WPARAM(0), LPARAM(0)); }
        }
    }

    fn icon(&mut self) {
        if let Some(h) = self.hits.iter().find(|h| h.pictured() && !self.icons.contains_key(&h.target)).map(|h| h.target.clone()) {
            self.icons.insert(h.clone(), apps::icon(&h, (64.0 * self.s) as i32).map(Image::new));
            self.paint();
            self.more();
        }
    }

    fn row(&self, y: i32) -> Option<usize> {
        let i = (y as f32 / self.s - INPUT - 8.0) / LINE;
        (i >= 0.0 && (i as usize) < self.hits.len()).then_some(i as usize)
    }

    fn paint(&self) {
        let (c, s) = (&self.canvas, self.s);
        let text = |a| color(&self.cfg.text, a);
        let accent = color(&self.cfg.accent, 255);
        c.fill(-9.0, -9.0, SW * s + 18.0, SH * s + 18.0, 0.0, color(&self.cfg.background, 255));
        c.glyph("\u{E721}", 16.0 * s, 0.0, 30.0 * s, INPUT * s, 18.0 * s, accent);
        c.fill(0.0, INPUT * s, SW * s, 1.0, 0.0, text(40));
        if self.empty {
            c.text(tr("Wpisz nazwę programu"), (SW - 210.0) * s, 0.0, 200.0 * s, INPUT * s, 13.0 * s, false, text(190), true);
        }
        for (i, h) in self.hits.iter().enumerate() {
            let y = INPUT + 8.0 + i as f32 * LINE;
            let on = i == self.sel;
            if on {
                c.fill(8.0 * s, y * s, (SW - 16.0) * s, LINE * s, 9.0 * s, text(28));
                c.fill(8.0 * s, (y + 12.0) * s, 3.0 * s, (LINE - 24.0) * s, 1.5 * s, accent);
            }
            let glyph = match h.what {
                What::Sum => Some("\u{E8EF}"),
                What::Command(i) => Some(COMMANDS[i].1),
                What::Profile(_) => Some("\u{E748}"),
                _ => None,
            };
            match self.icons.get(&h.target) {
                _ if glyph.is_some() => c.glyph(glyph.unwrap_or(""), 20.0 * s, y * s, 28.0 * s, LINE * s, 18.0 * s, accent),
                Some(Some(im)) => c.image(im, 20.0 * s, (y + 8.0) * s, 28.0 * s),
                Some(None) => c.glyph("\u{ECAA}", 20.0 * s, y * s, 28.0 * s, LINE * s, 18.0 * s, text(190)),
                None => c.fill(20.0 * s, (y + 8.0) * s, 28.0 * s, 28.0 * s, 6.0 * s, text(28)),
            }
            let side = if h.note.is_empty() { 0.0 } else { c.text(&h.note, 0.0, 0.0, 170.0 * s, 50.0 * s, 12.0 * s, false, 0, false) / s + 4.0 };
            c.label(&h.name, 58.0 * s, y * s, (SW - 86.0 - side) * s, LINE * s, 14.0 * s, on, text(255));
            c.label(&h.note, (SW - 20.0 - side) * s, y * s, side * s, LINE * s, 12.0 * s, false, text(190));
        }
        if self.hits.is_empty() {
            let (a, b) = if !self.ready {
                ("Wczytuję listę programów", "")
            } else if self.empty {
                ("Wpisz nazwę programu", "Wystarczy początek albo pierwsze litery słów")
            } else if self.files == 1 {
                ("Szukam plików", "")
            } else {
                ("Nic nie znaleziono", "Spróbuj krótszego fragmentu nazwy")
            };
            let y = (INPUT + 130.0) * s;
            c.text(tr(a), 0.0, y, SW * s, 26.0 * s, 15.0 * s, true, text(255), true);
            c.text(tr(b), 0.0, y + 28.0 * s, SW * s, 22.0 * s, 13.0 * s, false, text(190), true);
        }
        c.fill(0.0, (SH - FOOT) * s, SW * s, 1.0, 0.0, text(40));
        c.label(tr("Strzałki: wybór   •   Enter: uruchom   •   Esc: zamknij"), 18.0 * s, (SH - FOOT) * s, (SW - 36.0) * s, FOOT * s, 12.0 * s, false, text(190));
        unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
    }
}

fn search(cfg: Config, module: HINSTANCE, test: bool) {
    unsafe {
        let (_, a, s) = screen();
        let (bw, bh) = ((SW * s) as i32, (SH * s) as i32);
        let class = WNDCLASSW { lpfnWndProc: Some(search_proc), hInstance: module, lpszClassName: w!("DockNarzedzie"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&class);
        let (x, y) = ((a.left + a.right - bw) / 2, a.top + ((a.bottom - a.top - bh) as f32 * 0.35) as i32 - if test { 10_000 } else { 0 });
        let Ok(hwnd) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class.lpszClassName, &lang::wide("Szukajka programów"), WS_POPUP | WS_CLIPCHILDREN, x, y, bw, bh, None, None, Some(module), None) else { return };
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &bgr(color(&cfg.border, 255)) as *const _ as _, 4);
        let k = |v: f32| (v * s) as i32;
        let Ok(edit) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), None, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32), k(58.0), k(16.0), k(SW - 300.0), k(26.0), Some(hwnd), None, None, None) else { return };
        let font = CreateFontW((-18.0 * s) as i32, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
        SendMessageW(edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        SendMessageW(edit, 0x00C5 /* EM_LIMITTEXT */, Some(WPARAM(100)), None);
        let pins = cfg.pinned.iter().filter(|p| !p.starts_with('@') || apps::members(p).is_some()).flat_map(|p| apps::members(p).map_or(vec![p.as_str()], |g| g.1)).map(|p| (apps::pin(p).name, p.to_string())).collect();
        let brush = CreateSolidBrush(bgr(color(&cfg.background, 255)));
        FIND.with(|f| *f.borrow_mut() = Some(Search { hwnd, edit, cfg, s, canvas: Canvas::new(bw, bh), brush, all: vec![], pins, profiles: crate::profiles::list(), hits: vec![], files: 0, ready: false, empty: true, sel: 0, icons: HashMap::new(), mouse: (0, 0), test }));
        find(|f| f.filter(false));
        let to = hwnd.0 as isize;
        std::thread::spawn(move || {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if let (Ok(v), Ok(mut l)) = (installed(), INSTALLED.lock()) {
                *l = v;
            }
            let _ = PostMessageW(Some(HWND(to as _)), WM_APP, WPARAM(0), LPARAM(0));
        });
        let _ = ShowWindow(hwnd, if test { SW_SHOWNOACTIVATE } else { SW_SHOW });
        if !test {
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(edit));
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            // someone types before the new app is ready: the keyboard goes back to the previous window
            if m.message == WM_KEYDOWN && WAIT.with_borrow(|w| w.is_some()) {
                let held = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].contains(&VIRTUAL_KEY(m.wParam.0 as u16));
                if !held && m.lParam.0 & (1 << 30) == 0 {
                    let _ = DestroyWindow(hwnd);
                }
                continue;
            }
            if m.message == WM_KEYDOWN && key(hwnd, VIRTUAL_KEY(m.wParam.0 as u16)) {
                continue;
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if let Some(w) = LATER.with(|l| l.take()) {
            command(w);
        }
    }
}

/// Keys of the list; the text field gets the rest
fn key(hwnd: HWND, k: VIRTUAL_KEY) -> bool {
    let step = |d: i32| {
        find(|f| if !f.hits.is_empty() {
            f.sel = (f.sel as i32 + d).rem_euclid(f.hits.len() as i32) as usize;
            f.paint();
        });
    };
    match k {
        VK_DOWN => step(1),
        VK_UP => step(-1),
        VK_TAB => step(if unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0 { -1 } else { 1 }),
        VK_RETURN => launch(hwnd),
        VK_ESCAPE => unsafe { let _ = DestroyWindow(hwnd); },
        // with Alt this is the Polish "ą"
        VK_A if unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 && GetKeyState(VK_MENU.0 as i32) >= 0 } => {
            if let Some(e) = find(|f| f.edit) {
                unsafe { SendMessageW(e, 0x00B1 /* EM_SETSEL */, Some(WPARAM(0)), Some(LPARAM(-1))); }
            }
        }
        _ => return false,
    }
    true
}

thread_local!(static LATER: std::cell::Cell<Option<What>> = const { std::cell::Cell::new(None) });

/// The first four commands, without asking
pub fn power(i: usize) {
    use std::os::windows::process::CommandExt;
    // without forcing: Windows will ask about unsaved files
    let shutdown = |how| { let _ = std::process::Command::new("shutdown").args([how, "/t", "0"]).creation_flags(0x0800_0000).spawn(); };
    unsafe {
        match i {
            0 => { let _ = LockWorkStation(); }
            1 => { let _ = SetSuspendState(false, false, false); }
            2 => shutdown("/r"),
            3 => shutdown("/s"),
            _ => {}
        }
    }
}

fn command(what: What) {
    unsafe {
        let dock = |msg, i| {
            if let Ok(h) = FindWindowW(w!("DockPrototyp"), None) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(Some(h), msg, WPARAM(i), LPARAM(0));
            }
        };
        let sure = |q| MessageBoxW(None, &lang::wide(q), &HSTRING::from(crate::NAME), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_SETFOREGROUND) == IDYES;
        match what {
            What::Command(i) if i < 2 || (i == 2 && sure("Uruchomić komputer ponownie?")) || (i == 3 && sure("Wyłączyć komputer?")) => power(i),
            What::Command(4) => dock(WM_APP, 0),
            What::Profile(i) => dock(crate::PROFILE, i),
            _ => {}
        }
    }
}

/// How long the hidden search window waits for the launched app
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);
const WAITING: usize = 7;

// since when it waits, and the windows from before the launch
thread_local!(static WAIT: RefCell<Option<(std::time::Instant, Vec<isize>)>> = const { RefCell::new(None) });

/// Opens the app and keeps the foreground until its window appears. If the search window closed at once, Windows would
/// give the foreground back to the previous app, and the new window would open under it.
fn open_in_front(hwnd: HWND, target: &str) {
    unsafe {
        WAIT.set(Some((std::time::Instant::now(), crate::apps::shown())));
        let _ = SetWindowPos(hwnd, None, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        let _ = SetWindowTextW(hwnd, w!(""));
        // an app that is already running shows its own window
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        crate::open(target);
        SetTimer(Some(hwnd), WAITING, 40, None);
    }
}

/// The first new window goes to the front
fn wait(hwnd: HWND) {
    let Some(Some((since, old))) = WAIT.with_borrow(|w| Some(w.clone())) else { return };
    let new = crate::apps::shown().into_iter().find(|h| !old.contains(h));
    unsafe {
        if let Some(h) = new {
            let _ = SetForegroundWindow(HWND(h as _));
        }
        if (new.is_some() || since.elapsed() > PATIENCE) && IsWindow(Some(hwnd)).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
}

fn launch(hwnd: HWND) {
    let Some(Some((h, test))) = find(|f| f.hits.get(f.sel).map(|h| (h.clone(), f.test))) else { return };
    match h.what {
        _ if test => { let _ = std::fs::write(crate::config::path().with_file_name("narzedzie.txt"), format!("{:?} {}", h.what, h.target)); }
        What::App | What::File => return open_in_front(hwnd, &h.target),
        What::Sum => { copy(&h.target, false); }
        // only after the window closes, because it may still ask
        What::Command(_) | What::Profile(_) => LATER.with(|l| l.set(Some(h.what))),
    }
    unsafe { let _ = DestroyWindow(hwnd); }
}

unsafe extern "system" fn search_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            if find(|f| f.canvas.blit(dc)).is_none() {
                crate::draw::blit_last(hwnd, dc);
            }
            let _ = EndPaint(hwnd, &ps);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_COMMAND if (wp.0 >> 16) as u32 == EN_CHANGE => { find(|f| f.filter(false)); }
        // the app list is ready
        WM_APP => {
            find(|f| {
                f.all = INSTALLED.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default();
                f.ready = true;
                f.filter(true);
            });
        }
        m if m == WM_APP + 1 => { find(|f| f.icon()); }
        m if m == WM_APP + 2 => {
            find(|f| {
                f.files = 1 + wp.0 as u8;
                f.filter(true);
            });
        }
        WM_MOUSEMOVE => {
            find(|f| {
                let first = f.mouse == (0, 0);
                if f.mouse != (x, y) {
                    f.mouse = (x, y);
                    if let Some(i) = f.row(y).filter(|i| !first && *i != f.sel) {
                        f.sel = i;
                        f.paint();
                    }
                }
            });
        }
        WM_LBUTTONUP => {
            if find(|f| f.row(y).map(|i| f.sel = i).is_some()) == Some(true) {
                launch(hwnd);
            }
        }
        WM_CTLCOLOREDIT => {
            let dc = HDC(wp.0 as _);
            if let Some((t, b, brush)) = find(|f| (bgr(color(&f.cfg.text, 255)), bgr(color(&f.cfg.background, 255)), f.brush)) {
                SetTextColor(dc, t);
                SetBkColor(dc, b);
                return LRESULT(brush.0 as isize);
            }
        }
        WM_SETFOCUS => {
            if let Some(e) = find(|f| f.edit) {
                let _ = SetFocus(Some(e));
            }
        }
        WM_TIMER if wp.0 == WAITING => wait(hwnd),
        WM_ACTIVATE if wp.0 & 0xffff == 0 && find(|f| f.test) == Some(false) => { let _ = DestroyWindow(hwnd); }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys() {
        for s in ["Ctrl+Alt+F", "Win+Shift+9", "Ctrl+Alt+Shift+F12", "Alt+Space"] {
            let (m, k) = parse_key(s).unwrap();
            assert_eq!(key_name(m, k).as_deref(), Some(s));
        }
        for s in ["", "F", "Shift+F", "Ctrl+", "Ctrl+F+G", "Ctrl+F25", "Ctrl+ą"] {
            assert!(parse_key(s).is_none(), "{s}");
        }
        let c = crate::config::Tools::default();
        assert!(c.keys().iter().all(|k| parse_key(k).is_some()));
    }

    #[test]
    fn ranking() {
        let best = |q: &str| ["Visual Studio Code", "Zdjęcia", "Steam", "Odinstaluj Steam", "Kalkulator", "Team Viewer"].into_iter().filter_map(|n| rank(n, q).map(|r| (r, n))).min().map(|x| x.1);
        assert_eq!(best("vsc"), Some("Visual Studio Code"));
        assert_eq!(best("zdjecia"), Some("Zdjęcia"));
        assert_eq!(best("st"), Some("Steam"));
        assert_eq!(best("team"), Some("Team Viewer"));
        assert_eq!(best("code vis"), Some("Visual Studio Code"));
        assert_eq!(best("qqq"), None);
    }

    #[test]
    fn sums() {
        let t = |q: &str| sum(q).map(|v| number(v, true));
        for (q, r) in [("125*1,23", "153,75"), ("0,1+0,2", "0,3"), ("(2+3)^2", "25"), ("-2^2", "-4"), ("2^3^2", "512"), ("20% * 50", "10"), ("1 000 - 1", "999"), ("10:4", "2,5"), ("1/3", "0,3333333333"), ("2*-3", "-6"), ("5-5", "0"), ("999999*999999", "999998000001")] {
            assert_eq!(t(q).as_deref(), Some(r), "{q}");
        }
        for q in ["", "12", "steam", "1/0", "2+", "(1+2", "1..2+1", "c++", "7-zip", "%"] {
            assert_eq!(t(q), None, "{q}");
        }
    }

    #[test]
    fn finds_files() {
        let d = std::env::temp_dir().join(format!("docko-pliki-{}", std::process::id()));
        std::fs::create_dir_all(d.join("a/node_modules")).unwrap();
        for f in ["Umowa Łódź.pdf", "a/Raport.docx", "a/node_modules/x.js", ".ukryty"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        let mut v = vec![];
        walk(vec![d.clone()], |p| { v.extend(p.into_iter().map(|f| f.0)); true });
        v.sort();
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(v, ["a", "raport.docx", "umowa lodz.pdf"]);
    }

    /// Real recognition: small light text on a dark background
    #[test]
    fn reads_text() {
        crate::draw::init();
        let c = Canvas::new(500, 120);
        c.fill(-9.0, -9.0, 520.0, 140.0, 0.0, 0xff1e2026);
        c.label("Faktura numer 2047", 20.0, 20.0, 460.0, 30.0, 14.0, false, 0xffebeef5);
        c.label("Termin zapłaty jutro", 20.0, 60.0, 460.0, 30.0, 14.0, false, 0xffebeef5);
        let px = part(&c, RECT { left: 10, top: 10, right: 400, bottom: 110 });
        let t = std::thread::spawn(move || recognize(px)).join().unwrap().unwrap();
        println!("{t}");
        assert!(t.contains("2047") && t.contains("Termin") && t.lines().count() == 2, "{t}");
    }
}

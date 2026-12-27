//! Clipboard history. The list lives only in the dock's memory and disappears with it; nothing is written to disk.
use crate::config::{color, ink, Config};
use crate::draw::{self, Canvas, Image};
use crate::lang::{self, tr};
use crate::{tools, topbar};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::System::{DataExchange::*, Memory::*};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// this many items and this many bytes in total; the oldest drop out
const COUNT: usize = 25;
const BYTES: usize = 12 << 20;
const TEXT_MAX: usize = 512 << 10;
const CF_BITMAP: u32 = 2;
const CF_TEXT: u32 = 13;

#[derive(Clone)]
enum Entry {
    Text(Arc<str>),
    /// the image as PNG and a small thumbnail for the list
    Picture { png: Arc<Vec<u8>>, w: i32, h: i32, thumb: Arc<(i32, i32, Vec<u8>)> },
}

impl Entry {
    fn size(&self) -> usize {
        match self {
            Entry::Text(t) => t.len(),
            Entry::Picture { png, thumb, .. } => png.len() + thumb.2.len(),
        }
    }
    fn same(&self, o: &Entry) -> bool {
        match (self, o) {
            (Entry::Text(a), Entry::Text(b)) => a == b,
            (Entry::Picture { png: a, .. }, Entry::Picture { png: b, .. }) => a == b,
            _ => false,
        }
    }
}

static LIST: Mutex<Vec<Entry>> = Mutex::new(vec![]);
/// a clipboard change that we made ourselves
static MINE: AtomicU32 = AtomicU32::new(0);
static LAST: AtomicU32 = AtomicU32::new(0);

fn add(list: &mut Vec<Entry>, e: Entry) {
    list.retain(|o| !o.same(&e));
    list.insert(0, e);
    list.truncate(COUNT);
    while list.len() > 1 && list.iter().map(Entry::size).sum::<usize>() > BYTES {
        list.pop();
    }
}

/// Turns remembering on or off. Turning it off clears the list at once.
pub fn watch(hwnd: HWND, on: bool) {
    thread_local!(static ON: RefCell<bool> = const { RefCell::new(false) });
    ON.with(|o| {
        if *o.borrow() != on {
            *o.borrow_mut() = unsafe { if on { AddClipboardFormatListener(hwnd).is_ok() } else { let _ = RemoveClipboardFormatListener(hwnd); false } };
        }
    });
    if !on {
        LIST.lock().unwrap().clear();
    }
}

/// WM_CLIPBOARDUPDATE. Read on a separate thread, because the app that was copied from may be slow to hand over the data.
pub fn changed() {
    let seq = unsafe { GetClipboardSequenceNumber() };
    if LAST.swap(seq, Ordering::Relaxed) == seq {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(120));
        // meanwhile something newer was copied, or this is our own entry
        if LAST.load(Ordering::Relaxed) == seq && MINE.load(Ordering::Relaxed) != seq {
            if let Some(e) = read() {
                add(&mut LIST.lock().unwrap(), e);
            }
        }
    });
}

fn open_clipboard() -> bool {
    (0..10).any(|i| unsafe { OpenClipboard(None) }.is_ok() || { std::thread::sleep(Duration::from_millis(20 * i)); false })
}

/// Password managers mark their data so that programs like this one don't remember it
fn private() -> bool {
    unsafe {
        let has = |n: PCWSTR| Some(RegisterClipboardFormatW(n)).filter(|f| *f != 0 && IsClipboardFormatAvailable(*f).is_ok());
        if has(w!("ExcludeClipboardContentFromMonitorProcessing")).is_some() || has(w!("Clipboard Viewer Ignore")).is_some() {
            return true;
        }
        has(w!("CanIncludeInClipboardHistory")).is_some_and(|f| {
            let Ok(h) = GetClipboardData(f) else { return true };
            let p = GlobalLock(HGLOBAL(h.0)) as *const u32;
            let no = p.is_null() || *p == 0;
            let _ = GlobalUnlock(HGLOBAL(h.0));
            no
        })
    }
}

fn read() -> Option<Entry> {
    if !open_clipboard() {
        return None;
    }
    let e = if private() { None } else { read_open() };
    unsafe { let _ = CloseClipboard(); }
    e
}

fn read_open() -> Option<Entry> {
    unsafe {
        if IsClipboardFormatAvailable(CF_TEXT).is_ok() {
            let h = HGLOBAL(GetClipboardData(CF_TEXT).ok()?.0);
            let n = GlobalSize(h) / 2;
            let p = GlobalLock(h) as *const u16;
            if p.is_null() {
                return None;
            }
            let t = (n <= TEXT_MAX).then(|| crate::apps::wide(std::slice::from_raw_parts(p, n)));
            let _ = GlobalUnlock(h);
            return t.filter(|t| !t.trim().is_empty()).map(|t| Entry::Text(t.into()));
        }
        if IsClipboardFormatAvailable(CF_BITMAP).is_err() {
            return None;
        }
        let b = HBITMAP(GetClipboardData(CF_BITMAP).ok()?.0);
        let (png, w, h, thumb) = draw::to_png(b, 72, 40)?;
        (png.len() < BYTES / 2).then(|| Entry::Picture { png: png.into(), w, h, thumb: thumb.into() })
    }
}

/// Puts an item back on the clipboard
fn put(e: &Entry, test: bool) -> bool {
    let ok = match e {
        Entry::Text(t) => tools::copy(&t.replace("\r\n", "\n"), test),
        Entry::Picture { png, .. } if test => std::fs::write(crate::config::path().with_file_name("narzedzie-obraz.png"), &**png).is_ok(),
        Entry::Picture { png, .. } => unsafe {
            let Some(b) = draw::from_png(png) else { return false };
            if !open_clipboard() {
                return false;
            }
            let ok = EmptyClipboard().is_ok() && SetClipboardData(CF_BITMAP, Some(HANDLE(b.0))).is_ok();
            let _ = CloseClipboard();
            ok
        },
    };
    if ok && !test {
        MINE.store(unsafe { GetClipboardSequenceNumber() }, Ordering::Relaxed);
    }
    ok
}

// ---------- the list at the cursor

const W: f32 = 400.0;
const HEAD: f32 = 44.0;
const ROW: f32 = 50.0;
const FOOT: f32 = 30.0;
const SHOWN: usize = 8;

struct Pop {
    hwnd: HWND,
    canvas: Canvas,
    cfg: Config,
    s: f32,
    items: Vec<Entry>,
    thumbs: Vec<Option<Image>>,
    sel: usize,
    top: usize,
    /// the window that will receive the pasted text
    back: HWND,
    at: POINT,
    test: bool,
}

thread_local!(static POP: RefCell<Option<Pop>> = const { RefCell::new(None) });

fn with<R>(f: impl FnOnce(&mut Pop) -> R) -> Option<R> {
    POP.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.as_mut().map(f)))
}

pub fn register(module: HINSTANCE) {
    unsafe {
        let c = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: w!("DockSchowek"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&c);
    }
}

/// Hotkey: shows the list, and the second time closes it
pub fn open(cfg: &Config, test: bool) {
    if let Some(h) = with(|p| p.hwnd) {
        unsafe { let _ = DestroyWindow(h); }
        return;
    }
    if test {
        sample();
    }
    unsafe {
        let back = GetForegroundWindow();
        let (_, area, s) = tools::screen();
        let Ok(hwnd) = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("DockSchowek"), &lang::wide("Historia schowka"), WS_POPUP, 0, 0, 1, 1, None, None, None, None) else { return };
        let mut c = POINT::default();
        let _ = GetCursorPos(&mut c);
        let items = LIST.lock().unwrap().clone();
        let mut p = Pop { hwnd, canvas: Canvas::new(1, 1), cfg: cfg.clone(), s, items, thumbs: vec![], sel: 0, top: 0, back, at: POINT::default(), test };
        p.fit();
        // at the cursor, but always fully on the screen
        p.at = POINT { x: (c.x - p.canvas.w / 2).min(area.right - p.canvas.w).max(area.left), y: (c.y - p.canvas.h / 2).min(area.bottom - p.canvas.h).max(area.top) - if test { 10_000 } else { 0 } };
        p.paint();
        POP.with(|o| *o.borrow_mut() = Some(p));
        let _ = ShowWindow(hwnd, if test { SW_SHOWNOACTIVATE } else { SW_SHOW });
        if !test {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// --test never looks into the real clipboard; it takes items from a file
fn sample() {
    let f = crate::config::path().with_file_name("schowek-test.txt");
    let mut l = LIST.lock().unwrap();
    if l.is_empty() {
        for t in std::fs::read_to_string(f).unwrap_or_default().split("\n---\n").filter(|t| !t.is_empty()) {
            add(&mut l, Entry::Text(t.into()));
        }
        let png = std::fs::read(crate::config::path().with_file_name("narzedzie.png")).unwrap_or_default();
        if let Some((png, w, h, thumb)) = draw::from_png(&png).and_then(|b| draw::to_png(b, 72, 40)) {
            add(&mut l, Entry::Picture { png: png.into(), w, h, thumb: thumb.into() });
        }
    }
}

impl Pop {
    fn rows(&self) -> usize {
        self.items.len().min(SHOWN)
    }

    /// A window as tall as the list
    fn fit(&mut self) {
        let h = HEAD + self.rows().max(1) as f32 * ROW + FOOT;
        self.canvas = Canvas::new((W * self.s) as i32, (h * self.s) as i32);
        self.thumbs = self.items.iter().map(|e| match e { Entry::Picture { thumb, .. } => Some(Image::new((**thumb).clone())), _ => None }).collect();
        self.pick(self.sel as i32);
    }

    fn pick(&mut self, i: i32) {
        self.sel = i.clamp(0, self.items.len().max(1) as i32 - 1) as usize;
        self.top = self.top.min(self.sel).max((self.sel + 1).saturating_sub(SHOWN)).min(self.items.len().saturating_sub(SHOWN));
    }

    fn paint(&self) {
        let (c, s, cfg) = (&self.canvas, self.s, &self.cfg);
        let (text, dim) = (color(&cfg.text, 255), color(&cfg.text, 190));
        let (w, h) = (c.w as f32, c.h as f32);
        c.clear();
        c.fill(0.0, 0.0, w, h, 14.0 * s, color(&cfg.background, 252));
        c.outline(0.5, 0.5, w - 1.0, h - 1.0, 14.0 * s, color(&cfg.border, 255), 1.0);
        c.label(tr("Historia schowka"), 16.0 * s, 4.0 * s, 240.0 * s, (HEAD - 4.0) * s, 15.0 * s, true, text);
        if self.items.is_empty() {
            c.text(tr("Skopiuj tekst lub obraz, a pojawi się tutaj"), 0.0, HEAD * s, w, ROW * s, 13.0 * s, false, dim, true);
        } else {
            c.text(tr("Wyczyść"), (W - 92.0) * s, 9.0 * s, 78.0 * s, 28.0 * s, 13.0 * s, false, text, true);
            c.outline((W - 92.0) * s, 9.0 * s, 78.0 * s, 28.0 * s, 14.0 * s, color(&cfg.text, 90), 1.0);
        }
        for (row, i) in (self.top..self.items.len()).take(SHOWN).enumerate() {
            let y = (HEAD + row as f32 * ROW) * s;
            let on = i == self.sel;
            let back = color(&cfg.accent, 255);
            if on {
                c.fill(8.0 * s, y + 2.0 * s, w - 16.0 * s, (ROW - 4.0) * s, 9.0 * s, back);
            }
            let (col, sub) = if on { (ink(back), ink(back)) } else { (text, dim) };
            let (name, note, x) = match &self.items[i] {
                Entry::Text(t) => {
                    let lines = t.trim().lines().count();
                    let first: String = t.trim().lines().next().unwrap_or("").chars().take(120).collect();
                    c.glyph("\u{E8D2}", 14.0 * s, y, 30.0 * s, ROW * s, 16.0 * s, col);
                    (first, lang::message(&if lines > 1 { format!("Wiersze: {lines}") } else { format!("Znaki: {}", t.chars().count()) }), 52.0)
                }
                Entry::Picture { w, h, .. } => {
                    if let Some(Some(t)) = self.thumbs.get(i) {
                        let Entry::Picture { thumb, .. } = &self.items[i] else { continue };
                        let k = (72.0 / thumb.0 as f32).min(40.0 / thumb.1 as f32) * s;
                        c.image_rect(t, 16.0 * s, y + (ROW * s - thumb.1 as f32 * k) / 2.0, thumb.0 as f32 * k, thumb.1 as f32 * k);
                    }
                    (tr("Obraz").to_string(), format!("{w} × {h}"), 98.0)
                }
            };
            c.label(&name, x * s, y + 5.0 * s, (W - x - 20.0) * s, 22.0 * s, 13.5 * s, false, col);
            c.label(&note, x * s, y + 25.0 * s, (W - x - 20.0) * s, 18.0 * s, 12.0 * s, false, sub);
        }
        if self.items.len() > SHOWN {
            let (all, view) = (self.items.len() as f32, SHOWN as f32 * ROW);
            c.fill((W - 6.0) * s, (HEAD + self.top as f32 / all * view) * s, 3.0 * s, view * SHOWN as f32 / all * s, 1.5 * s, color(&cfg.text, 110));
        }
        c.text(tr("Enter wkleja   •   Delete usuwa   •   Esc zamyka"), 0.0, h - FOOT * s, w, FOOT * s, 12.0 * s, false, dim, true);
        c.show(self.hwnd, self.at.x, self.at.y);
    }

    /// Item under the cursor; None = outside the list
    fn hit(&self, lp: LPARAM) -> Option<usize> {
        let y = ((lp.0 >> 16) as i16 as f32 / self.s - HEAD) / ROW;
        (y >= 0.0 && (y as usize) < self.rows()).then(|| self.top + y as usize)
    }

    fn clear_hit(&self, lp: LPARAM) -> bool {
        let (x, y) = (lp.0 as i16 as f32 / self.s, (lp.0 >> 16) as i16 as f32 / self.s);
        !self.items.is_empty() && (W - 92.0..W - 14.0).contains(&x) && (9.0..37.0).contains(&y)
    }

    fn replace(&mut self, items: Vec<Entry>) {
        *LIST.lock().unwrap() = items.clone();
        self.items = items;
        self.fit();
        self.paint();
    }
}

/// Pastes the chosen item where the cursor was
fn choose(hwnd: HWND) {
    let Some(Some((e, back, test))) = with(|p| p.items.get(p.sel).cloned().map(|e| (e, p.back, p.test))) else { return };
    unsafe {
        let _ = DestroyWindow(hwnd);
        if !put(&e, test) || test {
            return;
        }
        add(&mut LIST.lock().unwrap(), e);
        let _ = SetForegroundWindow(back);
        let back = back.0 as isize;
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(120));
            // never into a window other than the one the list was opened from
            if GetForegroundWindow().0 as isize == back {
                topbar::keys(&[VK_CONTROL, VK_V]);
            }
        });
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_KEYDOWN => match VIRTUAL_KEY(wp.0 as u16) {
            VK_ESCAPE => { let _ = DestroyWindow(hwnd); }
            VK_RETURN => choose(hwnd),
            k => {
                with(|p| {
                    let by = match k { VK_UP => -1, VK_DOWN => 1, VK_PRIOR => -(SHOWN as i32), VK_NEXT => SHOWN as i32, VK_HOME => -99, VK_END => 99, _ => 0 };
                    if k == VK_DELETE && p.sel < p.items.len() {
                        let mut v = p.items.clone();
                        v.remove(p.sel);
                        p.replace(v);
                    } else if by != 0 {
                        p.pick(p.sel as i32 + by);
                        p.paint();
                    }
                });
            }
        },
        WM_MOUSEMOVE => {
            with(|p| if let Some(i) = p.hit(lp).filter(|i| *i != p.sel) { p.sel = i; p.paint(); });
        }
        WM_MOUSEWHEEL => {
            with(|p| {
                let by = if (wp.0 >> 16) as i16 > 0 { -1 } else { 1 };
                p.pick(p.sel as i32 + by);
                p.paint();
            });
        }
        WM_LBUTTONUP => {
            if with(|p| p.clear_hit(lp)) == Some(true) {
                with(|p| p.replace(vec![]));
            } else if with(|p| { let h = p.hit(lp); if let Some(i) = h { p.sel = i } h.is_some() }) == Some(true) {
                choose(hwnd);
            }
        }
        // a click elsewhere closes the list
        WM_ACTIVATE if wp.0 & 0xffff == 0 => { let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)); }
        WM_NCDESTROY => POP.with(|p| {
            if let Ok(mut p) = p.try_borrow_mut() {
                *p = None;
            }
        }),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::StationsAndDesktops::*;

    #[test]
    fn list_is_limited() {
        let mut l = vec![];
        for i in 0..40 {
            add(&mut l, Entry::Text(format!("t{i}").into()));
        }
        assert_eq!(l.len(), COUNT);
        // a repeated item moves to the top instead of appearing twice
        add(&mut l, Entry::Text("t30".into()));
        assert!(l.len() == COUNT && matches!(&l[0], Entry::Text(t) if &**t == "t30"));
        for i in 0..5 {
            add(&mut l, Entry::Picture { png: vec![i; 5 << 20].into(), w: 1, h: 1, thumb: (1, 1, vec![0; 4]).into() });
        }
        assert_eq!(l.len(), 2);
    }

    /// A real clipboard, but of a separate, invisible Windows station. The user's clipboard stays untouched.
    #[test]
    fn clipboard_round_trip() {
        let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "clip::tests::on_own_station", "--ignored", "--nocapture"]).output().unwrap();
        let t = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && t.contains("1 passed"), "{t}{}", String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    #[ignore = "uruchamia go clipboard_round_trip w osobnym procesie"]
    fn on_own_station() {
        unsafe {
            let before = GetProcessWindowStation().unwrap();
            let st = CreateWindowStationW(None, 0, 0x37f, None).unwrap();
            assert_ne!(st.0, before.0);
            SetProcessWindowStation(st).unwrap();
            draw::init();
            assert!(open_clipboard());
            EmptyClipboard().unwrap();
            CloseClipboard().unwrap();
            assert!(read().is_none());
            let e = Entry::Text("zażółć\r\ngęślą".into());
            assert!(put(&e, false));
            assert!(read().is_some_and(|r| r.same(&e)));
            // image: PNG -> clipboard -> PNG
            let c = Canvas::new(300, 200);
            c.fill(-5.0, -5.0, 400.0, 400.0, 0.0, 0xff204060);
            c.fill(50.0, 50.0, 100.0, 100.0, 0.0, 0xffff8000);
            let f = std::env::temp_dir().join(format!("docko-clip-{}.png", std::process::id()));
            c.save_png(&f.to_string_lossy());
            let (png, w, h, thumb) = draw::to_png(draw::from_png(&std::fs::read(&f).unwrap()).unwrap(), 72, 40).unwrap();
            let _ = std::fs::remove_file(f);
            assert_eq!((w, h, thumb.0, thumb.1), (300, 200, 60, 40));
            assert!(put(&Entry::Picture { png: png.into(), w, h, thumb: thumb.into() }, false));
            let Some(Entry::Picture { w: 300, h: 200, thumb, .. }) = read() else { panic!("brak obrazu") };
            let px = |x: usize, y: usize| &thumb.2[(y * 60 + x) * 4..][..3];
            assert_eq!((px(20, 20), px(55, 5)), (&[0u8, 0x80, 0xff][..], &[0x60u8, 0x40, 0x20][..]));
            // a password from a password manager is skipped
            for (name, value) in [(w!("ExcludeClipboardContentFromMonitorProcessing"), 1u32), (w!("CanIncludeInClipboardHistory"), 0), (w!("Clipboard Viewer Ignore"), 1)] {
                assert!(tools::copy("tajne", false));
                assert!(open_clipboard());
                let m = GlobalAlloc(GMEM_MOVEABLE, 4).unwrap();
                *(GlobalLock(m) as *mut u32) = value;
                let _ = GlobalUnlock(m);
                SetClipboardData(RegisterClipboardFormatW(name), Some(HANDLE(m.0))).unwrap();
                CloseClipboard().unwrap();
                assert!(read().is_none());
            }
        }
    }
}

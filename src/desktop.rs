//! Desktop widgets: separate small windows below all programs. They are moved with the mouse.
use crate::config::{self, color, Config, Desk};
use crate::draw::Canvas;
use crate::events::{self, Event};
use crate::widgets::{self, days, Shown, System, Widget};
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use crate::lang::{self, tr};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const MONTHS: [(&str, &str); 12] = [
    ("styczeń", "stycznia"), ("luty", "lutego"), ("marzec", "marca"), ("kwiecień", "kwietnia"), ("maj", "maja"), ("czerwiec", "czerwca"),
    ("lipiec", "lipca"), ("sierpień", "sierpnia"), ("wrzesień", "września"), ("październik", "października"), ("listopad", "listopada"), ("grudzień", "grudnia"),
];

/// Built-in desktop widgets; the @ sign tells them apart from files
pub fn builtin() -> [(String, Widget); 3] {
    let w = |id: &str, name: &str, icon: &str, caption: &str| (id.to_string(), Widget { name: name.into(), icon: icon.into(), caption: caption.into(), ..Default::default() });
    [w("@calendar", "Kalendarz", "E787", "Miesiąc i wydarzenia z podpiętych kalendarzy"), w("@clock", "Duży zegar", "E823", "Godzina i data"), w("@computer", "Komputer", "E9D9", "Procesor, pamięć i dysk")]
}

/// limits of a widget's size
pub const SMALLEST: f32 = 0.6;
pub const LARGEST: f32 = 4.0;

/// Resizing by dragging a corner; the opposite corner stays in place
#[derive(Clone, Copy)]
struct Sizing {
    /// size when it started
    scale: f32,
    from: POINT,
    /// the window at the start, in the coordinates from the settings
    rect: RECT,
    right: bool,
    bottom: bool,
    now: f32,
}

impl Sizing {
    fn to(&self, q: POINT) -> f32 {
        let (w, h) = ((self.rect.right - self.rect.left) as f32, (self.rect.bottom - self.rect.top) as f32);
        let out = |d: i32, far: bool| if far { d as f32 } else { -d as f32 };
        // the cursor's way along the diagonal
        let by = (out(q.x - self.from.x, self.right) * w + out(q.y - self.from.y, self.bottom) * h) / (w * w + h * h).max(1.0);
        ((self.scale * (1.0 + by) * 50.0).round() / 50.0).clamp(SMALLEST, LARGEST)
    }

    fn place(&self, (w, h): (i32, i32)) -> POINT {
        POINT { x: if self.right { self.rect.left } else { self.rect.right - w }, y: if self.bottom { self.rect.top } else { self.rect.bottom - h } }
    }
}

/// The corner under the cursor: (right, bottom)
fn corner(x: i32, y: i32, (w, h): (i32, i32), z: f32) -> Option<(bool, bool)> {
    let n = (15.0 * z).max(12.0) as i32;
    ((x < n || x >= w - n) && (y < n || y >= h - n)).then_some((x >= w - n, y >= h - n))
}

struct Item {
    hwnd: HWND,
    id: String,
    canvas: Canvas,
    shown: Option<Shown>,
    /// how many months the calendar is scrolled by
    month: i64,
    /// the day clicked in the calendar
    picked: Option<i64>,
    /// events on the list that can be changed: (row, address, occurrence)
    rows: Vec<(usize, String, String)>,
    /// what is drawn
    key: String,
    /// (cursor at the start, window at the start, whether it moved)
    drag: Option<(POINT, POINT, bool)>,
    raised: bool,
    /// size from the settings
    scale: f32,
    z: f32,
    sizing: Option<Sizing>,
    /// the cursor is over the widget: shows the corner to drag
    hover: bool,
}

thread_local!(static ITEMS: RefCell<Vec<Item>> = const { RefCell::new(vec![]) });

fn with<R>(hwnd: HWND, f: impl FnOnce(&mut Item) -> R) -> Option<R> {
    ITEMS.with(|v| v.try_borrow_mut().ok().and_then(|mut v| v.iter_mut().find(|i| i.hwnd == hwnd).map(f)))
}

pub fn register(module: HINSTANCE) {
    unsafe {
        let c = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: w!("DockWidzet"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&c);
    }
}

/// Matches the windows to the settings and draws what changed.
pub fn sync(cfg: &Config, sys: &System, scale: f32, test: bool, reload: bool) {
    ITEMS.with(|v| {
        let Ok(mut v) = v.try_borrow_mut() else { return };
        v.retain(|i| {
            let keep = cfg.desktop.iter().any(|d| d.widget == i.id);
            if !keep {
                unsafe { let _ = DestroyWindow(i.hwnd); }
            }
            keep
        });
        for d in &cfg.desktop {
            if !v.iter().any(|i| i.id == d.widget) {
                let shown = if d.widget.starts_with('@') { None } else { widgets::load(&d.widget).map(Shown::new) };
                if shown.is_none() && !builtin().iter().any(|b| b.0 == d.widget) {
                    continue;
                }
                let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
                let Ok(hwnd) = (unsafe { CreateWindowExW(ex, w!("DockWidzet"), w!("Widget"), WS_POPUP, 0, 0, 1, 1, None, None, None, None) }) else { continue };
                v.push(Item { hwnd, id: d.widget.clone(), canvas: Canvas::new(1, 1), shown, month: 0, picked: None, rows: vec![], key: String::new(), drag: None, raised: false, scale: 1.0, z: 1.0, sizing: None, hover: false });
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
            let Some(i) = v.iter_mut().find(|i| i.id == d.widget) else { continue };
            if reload && i.shown.is_some() {
                i.shown = widgets::load(&d.widget).map(Shown::new);
            }
            i.scale = d.scale;
            i.z = scale * i.sizing.map_or(d.scale, |s| s.now);
            i.update(cfg, sys, d, test);
            i.level();
        }
    });
}

pub fn close() {
    ITEMS.with(|v| {
        if let Ok(mut v) = v.try_borrow_mut() {
            v.drain(..).for_each(|i| unsafe { let _ = DestroyWindow(i.hwnd); });
        }
    });
}

pub fn snapshot(path: &str) {
    ITEMS.with(|v| v.borrow().iter().enumerate().for_each(|(n, i)| i.canvas.save_png(&format!("{path}-pulpit-{n}.png"))));
}

/// The month moved by `by`: (year, month)
fn shift(y: i64, m: i64, by: i64) -> (i64, i64) {
    let n = y * 12 + m - 1 + by;
    (n.div_euclid(12), n.rem_euclid(12) + 1)
}

/// 42 days of the grid starting on Monday: (day, whether in this month, day number since 1970)
fn grid(y: i64, m: i64) -> [(i64, bool, i64); 42] {
    let first = days(y, m, 1);
    let start = first - (first + 3).rem_euclid(7);
    let (ny, nm) = shift(y, m, 1);
    let (py, pm) = shift(y, m, -1);
    let (next, prev) = (days(ny, nm, 1), days(py, pm, 1));
    std::array::from_fn(|i| {
        let n = start + i as i64;
        if n < first { (n - prev + 1, false, n) } else if n >= next { (n - next + 1, false, n) } else { (n - first + 1, true, n) }
    })
}

/// Day number since 1970 -> (year, month, day)
fn date(n: i64) -> (i64, i64, i64) {
    let y = 1970 + n.div_euclid(366);
    let y = (y..).find(|y| n < days(y + 1, 1, 1)).unwrap();
    let m = (1..12).find(|m| n < days(y, m + 1, 1)).unwrap_or(12);
    (y, m, n - days(y, m, 1) + 1)
}

/// When the event is, for the list of upcoming ones
pub fn when(e: &Event, today: i64) -> String {
    let (_, m, d) = date(e.day);
    let day = match e.day - today {
        ..0 => return tr("trwa").into(),
        0 => tr("dziś").into(),
        1 => tr("jutro").into(),
        _ => format!("{d} {}", tr(MONTHS[m as usize - 1].1).chars().take(3).collect::<String>()),
    };
    if e.from_min < 0 { day } else { format!("{day} {:02}:{:02}", e.from_min / 60, e.from_min % 60) }
}

/// The event's time on the selected day
fn hours(e: &Event, day: i64) -> String {
    if e.from_min >= 0 && e.day == day {
        format!("{:02}:{:02}", e.from_min / 60, e.from_min % 60)
    } else if e.from_min >= 0 && e.last == day && e.to_min < 1440 {
        format!("{} {:02}:{:02}", tr("do"), e.to_min / 60, e.to_min % 60)
    } else {
        tr("cały dzień").into()
    }
}

/// event rows below the grid of days
const LINES: usize = 4;

impl Item {
    fn update(&mut self, cfg: &Config, sys: &System, d: &Desk, test: bool) {
        if self.drag.is_some() {
            return;
        }
        let (y, m, day, h, min, wd) = sys.now;
        if let Some(w) = &mut self.shown {
            w.update(sys);
        }
        let look = format!("{:?} {} {} {} {} {} {} {} {} {test}", cfg.style, cfg.background, cfg.opacity, cfg.border, cfg.accent, cfg.text, cfg.corner_radius, self.z, d.x);
        let look = format!("{look} {}", self.hover);
        let data = match self.id.as_str() {
            "@calendar" => format!("{y}-{m}-{day} {} {:?} {} {}", self.month, self.picked, events::version(), if events::any() { h * 60 + min } else { 0 }),
            "@clock" => format!("{day} {h}:{min}"),
            "@computer" => format!("{:?} {:?} {:?}", sys.bar("cpu"), sys.bar("ram"), sys.bar("disk")),
            _ => self.shown.as_ref().map(Shown::key).unwrap_or_default(),
        };
        let key = format!("{look}|{}|{data}", d.y);
        if key == self.key {
            return;
        }
        self.key = key;
        let z = self.z;
        let (w, hh) = match self.id.as_str() {
            "@calendar" => (272.0, if events::any() { 306.0 + LINES as f32 * 24.0 } else { 272.0 }),
            "@clock" => (272.0, 128.0),
            "@computer" => (272.0, 146.0),
            _ => {
                let s = self.shown.as_mut().unwrap();
                self.canvas.font(&cfg.style);
                s.measure(&self.canvas, sys, z * 1.3);
                (s.w / z + 36.0, 78.0)
            }
        };
        let size = ((w * z).ceil() as i32, (hh * z).ceil() as i32);
        if size != (self.canvas.w, self.canvas.h) {
            self.canvas = Canvas::new(size.0, size.1);
        }
        let c = &self.canvas;
        c.font(&cfg.style);
        c.clear();
        let r = cfg.corner_radius.clamp(0.0, 26.0) * z;
        // fully transparent pixels would let clicks through
        c.fill(0.0, 0.0, w * z, hh * z, r, color(&cfg.background, (cfg.opacity * 255 / 100).max(2)));
        c.outline(0.5, 0.5, w * z - 1.0, hh * z - 1.0, r, color(&cfg.border, 200), 1.0);
        let (ink, dim, accent) = (color(&cfg.text, 255), color(&cfg.text, 150), color(&cfg.accent, 255));
        let text = |t: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, col: u32| {
            c.text(t, x * z, y * z, w * z, h * z, size * z, bold, col, true);
        };
        match self.id.as_str() {
            "@calendar" => {
                let (yy, mm) = shift(y, m, self.month);
                text(&format!("{} {yy}", tr(MONTHS[mm as usize - 1].0)), 44.0, 10.0, w - 88.0, 30.0, 15.0, true, ink);
                for (g, x) in [("\u{E76B}", 10.0), ("\u{E76C}", w - 42.0)] {
                    c.glyph(g, x * z, 10.0 * z, 32.0 * z, 30.0 * z, 12.0 * z, dim);
                }
                let cw = (w - 24.0) / 7.0;
                for (i, n) in ["pn", "wt", "śr", "cz", "pt", "so", "nd"].iter().enumerate() {
                    text(tr(n), 12.0 + i as f32 * cw, 44.0, cw, 22.0, 11.5, false, dim);
                }
                let today = days(y, m, day);
                for (i, (n, own, abs)) in grid(yy, mm).into_iter().enumerate() {
                    let (cx, cy) = (12.0 + (i % 7) as f32 * cw + cw / 2.0, 68.0 + (i / 7) as f32 * 32.0 + 16.0);
                    let now = abs == today;
                    if now {
                        c.fill((cx - 14.0) * z, (cy - 14.0) * z, 28.0 * z, 28.0 * z, 14.0 * z, accent);
                    }
                    let col = if now { config::ink(accent) } else if !own { color(&cfg.text, 70) } else if i % 7 > 4 { dim } else { ink };
                    let dots = events::dots(abs);
                    let up = if dots.is_empty() { 0.0 } else { 2.0 };
                    text(&n.to_string(), cx - 16.0, cy - 15.0 - up, 32.0, 30.0, 13.0, now, col);
                    for (j, d) in dots.iter().enumerate() {
                        let x = cx - dots.len() as f32 * 3.0 + j as f32 * 6.0 + 1.0;
                        c.fill(x * z, (cy + 7.0) * z, 4.0 * z, 4.0 * z, 2.0 * z, if now { col } else { color(d, if own { 255 } else { 110 }) });
                    }
                    if self.picked == Some(abs) {
                        c.outline((cx - 15.0) * z, (cy - 15.0) * z, 30.0 * z, 30.0 * z, 15.0 * z, if now { ink } else { accent }, 1.5 * z);
                    }
                }
                if events::any() {
                    let (head, list, none) = match self.picked {
                        Some(p) => {
                            let (_, pm, pd) = date(p);
                            (format!("{}, {pd} {}", tr(widgets::DAYS[(p + 4).rem_euclid(7) as usize]), tr(MONTHS[pm as usize - 1].1)), events::on_day(p), "Brak wydarzeń tego dnia")
                        }
                        None => (tr("Najbliższe").into(), events::upcoming(today, (h * 60 + min) as i32, LINES), "Brak nadchodzących wydarzeń"),
                    };
                    c.fill(16.0 * z, 266.0 * z, (w - 32.0) * z, 1.0, 0.0, color(&cfg.text, 45));
                    c.glyph("\u{E710}", (w - 42.0) * z, 270.0 * z, 28.0 * z, 24.0 * z, 12.0 * z, accent);
                    self.rows = list.iter().enumerate().filter(|(i, (e, _))| !e.resource.is_empty() && (*i < LINES - 1 || list.len() == LINES)).take(LINES).map(|(i, (e, _))| (i, e.resource.clone(), e.key.clone())).collect();
                    c.label(&head, 16.0 * z, 270.0 * z, (w - 62.0) * z, 24.0 * z, 12.0 * z, true, dim);
                    if list.is_empty() {
                        c.label(tr(none), 16.0 * z, 294.0 * z, (w - 32.0) * z, 24.0 * z, 12.5 * z, false, dim);
                    }
                    for (i, (e, col)) in list.iter().take(LINES).enumerate() {
                        let y = 294.0 + i as f32 * 24.0;
                        if i + 1 == LINES && list.len() > LINES {
                            c.label(&lang::message(&format!("i jeszcze {}", list.len() - i)), 24.0 * z, y * z, 200.0 * z, 24.0 * z, 12.0 * z, false, dim);
                            break;
                        }
                        c.fill(16.0 * z, (y + 5.0) * z, 3.0 * z, 14.0 * z, 1.5 * z, color(col, 255));
                        let t = self.picked.map_or_else(|| when(e, today), |p| hours(e, p));
                        c.label(&t, 24.0 * z, y * z, 78.0 * z, 24.0 * z, 12.0 * z, false, dim);
                        c.label(tr(&e.title), 102.0 * z, y * z, (w - 114.0) * z, 24.0 * z, 12.5 * z, false, ink);
                    }
                }
            }
            "@clock" => {
                text(&crate::hour(h as u32, min as u32, &cfg.style), 0.0, 14.0, w, 66.0, 54.0, true, ink);
                text(&format!("{}, {day} {}", tr(widgets::DAYS[wd]), tr(MONTHS[(m.max(1) - 1) as usize].1)), 0.0, 84.0, w, 26.0, 15.0, false, dim);
            }
            "@computer" => {
                for (i, (name, id)) in [("Procesor", "cpu"), ("Pamięć", "ram"), ("Dysk C", "disk")].iter().enumerate() {
                    let (v, y) = (sys.bar(id).unwrap_or(0.0), 14.0 + i as f32 * 40.0);
                    c.label(tr(name), 18.0 * z, y * z, 150.0 * z, 22.0 * z, 13.0 * z, true, ink);
                    let t = format!("{}%", (v * 100.0).round());
                    let tw = c.text(&t, 0.0, 0.0, 900.0, 90.0, 13.0 * z, false, 0, false);
                    c.label(&t, (w - 18.0) * z - tw, y * z, tw + 6.0, 22.0 * z, 13.0 * z, false, dim);
                    c.fill(20.0 * z, (y + 25.0) * z, (w - 40.0) * z, 5.0 * z, 2.5 * z, color(&cfg.text, 45));
                    if v > 0.0 {
                        c.fill(20.0 * z, (y + 25.0) * z, ((w - 40.0) * v.min(1.0)).max(5.0) * z, 5.0 * z, 2.5 * z, accent);
                    }
                }
            }
            _ => {
                if let Some(s) = &self.shown {
                    s.draw(c, 18.0 * z, 0.0, hh * z, z * 1.3, cfg);
                }
            }
        }
        if self.hover {
            for (x, y) in [(10.0, 10.0), (15.0, 10.0), (10.0, 15.0)] {
                c.fill((w - x) * z, (hh - y) * z, 3.0 * z, 3.0 * z, 1.5 * z, dim);
            }
        }
        let p = visible(self.sizing.map_or(POINT { x: d.x, y: d.y }, |s| s.place(size)), size);
        c.show(self.hwnd, p.x, if test { p.y - 10_000 } else { p.y });
    }

    /// "Show desktop" raises the desktop above all windows, so for that time the widget has to be above it.
    fn level(&mut self) {
        unsafe {
            let desktop = |h: HWND| {
                let mut b = [0u16; 32];
                GetClassNameW(h, &mut b);
                ["Progman", "WorkerW"].contains(&crate::apps::wide(&b).as_str())
            };
            let raise = if self.raised || !desktop(GetForegroundWindow()) {
                desktop(GetForegroundWindow())
            } else {
                let mut h = self.hwnd;
                loop {
                    match GetWindow(h, GW_HWNDPREV) {
                        Ok(p) if IsWindowVisible(p).as_bool() && desktop(p) => break true,
                        Ok(p) => h = p,
                        Err(_) => break false,
                    }
                }
            };
            if raise != self.raised {
                self.raised = raise;
                let _ = SetWindowPos(self.hwnd, Some(if raise { HWND_TOPMOST } else { HWND_BOTTOM }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                if !raise {
                    // HWND_BOTTOM alone also removes "always on top"
                    let _ = SetWindowPos(self.hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
        }
    }
}

/// After a monitor is disconnected the widget returns to the nearest screen.
fn visible(p: POINT, (w, h): (i32, i32)) -> POINT {
    unsafe {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let m = MonitorFromRect(&RECT { left: p.x, top: p.y, right: p.x + w, bottom: p.y + h }, MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(m, &mut i).as_bool() {
            return p;
        }
        let a = i.rcMonitor;
        POINT { x: p.x.min(a.right - w).max(a.left), y: p.y.min(a.bottom - h).max(a.top) }
    }
}

/// Place for a new widget: the right side of the screen, each next one lower
pub fn place(cfg: &Config, scale: f32) -> (i32, i32) {
    let a = crate::work_area();
    let n = cfg.desktop.len() as i32;
    let step = (150.0 * scale) as i32;
    // a calendar with events is taller
    let tall = if n > 0 { step * if events::any() && cfg.desktop.iter().any(|d| d.widget == "@calendar") { 2 } else { 1 } } else { 0 };
    let rows = ((a.bottom - a.top - (320.0 * scale) as i32) / step).max(1);
    (a.right - ((296.0 + (n / rows) as f32 * 290.0) * scale) as i32, a.top + (24.0 * scale) as i32 + n % rows * step + tall)
}

/// The day chosen in the calendar, otherwise today
fn chosen_day(hwnd: HWND) -> Option<chrono::NaiveDate> {
    let (y, m, d, ..) = crate::with(|d| d.sys.now)?;
    let n = with(hwnd, |i| i.picked)?.unwrap_or(days(y, m, d));
    let (y, m, d) = date(n);
    chrono::NaiveDate::from_ymd_opt(y as i32, m as u32, d as u32)
}

fn menu(hwnd: HWND, id: &str) {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        if id == "@calendar" {
            let _ = AppendMenuW(m, MF_STRING, 9, &lang::wide("Dodaj wydarzenie"));
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        }
        for (i, t) in ["Większy", "Mniejszy", "Zwykły rozmiar", "Usuń z pulpitu", "Ustawienia"].into_iter().enumerate() {
            let _ = AppendMenuW(m, MF_STRING, i + 1, &lang::wide(t));
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None).0;
        let _ = DestroyMenu(m);
        match cmd {
            1 | 2 => change(id, |v, i| v[i].scale = resized(v[i].scale, if cmd == 1 { 1 } else { -1 })),
            3 => change(id, |v, i| v[i].scale = 1.0),
            4 => change(id, |v, i| { v.remove(i); }),
            5 => crate::panel::open(),
            9 => if let Some(d) = chosen_day(hwnd) { crate::editor::add(d) },
            _ => {}
        }
    }
}

pub fn resized(s: f32, by: i32) -> f32 {
    ((s * 10.0).round() + by as f32).clamp(SMALLEST * 10.0, LARGEST * 10.0) / 10.0
}

/// Draws again without reading new data
fn redraw() {
    crate::with(|d| sync(&d.cfg, &d.sys, d.scale, d.test, false));
}

/// The window in the coordinates from the settings
fn bounds(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe { let _ = GetWindowRect(hwnd, &mut r); }
    let up = if crate::with(|d| d.test).unwrap_or(false) { 10_000 } else { 0 };
    RECT { top: r.top + up, bottom: r.bottom + up, ..r }
}

/// A change made on the desktop: save, refresh and sync with the open settings window
fn change(id: &str, f: impl FnOnce(&mut Vec<Desk>, usize)) {
    let list = crate::with(|d| {
        let mut c = d.raw.clone();
        if let Some(i) = c.desktop.iter().position(|p| p.widget == id) {
            f(&mut c.desktop, i);
        }
        let _ = config::save(&c);
        let list = c.desktop.clone();
        d.preview(c, true);
        list
    });
    if let Some(l) = list {
        crate::panel::desktop_changed(l);
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let cursor = || {
        // from the message, because the cursor may already have moved away
        let mut q = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
        let _ = ClientToScreen(hwnd, &mut q);
        q
    };
    match msg {
        WM_LBUTTONDOWN => {
            let mut r = RECT::default();
            let _ = GetWindowRect(hwnd, &mut r);
            let rect = bounds(hwnd);
            with(hwnd, |i| match corner(lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32, (i.canvas.w, i.canvas.h), i.z) {
                Some((right, bottom)) => i.sizing = Some(Sizing { scale: i.scale, from: cursor(), rect, right, bottom, now: i.scale }),
                None => i.drag = Some((cursor(), POINT { x: r.left, y: r.top }, false)),
            });
            SetCapture(hwnd);
        }
        WM_MOUSEMOVE => {
            let q = cursor();
            let changed = with(hwnd, |i| {
                if let Some(s) = &mut i.sizing {
                    let now = s.to(q);
                    return std::mem::replace(&mut s.now, now) != now;
                }
                !std::mem::replace(&mut i.hover, true)
            });
            if changed == Some(true) {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                redraw();
            }
            let to = with(hwnd, |i| {
                let (from, at, moved) = i.drag.as_mut()?;
                let (dx, dy) = (q.x - from.x, q.y - from.y);
                *moved |= dx.abs() + dy.abs() > 5;
                moved.then_some(POINT { x: at.x + dx, y: at.y + dy })
            });
            if let Some(Some(p)) = to {
                let _ = SetWindowPos(hwnd, None, p.x, p.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
        WM_LBUTTONUP if with(hwnd, |i| i.sizing.is_some()) == Some(true) => {
            let done = with(hwnd, |i| (i.id.clone(), i.sizing.take()));
            let _ = ReleaseCapture();
            if let Some((id, Some(s))) = done.filter(|d| d.1.is_some_and(|s| s.now != s.scale)) {
                let r = bounds(hwnd);
                change(&id, |v, i| (v[i].x, v[i].y, v[i].scale) = (r.left, r.top, s.now));
            }
        }
        0x02A3 /* WM_MOUSELEAVE */ => {
            with(hwnd, |i| i.hover = false);
            redraw();
        }
        WM_SETCURSOR => {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = ScreenToClient(hwnd, &mut p);
            let Some(Some((right, bottom))) = with(hwnd, |i| corner(p.x, p.y, (i.canvas.w, i.canvas.h), i.z)) else { return DefWindowProcW(hwnd, msg, wp, lp) };
            SetCursor(LoadCursorW(None, if right == bottom { IDC_SIZENWSE } else { IDC_SIZENESW }).ok());
            return LRESULT(1);
        }
        WM_LBUTTONUP => {
            let Some(Some((_, _, moved))) = with(hwnd, |i| i.drag.take()) else { return LRESULT(0) };
            let _ = ReleaseCapture();
            let Some((id, z, link)) = with(hwnd, |i| (i.id.clone(), i.z, i.shown.as_ref().map(|s| s.widget.link.clone()))) else { return LRESULT(0) };
            if moved {
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r);
                let test = crate::with(|d| d.test).unwrap_or(false);
                let p = visible(POINT { x: r.left, y: r.top + if test { 10_000 } else { 0 } }, (r.right - r.left, r.bottom - r.top));
                change(&id, |v, i| (v[i].x, v[i].y) = (p.x, p.y));
            } else if id == "@calendar" {
                let (x, y) = (lp.0 as i16 as f32 / z, (lp.0 >> 16) as i16 as f32 / z);
                if y < 44.0 {
                    with(hwnd, |i| {
                        i.month = if x < 44.0 { i.month - 1 } else if x > 228.0 { i.month + 1 } else { 0 };
                        i.picked = None;
                    });
                } else if y >= 266.0 {
                    if y < 294.0 && x >= 226.0 {
                        if let Some(d) = chosen_day(hwnd) {
                            crate::editor::add(d);
                        }
                    } else if let Some(Some((_, url, key))) = with(hwnd, |i| i.rows.iter().find(|r| (y - 294.0) / 24.0 >= r.0 as f32 && (y - 294.0) / 24.0 < r.0 as f32 + 1.0).cloned()) {
                        crate::editor::change(&url, &key);
                    }
                    return LRESULT(0);
                } else if events::any() {
                    // a second click on the same day returns to the upcoming events
                    let now = crate::with(|d| d.sys.now);
                    let at = (((x - 12.0) / (248.0 / 7.0)).floor(), ((y - 68.0) / 32.0).floor());
                    let cell = ((0.0..7.0).contains(&at.0) && (0.0..6.0).contains(&at.1)).then(|| at.1 as usize * 7 + at.0 as usize);
                    with(hwnd, |i| {
                        let Some((y, m, ..)) = now else { return };
                        let (y, m) = shift(y, m, i.month);
                        let day = cell.map(|c| grid(y, m)[c].2);
                        i.picked = if i.picked == day { None } else { day };
                    });
                }
                crate::with(|d| d.extras(false));
            } else if let Some(k) = link.filter(|k| widgets::safe_link(k)) {
                crate::open(&k);
            }
        }
        WM_CAPTURECHANGED => { with(hwnd, |i| (i.drag, i.sizing) = (None, None)); }
        WM_RBUTTONUP => {
            if let Some(id) = with(hwnd, |i| i.id.clone()) {
                menu(hwnd, &id);
            }
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_change_the_size() {
        assert_eq!([(3, 3), (270, 3), (3, 395), (270, 395), (100, 3), (100, 200)].map(|p| corner(p.0, p.1, (272, 402), 1.0)),
            [Some((false, false)), Some((true, false)), Some((false, true)), Some((true, true)), None, None]);
        let s = Sizing { scale: 1.0, from: POINT { x: 372, y: 502 }, rect: RECT { left: 100, top: 100, right: 372, bottom: 502 }, right: true, bottom: true, now: 1.0 };
        assert_eq!((s.to(POINT { x: 644, y: 904 }), s.to(POINT { x: 372, y: 502 }), s.to(POINT { x: 0, y: 0 }), s.to(POINT { x: 9000, y: 9000 })), (2.0, 1.0, SMALLEST, LARGEST));
        // the opposite corner stays in place
        let left = Sizing { from: POINT { x: 100, y: 502 }, right: false, ..s };
        assert_eq!(left.to(POINT { x: -172, y: 904 }), 2.0);
        assert_eq!((left.place((544, 804)), s.place((544, 804))), (POINT { x: -172, y: 100 }, POINT { x: 100, y: 100 }));
        assert_eq!((resized(1.0, 1), resized(1.24, 1), resized(4.0, 1), resized(0.6, -1)), (1.1, 1.3, 4.0, 0.6));
    }

    #[test]
    fn months() {
        assert_eq!((shift(2026, 12, 1), shift(2026, 1, -1), shift(2026, 5, -17)), ((2027, 1), (2025, 12), (2024, 12)));
        // December 2026 starts on a Tuesday
        let g = grid(2026, 12);
        assert_eq!((g[0].0, g[0].1, g[1].0, g[1].1, g[31].0, g[32].0, g[32].1), (30, false, 1, true, 31, 1, false));
        // February 2027 starts on a Monday and has 28 days
        let g = grid(2027, 2);
        assert_eq!((g[0].0, g[27].0, g[28].0, g[28].1), (1, 28, 1, false));
        for d in [(1970, 1, 1), (2026, 12, 31), (2027, 1, 1), (2028, 2, 29), (2099, 12, 31)] {
            assert_eq!(date(days(d.0, d.1, d.2)), d);
        }
        assert_eq!(grid(2028, 2).iter().filter(|d| d.1).count(), 29);
    }
}

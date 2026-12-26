//! Widżety na pulpicie: osobne małe okna pod wszystkimi programami. Przeciąga się je myszą.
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

/// Wbudowane widżety pulpitu; znak @ odróżnia je od plików
pub fn builtin() -> [(String, Widget); 3] {
    let w = |id: &str, nazwa: &str, ikona: &str, opis: &str| (id.to_string(), Widget { nazwa: nazwa.into(), ikona: ikona.into(), opis: opis.into(), ..Default::default() });
    [w("@kalendarz", "Kalendarz", "E787", "Miesiąc i wydarzenia z podpiętych kalendarzy"), w("@zegar", "Duży zegar", "E823", "Godzina i data"), w("@komputer", "Komputer", "E9D9", "Procesor, pamięć i dysk")]
}

struct Item {
    hwnd: HWND,
    id: String,
    canvas: Canvas,
    shown: Option<Shown>,
    /// o ile miesięcy przewinięty kalendarz
    month: i64,
    /// dzień kliknięty w kalendarzu
    picked: Option<i64>,
    /// co jest narysowane
    key: String,
    /// (kursor na początku, okno na początku, czy ruszone)
    drag: Option<(POINT, POINT, bool)>,
    raised: bool,
    z: f32,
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

/// Dopasowuje okna do ustawień i rysuje to, co się zmieniło.
pub fn sync(cfg: &Config, sys: &System, scale: f32, test: bool, reload: bool) {
    ITEMS.with(|v| {
        let Ok(mut v) = v.try_borrow_mut() else { return };
        v.retain(|i| {
            let keep = cfg.pulpit.iter().any(|d| d.widzet == i.id);
            if !keep {
                unsafe { let _ = DestroyWindow(i.hwnd); }
            }
            keep
        });
        for d in &cfg.pulpit {
            if !v.iter().any(|i| i.id == d.widzet) {
                let shown = if d.widzet.starts_with('@') { None } else { widgets::load(&d.widzet).map(Shown::new) };
                if shown.is_none() && !builtin().iter().any(|b| b.0 == d.widzet) {
                    continue;
                }
                let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
                let Ok(hwnd) = (unsafe { CreateWindowExW(ex, w!("DockWidzet"), w!("Widget"), WS_POPUP, 0, 0, 1, 1, None, None, None, None) }) else { continue };
                v.push(Item { hwnd, id: d.widzet.clone(), canvas: Canvas::new(1, 1), shown, month: 0, picked: None, key: String::new(), drag: None, raised: false, z: 1.0 });
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
            let Some(i) = v.iter_mut().find(|i| i.id == d.widzet) else { continue };
            if reload && i.shown.is_some() {
                i.shown = widgets::load(&d.widzet).map(Shown::new);
            }
            i.z = scale * d.skala;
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

/// Miesiąc przesunięty o `by`: (rok, miesiąc)
fn shift(y: i64, m: i64, by: i64) -> (i64, i64) {
    let n = y * 12 + m - 1 + by;
    (n.div_euclid(12), n.rem_euclid(12) + 1)
}

/// 42 dni siatki od poniedziałku: (dzień, czy z tego miesiąca, numer dnia od 1970)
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

/// Numer dnia od 1970 -> (rok, miesiąc, dzień)
fn date(n: i64) -> (i64, i64, i64) {
    let y = 1970 + n.div_euclid(366);
    let y = (y..).find(|y| n < days(y + 1, 1, 1)).unwrap();
    let m = (1..12).find(|m| n < days(y, m + 1, 1)).unwrap_or(12);
    (y, m, n - days(y, m, 1) + 1)
}

/// Kiedy jest wydarzenie, na liście najbliższych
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

/// Godzina wydarzenia w wybranym dniu
fn hours(e: &Event, day: i64) -> String {
    if e.from_min >= 0 && e.day == day {
        format!("{:02}:{:02}", e.from_min / 60, e.from_min % 60)
    } else if e.from_min >= 0 && e.last == day && e.to_min < 1440 {
        format!("{} {:02}:{:02}", tr("do"), e.to_min / 60, e.to_min % 60)
    } else {
        tr("cały dzień").into()
    }
}

/// wiersze wydarzeń pod siatką dni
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
        let look = format!("{} {} {} {} {} {} {} {} {test}", cfg.tlo, cfg.krycie, cfg.obwodka, cfg.akcent, cfg.tekst, cfg.zaokraglenie, self.z, d.x);
        let data = match self.id.as_str() {
            "@kalendarz" => format!("{y}-{m}-{day} {} {:?} {} {}", self.month, self.picked, events::version(), if events::any() { h * 60 + min } else { 0 }),
            "@zegar" => format!("{day} {h}:{min}"),
            "@komputer" => format!("{:?} {:?} {:?}", sys.bar("cpu"), sys.bar("ram"), sys.bar("dysk")),
            _ => self.shown.as_ref().map(Shown::key).unwrap_or_default(),
        };
        let key = format!("{look}|{}|{data}", d.y);
        if key == self.key {
            return;
        }
        self.key = key;
        let z = self.z;
        let (w, hh) = match self.id.as_str() {
            "@kalendarz" => (272.0, if events::any() { 306.0 + LINES as f32 * 24.0 } else { 272.0 }),
            "@zegar" => (272.0, 128.0),
            "@komputer" => (272.0, 146.0),
            _ => {
                let s = self.shown.as_mut().unwrap();
                s.measure(&self.canvas, sys, z * 1.3);
                (s.w / z + 36.0, 78.0)
            }
        };
        let size = ((w * z).ceil() as i32, (hh * z).ceil() as i32);
        if size != (self.canvas.w, self.canvas.h) {
            self.canvas = Canvas::new(size.0, size.1);
        }
        let c = &self.canvas;
        c.clear();
        let r = cfg.zaokraglenie.clamp(0.0, 26.0) * z;
        // całkiem przezroczyste piksele przepuszczałyby kliknięcia
        c.fill(0.0, 0.0, w * z, hh * z, r, color(&cfg.tlo, (cfg.krycie * 255 / 100).max(2)));
        c.outline(0.5, 0.5, w * z - 1.0, hh * z - 1.0, r, color(&cfg.obwodka, 200), 1.0);
        let (ink, dim, accent) = (color(&cfg.tekst, 255), color(&cfg.tekst, 150), color(&cfg.akcent, 255));
        let text = |t: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, col: u32| {
            c.text(t, x * z, y * z, w * z, h * z, size * z, bold, col, true);
        };
        match self.id.as_str() {
            "@kalendarz" => {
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
                    let col = if now { config::ink(accent) } else if !own { color(&cfg.tekst, 70) } else if i % 7 > 4 { dim } else { ink };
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
                    c.fill(16.0 * z, 266.0 * z, (w - 32.0) * z, 1.0, 0.0, color(&cfg.tekst, 45));
                    c.label(&head, 16.0 * z, 270.0 * z, (w - 32.0) * z, 24.0 * z, 12.0 * z, true, dim);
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
            "@zegar" => {
                text(&format!("{h:02}:{min:02}"), 0.0, 14.0, w, 66.0, 54.0, true, ink);
                text(&format!("{}, {day} {}", tr(widgets::DAYS[wd]), tr(MONTHS[(m.max(1) - 1) as usize].1)), 0.0, 84.0, w, 26.0, 15.0, false, dim);
            }
            "@komputer" => {
                for (i, (name, id)) in [("Procesor", "cpu"), ("Pamięć", "ram"), ("Dysk C", "dysk")].iter().enumerate() {
                    let (v, y) = (sys.bar(id).unwrap_or(0.0), 14.0 + i as f32 * 40.0);
                    c.label(tr(name), 18.0 * z, y * z, 150.0 * z, 22.0 * z, 13.0 * z, true, ink);
                    let t = format!("{}%", (v * 100.0).round());
                    let tw = c.text(&t, 0.0, 0.0, 900.0, 90.0, 13.0 * z, false, 0, false);
                    c.label(&t, (w - 18.0) * z - tw, y * z, tw + 6.0, 22.0 * z, 13.0 * z, false, dim);
                    c.fill(20.0 * z, (y + 25.0) * z, (w - 40.0) * z, 5.0 * z, 2.5 * z, color(&cfg.tekst, 45));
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
        let p = visible(POINT { x: d.x, y: d.y }, size);
        c.show(self.hwnd, p.x, if test { p.y - 10_000 } else { p.y });
    }

    /// „Pokaż pulpit” wysuwa pulpit nad wszystkie okna, więc na ten czas widżet musi być nad nim.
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
                    // samo HWND_BOTTOM zdejmuje też „zawsze na wierzchu”
                    let _ = SetWindowPos(self.hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
        }
    }
}

/// Po odłączeniu monitora widżet wraca na najbliższy ekran.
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

/// Miejsce dla nowego widżetu: prawa strona ekranu, każdy następny niżej
pub fn place(cfg: &Config, scale: f32) -> (i32, i32) {
    let a = crate::work_area();
    let n = cfg.pulpit.len() as i32;
    let step = (150.0 * scale) as i32;
    // kalendarz z wydarzeniami jest wyższy
    let tall = if n > 0 { step * if events::any() && cfg.pulpit.iter().any(|d| d.widzet == "@kalendarz") { 2 } else { 1 } } else { 0 };
    let rows = ((a.bottom - a.top - (320.0 * scale) as i32) / step).max(1);
    (a.right - ((296.0 + (n / rows) as f32 * 290.0) * scale) as i32, a.top + (24.0 * scale) as i32 + n % rows * step + tall)
}

fn menu(hwnd: HWND, id: &str) {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (i, t) in ["Większy", "Mniejszy", "Usuń z pulpitu", "Ustawienia"].into_iter().enumerate() {
            let _ = AppendMenuW(m, MF_STRING, i + 1, &lang::wide(t));
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None).0;
        let _ = DestroyMenu(m);
        match cmd {
            1 | 2 => change(id, |v, i| v[i].skala = resized(v[i].skala, if cmd == 1 { 1 } else { -1 })),
            3 => change(id, |v, i| { v.remove(i); }),
            4 => crate::panel::open(),
            _ => {}
        }
    }
}

pub fn resized(s: f32, by: i32) -> f32 {
    ((s * 10.0).round() + by as f32).clamp(6.0, 25.0) / 10.0
}

/// Zmiana zrobiona na pulpicie: zapis, odświeżenie i uzgodnienie z otwartym panelem
fn change(id: &str, f: impl FnOnce(&mut Vec<Desk>, usize)) {
    let list = crate::with(|d| {
        let mut c = d.raw.clone();
        if let Some(i) = c.pulpit.iter().position(|p| p.widzet == id) {
            f(&mut c.pulpit, i);
        }
        let _ = config::save(&c);
        let list = c.pulpit.clone();
        d.preview(c, true);
        list
    });
    if let Some(l) = list {
        crate::panel::desktop_changed(l);
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let cursor = || {
        // z komunikatu, bo kursor mógł już odjechać
        let mut q = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
        let _ = ClientToScreen(hwnd, &mut q);
        q
    };
    match msg {
        WM_LBUTTONDOWN => {
            let mut r = RECT::default();
            let _ = GetWindowRect(hwnd, &mut r);
            with(hwnd, |i| i.drag = Some((cursor(), POINT { x: r.left, y: r.top }, false)));
            SetCapture(hwnd);
        }
        WM_MOUSEMOVE => {
            let q = cursor();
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
        WM_LBUTTONUP => {
            let Some(Some((_, _, moved))) = with(hwnd, |i| i.drag.take()) else { return LRESULT(0) };
            let _ = ReleaseCapture();
            let Some((id, z, link)) = with(hwnd, |i| (i.id.clone(), i.z, i.shown.as_ref().map(|s| s.widget.klik.clone()))) else { return LRESULT(0) };
            if moved {
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r);
                let test = crate::with(|d| d.test).unwrap_or(false);
                let p = visible(POINT { x: r.left, y: r.top + if test { 10_000 } else { 0 } }, (r.right - r.left, r.bottom - r.top));
                change(&id, |v, i| (v[i].x, v[i].y) = (p.x, p.y));
            } else if id == "@kalendarz" {
                let (x, y) = (lp.0 as i16 as f32 / z, (lp.0 >> 16) as i16 as f32 / z);
                if y < 44.0 {
                    with(hwnd, |i| {
                        i.month = if x < 44.0 { i.month - 1 } else if x > 228.0 { i.month + 1 } else { 0 };
                        i.picked = None;
                    });
                } else if events::any() {
                    // drugie kliknięcie tego samego dnia wraca do najbliższych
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
        WM_CAPTURECHANGED => { with(hwnd, |i| i.drag = None); }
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
    fn months() {
        assert_eq!((shift(2026, 12, 1), shift(2026, 1, -1), shift(2026, 5, -17)), ((2027, 1), (2025, 12), (2024, 12)));
        // grudzień 2026 zaczyna się we wtorek
        let g = grid(2026, 12);
        assert_eq!((g[0].0, g[0].1, g[1].0, g[1].1, g[31].0, g[32].0, g[32].1), (30, false, 1, true, 31, 1, false));
        // luty 2027 zaczyna się w poniedziałek i ma 28 dni
        let g = grid(2027, 2);
        assert_eq!((g[0].0, g[27].0, g[28].0, g[28].1), (1, 28, 1, false));
        for d in [(1970, 1, 1), (2026, 12, 31), (2027, 1, 1), (2028, 2, 29), (2099, 12, 31)] {
            assert_eq!(date(days(d.0, d.1, d.2)), d);
        }
        assert_eq!(grid(2028, 2).iter().filter(|d| d.1).count(), 29);
    }
}

#![windows_subsystem = "windows"]
mod apps;
mod auto;
mod clip;
mod config;
mod desktop;
mod draw;
mod events;
mod fetch;
mod ics;
mod lang;
mod live;
mod names;
mod news;
mod notice;
mod panel;
mod places;
mod preview;
mod profiles;
mod setup;
mod taskbar;
mod themes;
mod tools;
mod topbar;
mod update;
mod widgets;
mod zones;

use apps::{same_app, Pin, Win};
use config::{color, Config};
use draw::{Canvas, Image};
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::SystemTime;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::{Com::*, LibraryLoader::GetModuleHandleW, SystemInformation::GetLocalTime, Power::*, Threading::CreateMutexW};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHQueryUserNotificationState, ShellExecuteW, QUNS_RUNNING_D3D_FULL_SCREEN};
use lang::tr;
use widgets::Live;
use windows::Win32::UI::WindowsAndMessaging::*;

/// ile powiększenia dostaje ikona pod kursorem (pół na stronę) i jej sąsiedzi
const WAVE: [f32; 3] = [0.5, 0.55, 0.2];
const REFRESH: usize = 1;
const ANIMATE: usize = 2;
const PEEK: usize = 3;
const HOVER: usize = 4;
/// prośba o zamknięcie docka z innego procesu
pub const QUIT: u32 = WM_APP + 2;
/// przełączenie profilu; numer na liście
pub const PROFILE: u32 = WM_APP + 3;
/// pokaż lub schowaj pasek Windows; na tyle sekund, 0 = do odwołania
const BAR: u32 = WM_APP + 4;
/// pora sprawdzić, czy profil ma się zmienić sam
const AUTO: u32 = WM_APP + 5;
/// rozstaw okna (0) albo zapamiętaj układ (1)
const LAYOUT: u32 = WM_APP + 6;
/// po aktualizacji pokazuje listę zmian
const NEWS: u32 = WM_APP + 7;
/// Nazwa programu. Teksty mają ją wpisaną na stałe, bo odmienia się po polsku.
pub const NAME: &str = "Docko";
/// przycisk z ikonami obok zegara
const TRAY: &str = "@pasek";
const START: &str = "::start";
const TIMER: &str = "@minutnik";
const WINDOWS: &str = "@okna";
const MENU_NEW: usize = 1;
const MENU_CLOSE: usize = 2;
const MENU_EDIT: usize = 3;
const MENU_QUIT: usize = 4;
const MENU_BAR: usize = 5;
const MENU_SPLIT: usize = 6;
const MENU_PROFILE: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// ustawienia programu
    Docko,
    /// menu Start
    Start,
    App,
    Folder,
    Bin,
    Tray,
    /// kilka programów pod jedną ikoną
    Group,
    Timer,
    /// zapamiętany układ okien
    Windows,
}

impl Kind {
    /// ikony, które użytkownik układa sam
    fn own(self) -> bool {
        matches!(self, Kind::App | Kind::Folder | Kind::Group)
    }
}

struct Item {
    kind: Kind,
    name: String,
    launch: String,
    windows: Vec<isize>,
    /// grupa: (nazwa, uruchomienie, okna)
    parts: Vec<(String, String, Vec<isize>)>,
    pinned: bool,
    /// środek ikony wzdłuż docka, względem okna
    x: f32,
    zoom: f32,
}

struct Dock {
    hwnd: HWND,
    /// ustawienia z pliku; tylko te wolno zapisywać
    raw: Config,
    /// to, co widać: z motywem Windows i układem tego monitora
    cfg: Config,
    error: Option<String>,
    stamp: Option<SystemTime>,
    pins: Vec<Pin>,
    windows: Vec<Win>,
    items: Vec<Item>,
    icons: HashMap<String, Option<Image>>,
    canvas: Canvas,
    pos: POINT,
    /// prostokąt docka w oknie
    body: (f32, f32, f32, f32),
    clock_w: f32,
    widgets: Vec<widgets::Shown>,
    widget_stamp: Vec<Option<SystemTime>>,
    sys: widgets::System,
    /// odczyt, który jest już na docku; panel też odświeża dane
    widget_tick: u64,
    scale: f32,
    hover: Option<usize>,
    active: isize,
    clock: (String, String),
    hidden: bool,
    /// na głównym ekranie jest zmaksymalizowane okno, więc dock ma się zwinąć
    covered: bool,
    /// wysunięty myszą mimo takiego okna
    peek: bool,
    /// ile razy z rzędu kursora nie było przy wysuniętym docku
    away: i8,
    /// 0 = widoczny, 1 = zwinięty do kreski
    slide: f32,
    menu: bool,
    /// drugi dock: (numer dodatkowego monitora, okno głównego docka); wygląd i dane bierze z plików
    second: Option<(usize, HWND)>,
    children: Vec<(usize, std::process::Child)>,
    monitor: HMONITOR,
    /// wciśnięta ikona i miejsce wciśnięcia
    press: Option<(usize, f32)>,
    /// przeciągana ikona i położenie kursora
    drag: Option<(usize, f32)>,
    bin_full: bool,
    ticks: u32,
    /// pasek Windows pokazany przyciskiem; po tylu sekundach bez użycia znika
    bar_left: u8,
    /// --test: rysuje poza ekranem i nie chowa się przy pełnym ekranie
    test: bool,
    /// pasek Windows pokazany na chwilę z menu
    show_bar: bool,
    /// górny pasek rezerwuje miejsce na ekranie
    reserve: bool,
    icon_px: i32,
    /// licznik rysowań; panel odświeża podgląd tylko po zmianie
    drawn: std::cell::Cell<u32>,
    dragging: bool,
    /// tryb --zrzut: nie rusza paska
    snapshot: bool,
    area: RECT,
    /// skróty narzędzi zajęte przez inny program albo błędne
    busy: [bool; config::KEYS],
    /// nie było jeszcze pliku ustawień
    fresh: bool,
    /// okna, które mrugają na pasku zadań
    calls: Vec<isize>,
    /// (liczba, mruga) na ikonach; do porównania przy odświeżaniu
    badges: Vec<(u32, bool)>,
    /// (koniec, na ile ustawiono)
    timer: Option<(u64, u64)>,
    game: Option<isize>,
    /// ostatnio sprawdzony profil automatyczny
    wanted: Option<Option<String>>,
    placing: Option<places::Job>,
}

thread_local!(static DOCK: RefCell<Option<Dock>> = const { RefCell::new(None) });

const M: [&str; 12] = ["sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru"];

/// Zajęty stan (np. komunikat przyszedł w trakcie rysowania) pomijamy; nadrobi to zegar.
fn with<R>(f: impl FnOnce(&mut Dock) -> R) -> Option<R> {
    DOCK.with(|d| d.try_borrow_mut().ok().and_then(|mut d| d.as_mut().map(f)))
}

fn clock() -> (String, String) {
    let t = unsafe { GetLocalTime() };
    const D: [&str; 7] = ["ndz.", "pon.", "wt.", "śr.", "czw.", "pt.", "sob."];
    (format!("{:02}:{:02}", t.wHour, t.wMinute), if lang::polish() { format!("{} {:02}.{:02}", D[t.wDayOfWeek as usize % 7], t.wDay, t.wMonth) } else { format!("{} {} {}", tr(D[t.wDayOfWeek as usize % 7]), t.wDay, tr(M[(t.wMonth as usize).clamp(1, 12) - 1])) })
}

impl Dock {
    fn load(&mut self) {
        let stamp = std::fs::metadata(config::path()).and_then(|m| m.modified()).ok();
        if stamp == self.stamp && stamp.is_some() {
            return;
        }
        if stamp.is_none() {
            self.fresh = true;
            let _ = std::fs::write(config::path(), config::template(&apps::taskbar_pins()));
            self.stamp = std::fs::metadata(config::path()).and_then(|m| m.modified()).ok();
        } else {
            self.stamp = stamp;
        }
        match std::fs::read_to_string(config::path()).map_err(|e| e.to_string()).and_then(|t| config::parse(&t)) {
            Ok(c) => {
                self.set(c);
                self.error = None;
            }
            // przy literówce zostaje poprzedni wygląd
            Err(e) => self.error = Some(e),
        }
        self.arrange();
    }

    /// Wygląd dla tego monitora i trybu Windows
    fn shown_config(&self, c: Config) -> Config {
        let c = if self.second.is_some() { auto::second(c) } else { c };
        // --jasny: podgląd do testów
        let light = auto::light() || (self.test && std::env::args().any(|a| a == "--jasny"));
        auto::themed(c, light)
    }

    fn set(&mut self, c: Config) {
        self.raw = c.clone();
        let c = self.shown_config(c);
        if c.przypiete != self.cfg.przypiete {
            self.pins = c.przypiete.iter().map(|p| apps::pin(p)).collect();
        }
        let language = c.jezyk != self.cfg.jezyk;
        let reload = language || c.widzety != self.cfg.widzety || c.dodatki != self.cfg.dodatki;
        self.cfg = c;
        lang::set(&self.cfg.jezyk);
        self.clock = clock();
        if !self.snapshot && self.second.is_none() {
            self.hotkeys(true);
        }
        if reload {
            self.load_widgets();
        }
    }

    /// Skróty docka i narzędzi. Na czas wybierania nowego skrótu w ustawieniach są wyłączone.
    fn hotkeys(&mut self, on: bool) {
        let t = &mut self.cfg.narzedzia;
        unsafe {
            for id in 1..=1 + config::KEYS as i32 {
                let _ = UnregisterHotKey(Some(self.hwnd), id);
            }
            let set = |id, m, k| RegisterHotKey(Some(self.hwnd), id, m | MOD_NOREPEAT, k).is_ok();
            if on && self.cfg.dodatki.skrot {
                set(1, MOD_CONTROL | MOD_ALT, 'D' as u32);
            }
            for i in 0..config::KEYS {
                self.busy[i] = on && *t.on(i) && !tools::parse_key(t.keys()[i]).is_some_and(|(m, k)| set(2 + i as i32, m, k));
            }
            // ekran też nie gaśnie, bo wiele laptopów usypia razem z nim
            SetThreadExecutionState(if t.nie_usypiaj { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS });
            zones::watch(t.strefy);
            if !self.test {
                clip::watch(self.hwnd, t.schowek);
            }
            if !t.na_wierzchu {
                tools::release();
            }
        }
    }

    /// Pliki widżetów w użyciu: z docka i z pulpitu
    fn widget_ids(&self) -> Vec<String> {
        self.cfg.widzety.iter().chain(self.cfg.pulpit.iter().map(|d| &d.widzet)).cloned().collect()
    }

    fn at_top(&self) -> bool {
        self.cfg.gorny_pasek && self.cfg.widzety_u_gory
    }

    fn edge(&self) -> Edge {
        match self.cfg.krawedz.as_str() {
            "left" => Edge::Left,
            "right" => Edge::Right,
            _ => Edge::Bottom,
        }
    }

    fn vertical(&self) -> bool {
        self.edge() != Edge::Bottom
    }

    /// Miejsce na ekranie, na którym jest ten dock
    fn screen(&self) -> RECT {
        if self.second.is_none() {
            return work_area();
        }
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe { let _ = GetMonitorInfoW(self.monitor, &mut i); }
        i.rcWork
    }

    /// Ile jest ikon Docko i Windows na początku
    fn first(&self) -> usize {
        self.items.iter().take_while(|i| matches!(i.kind, Kind::Docko | Kind::Start)).count()
    }

    /// Długość widżetu wzdłuż docka
    fn length(&self, w: &widgets::Shown) -> f32 {
        if self.vertical() { 46.0 * self.scale } else { w.w }
    }

    pub fn hovering(&self) -> bool {
        self.hover.is_some() && self.drag.is_none()
    }

    /// Górny pasek i pulpit; `reload` wczytuje widżety z plików na nowo
    fn extras(&mut self, reload: bool) {
        if self.cfg.gorny_pasek || !self.cfg.pulpit.is_empty() {
            self.sys.update();
        }
        let t = unsafe { GetLocalTime() };
        let day = self.clock.1.split(' ').next().unwrap_or("");
        let program = self.windows.iter().find(|w| w.hwnd == self.active).map_or(tr("Pulpit").into(), |w| apps::name(&w.app));
        let drawn = topbar::sync(&topbar::View {
            cfg: &self.cfg, widgets: if self.at_top() { &self.widgets } else { &[] }, program,
            clock: format!("{day} {} {}  {}", t.wDay, tr(M[(t.wMonth as usize).clamp(1, 12) - 1]), self.clock.0),
            scale: self.scale, hidden: self.hidden, test: self.test, reserve: self.reserve, area: whole(self.monitor), top: self.screen().top,
        });
        if drawn {
            self.drawn.set(self.drawn.get().wrapping_add(1));
        }
        // resztą zajmuje się główny dock
        if self.second.is_some() {
            events::tick(false);
            return;
        }
        if !self.snapshot {
            let e = &self.cfg.dodatki;
            events::tick(e.przypomnienia || e.wydarzenie || self.cfg.pulpit.iter().any(|d| d.widzet == "@calendar"));
        }
        desktop::sync(&self.cfg, &self.sys, self.scale, self.test, reload);
    }

    fn load_widgets(&mut self) {
        self.sys.update();
        self.widget_stamp = widgets::stamp(&self.widget_ids());
        self.widgets = self.cfg.widzety.iter().filter_map(|id| widgets::load(id)).map(widgets::Shown::new).collect();
        let e = &self.cfg.dodatki;
        for (on, k) in [(e.muzyka, Live::Music), (e.glosnosc, Live::Volume), (e.wydarzenie, Live::Event), (e.pogoda, Live::Weather)] {
            if on {
                self.widgets.push(widgets::Shown::live(k));
            }
        }
        self.read_live();
        for w in &mut self.widgets {
            w.update(&self.sys);
        }
        self.extras(true);
    }

    /// Odczyt danych włączonych widżetów na żywo
    fn read_live(&mut self) {
        let e = &self.cfg.dodatki;
        let l = &mut self.sys.live;
        if !self.snapshot {
            live::watch_music(e.muzyka);
        }
        l.track = if e.muzyka { live::track() } else { None };
        l.volume = if e.glosnosc { live::volume() } else { None };
        if e.pogoda {
            l.weather = live::weather(&e.miasto, self.second.is_none() && !self.snapshot);
        }
        let (y, m, d, h, min, _) = self.sys.now;
        let today = widgets::days(y, m, d);
        l.event = e.wydarzenie.then(|| events::upcoming(today, (h * 60 + min) as i32, 1).pop()).flatten().map(|(e, _)| (e.title.clone(), desktop::when(&e, today)));
    }

    /// Od razu po kliknięciu lub kręceniu kółkiem
    pub fn refresh_live(&mut self) {
        self.read_live();
        for w in &mut self.widgets {
            w.update(&self.sys);
        }
        if !self.hidden {
            self.paint();
        }
        self.extras(false);
    }

    fn remind(&mut self) {
        let e = &self.cfg.dodatki;
        if !e.przypomnienia || self.second.is_some() || self.snapshot || !events::any() {
            return;
        }
        self.sys.update();
        let (y, m, d, h, min, _) = self.sys.now;
        for (e, col, left) in events::due(widgets::days(y, m, d), (h * 60 + min) as i32, e.przypomnienie_min as i32) {
            let when = format!("{:02}:{:02}, {}", e.from_min / 60, e.from_min % 60, lang::message(&if left == 0 { "teraz".into() } else { format!("za {left} min") }));
            notice::show(tr(&e.title), &when, &col, &self.cfg, self.scale, 20_000, self.test);
        }
    }

    /// Po jednym procesie na każdy dodatkowy monitor
    fn other_monitors(&mut self) {
        if self.second.is_some() || self.snapshot {
            return;
        }
        let n = if self.cfg.dodatki.drugi_monitor { monitors().len() } else { 0 };
        self.children.retain_mut(|(i, c)| {
            if *i >= n {
                stop(c);
            }
            matches!(c.try_wait(), Ok(None)) && *i < n
        });
        for i in 0..n {
            if !self.children.iter().any(|c| c.0 == i) {
                let mut cmd = std::process::Command::new(std::env::current_exe().unwrap_or_default());
                cmd.args(["--monitor", &i.to_string(), &(self.hwnd.0 as isize).to_string()]);
                if self.test {
                    cmd.arg("--test");
                }
                if let Ok(c) = cmd.spawn() {
                    self.children.push((i, c));
                }
            }
        }
    }

    /// Zmiana z panelu: od razu widoczna, zapis na dysk robi panel.
    /// W trakcie przeciągania suwaka ikony są tylko skalowane; ostre wczytują się na końcu.
    fn preview(&mut self, c: Config, done: bool) {
        self.dragging = !done;
        let language = c.jezyk != self.cfg.jezyk;
        self.set(c);
        self.arrange();
        if !self.hidden {
            self.paint();
        }
        self.extras(language);
    }

    /// Pomniejszony dock na podglądzie w panelu, dokładnie taki, jak na ekranie.
    fn draw_preview(&self, c: &Canvas, x: f32, y: f32, w: f32, h: f32) {
        if self.hidden {
            self.paint();
        } else if self.slide >= 1.0 {
            self.draw();
        }
        let (bx, by, bw, bh) = self.body;
        let k = 0.9f32.min((w - 32.0) / bw).min((h - 24.0) / bh);
        if self.vertical() {
            if self.cfg.gorny_pasek {
                topbar::preview(c, x, y, w, h);
            }
            let left = if self.edge() == Edge::Left { x + 12.0 } else { x + w - 12.0 - bw * k };
            c.canvas(&self.canvas, left - bx * k, y + (h - bh * k) / 2.0 - by * k, k, (x, y, w, h));
            return;
        }
        let left = match self.cfg.pozycja.as_str() {
            "left" => x + 12.0,
            "right" => x + w - 12.0 - bw * k,
            _ => x + (w - bw * k) / 2.0,
        };
        let gap = (self.cfg.od_dolu as f32 * self.scale * k).min(h - bh * k - 8.0);
        if self.cfg.gorny_pasek {
            topbar::preview(c, x, y, w, h);
        }
        c.canvas(&self.canvas, left - bx * k, y + h - gap - (by + bh) * k, k, (x, y, w, h));
    }

    /// Buduje listę ikon i przelicza układ.
    fn arrange(&mut self) {
        let mut items: Vec<Item> = self
            .pins
            .iter()
            .map(|p| Item { kind: if !p.parts.is_empty() { Kind::Group } else if p.target.is_empty() && std::path::Path::new(&p.launch).is_dir() { Kind::Folder } else { Kind::App }, name: p.name.clone(), launch: p.launch.clone(), windows: self.windows.iter().filter(|w| p.has(&w.app)).map(|w| w.hwnd).collect(), parts: p.parts.iter().map(|p| (p.name.clone(), p.launch.clone(), self.windows.iter().filter(|w| p.has(&w.app)).map(|w| w.hwnd).collect())).collect(), pinned: true, x: 0.0, zoom: 1.0 })
            .collect();
        let extra = |kind, name: &str, launch: &str| Item { kind, name: tr(name).into(), launch: launch.into(), windows: vec![], parts: vec![], pinned: false, x: 0.0, zoom: 1.0 };
        if self.cfg.ikona_windows {
            items.insert(0, extra(Kind::Start, "Windows", START));
        }
        if self.cfg.ikona_docko {
            // okno ustawień trafia do tej ikony, bo to ten sam program
            items.insert(0, extra(Kind::Docko, NAME, &std::env::current_exe().unwrap_or_default().to_string_lossy()));
        }
        if self.cfg.otwarte_okna {
            for w in &self.windows {
                if items.iter().any(|i| i.windows.contains(&w.hwnd)) {
                    continue;
                }
                match items.iter_mut().find(|i| !i.pinned && same_app(&i.launch, &w.app)) {
                    Some(i) => i.windows.push(w.hwnd),
                    None => items.push(Item { kind: Kind::App, name: apps::name(&w.app), launch: w.app.clone(), windows: vec![w.hwnd], parts: vec![], pinned: false, x: 0.0, zoom: 1.0 }),
                }
            }
        }
        if self.cfg.dodatki.uklad_okien {
            items.push(extra(Kind::Windows, "Układ okien", WINDOWS));
        }
        if self.cfg.dodatki.minutnik {
            items.push(extra(Kind::Timer, "Minutnik", TIMER));
        }
        if self.cfg.dodatki.kosz {
            items.push(extra(Kind::Bin, "Kosz", apps::BIN));
        }
        if self.cfg.dodatki.ikony_zegara && self.cfg.chowaj_pasek {
            items.push(extra(Kind::Tray, "Ikony obok zegara", TRAY));
        }
        let (s, v) = (self.scale, self.vertical());
        let (icon, gap, margin) = (self.cfg.wielkosc_ikon * s, self.cfg.odstep * s, self.cfg.margines * s);
        let (fala, mut pinned) = (self.cfg.fala, false);
        let mut x = margin;
        for (i, it) in items.iter_mut().enumerate() {
            if i > 0 {
                x += gap;
            }
            // jak w macOS: kreska między przypiętymi a resztą
            if fala && i > 0 && !it.pinned && pinned {
                x += gap + 4.0 * s;
            }
            pinned = it.pinned;
            it.x = x + icon / 2.0;
            x += icon;
        }
        let top_widgets = self.at_top();
        for w in self.widgets.iter_mut().filter(|_| !top_widgets) {
            w.measure(&self.canvas, &self.sys, s);
            // bez ikon nie ma czego oddzielać
            if x > margin {
                x += gap.max(10.0 * s) + 4.0 * s;
            }
            w.x = x;
            x += if v { 46.0 * s } else { w.w };
        }
        self.clock_w = 0.0;
        if self.cfg.zegar {
            self.clock_w = if v { 40.0 } else { 66.0 } * s;
            x += gap + self.clock_w;
        }
        let long = x + margin;
        let thick = icon + 2.0 * margin + 4.0 * s;
        // zapas na powiększoną ikonę i podpis: w głąb ekranu i na końcach docka
        let grow = if fala { icon * (self.cfg.powiekszenie - 1.0) * WAVE.iter().map(|w| 2.0 * w).sum::<f32>() / 2.0 } else { 0.0 };
        let side = if v { 24.0 * s } else { 90.0 * s }.max(grow + 12.0 * s);
        let deep = icon * (self.cfg.powiekszenie - 1.0) + if v { 190.0 } else { 34.0 } * s;
        let (w, h) = if v { ((thick + deep).ceil() as i32 + 1, (long + 2.0 * side).ceil() as i32) } else { ((long + 2.0 * side).ceil() as i32, (deep + thick).ceil() as i32 + 1) };
        for it in &mut items {
            it.x += side;
        }
        for w in &mut self.widgets {
            w.x += side;
        }
        self.body = match self.edge() {
            Edge::Bottom => (side, deep, long, thick),
            Edge::Left => (0.0, side, thick, long),
            Edge::Right => (w as f32 - thick, side, thick, long),
        };
        self.items = items;
        self.hover = None;
        self.press = None;
        if (w, h) != (self.canvas.w, self.canvas.h) {
            self.canvas = Canvas::new(w, h);
        }
        let a = self.screen();
        self.area = a;
        let edge = (12.0 * s) as i32;
        let away = (self.cfg.od_dolu as f32 * s) as i32;
        // początek, środek albo koniec krawędzi
        let along = |from: i32, to: i32, size: i32| match self.cfg.pozycja.as_str() {
            "left" => from + edge - side as i32,
            "right" => to - edge - side as i32 - long as i32,
            _ => (from + to - size) / 2,
        };
        self.pos = match self.edge() {
            Edge::Bottom => POINT { x: along(a.left, a.right, w), y: a.bottom - h - away },
            Edge::Left => POINT { x: a.left + away, y: along(a.top, a.bottom, h) },
            Edge::Right => POINT { x: a.right - w - away, y: along(a.top, a.bottom, h) },
        };
        if self.test {
            self.pos.y -= 10_000;
        }
        let size = (icon * self.cfg.powiekszenie).ceil() as i32;
        if size != self.icon_px && !self.dragging {
            self.icons.clear();
            self.icon_px = size;
        }
        // grupa rysuje się z ikon swoich programów
        let need: Vec<String> = self.items.iter().flat_map(|i| if i.kind == Kind::Group { i.parts.iter().map(|p| p.1.clone()).collect() } else { vec![i.launch.clone()] }).collect();
        for src in &need {
            self.icons.entry(src.clone()).or_insert_with(|| if [TRAY, START, TIMER, WINDOWS].contains(&src.as_str()) { None } else { apps::icon(src, size).map(Image::new) });
        }
        self.icons.retain(|k, _| need.contains(k));
    }

    fn paint(&self) {
        let c = &self.canvas;
        let (mut p, a) = (self.pos, self.shown_area());
        let (bx, by, bw, bh) = self.body;
        if self.slide >= 1.0 {
            // sama kreska przy krawędzi; prawie przezroczysty pas na długość docka łapie kursor
            let (s, w, h) = (self.scale, c.w as f32, c.h as f32);
            let (tint, line) = (color(&self.cfg.tlo, 2), color(&self.cfg.akcent, 220));
            c.clear();
            match self.edge() {
                Edge::Bottom => {
                    c.fill(bx, h - 4.0 * s, bw, 4.0 * s, 0.0, tint);
                    c.fill(bx + bw / 2.0 - 60.0 * s, h - 4.0 * s, 120.0 * s, 4.0 * s, 2.0 * s, line);
                    p.y = a.bottom - c.h;
                }
                e => {
                    let x = if e == Edge::Left { 0.0 } else { w - 4.0 * s };
                    c.fill(x, by, 4.0 * s, bh, 0.0, tint);
                    c.fill(x, by + bh / 2.0 - 60.0 * s, 4.0 * s, 120.0 * s, 2.0 * s, line);
                    p.x = if e == Edge::Left { a.left } else { a.right - c.w };
                }
            }
        } else {
            self.draw();
            let k = self.slide * self.slide;
            match self.edge() {
                Edge::Bottom => p.y += (((a.bottom - p.y) as f32 - by).max(0.0) * k) as i32,
                Edge::Left => p.x -= (((p.x - a.left) as f32 + bw).max(0.0) * k) as i32,
                Edge::Right => p.x += (((a.right - p.x) as f32 - bx).max(0.0) * k) as i32,
            }
        }
        self.drawn.set(self.drawn.get().wrapping_add(1));
        c.show_in(self.hwnd, p.x, p.y, Some(RECT { left: a.left, top: p.y, right: a.right, bottom: a.bottom }));
    }

    /// Ekran docka we współrzędnych jego okna
    fn shown_area(&self) -> RECT {
        let d = if self.test { 10_000 } else { 0 };
        RECT { top: self.area.top - d, bottom: self.area.bottom - d, ..self.area }
    }

    fn slide_goal(&self) -> f32 {
        if self.covered && !self.peek { 1.0 } else { 0.0 }
    }

    /// Kursor przy krawędzi: dock wysuwa się i zostaje, dopóki kursor jest w pobliżu.
    fn peek(&mut self) {
        if self.covered && !self.peek {
            (self.peek, self.away) = (true, 0);
            unsafe {
                SetTimer(Some(self.hwnd), PEEK, 150, None);
                SetTimer(Some(self.hwnd), ANIMATE, 15, None);
            }
        }
    }

    fn watch(&mut self) {
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        let m = (self.cfg.wielkosc_ikon * self.scale * (self.cfg.powiekszenie - 1.0) + 12.0 * self.scale) as i32;
        let (l, t) = (self.pos.x + self.body.0 as i32, self.pos.y + self.body.1 as i32);
        let (r, b) = (l + self.body.2 as i32, t + self.body.3 as i32);
        // od krawędzi ekranu aż za dock
        let a = self.shown_area();
        let z = match self.edge() {
            Edge::Bottom => RECT { left: l - m, top: t - m, right: r + m, bottom: a.bottom },
            Edge::Left => RECT { left: a.left, top: t - m, right: r + m, bottom: b + m },
            Edge::Right => RECT { left: l - m, top: t - m, right: a.right, bottom: b + m },
        };
        let near = p.x >= z.left && p.x <= z.right && p.y >= z.top && p.y <= z.bottom;
        self.away = if near || self.menu || self.drag.is_some() || preview::shown() { 0 } else { self.away + 1 };
        if self.away >= 3 || !self.covered {
            self.peek = false;
            self.hover = None;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), PEEK);
                SetTimer(Some(self.hwnd), ANIMATE, 15, None);
            }
        }
    }

    /// Prostokąt ikony o środku `p` wzdłuż docka; rośnie w głąb ekranu
    fn place(&self, p: f32, size: f32) -> (f32, f32) {
        let (bx, by, bw, bh) = self.body;
        let m = (self.cfg.margines + 4.0) * self.scale;
        match self.edge() {
            Edge::Bottom => (p - size / 2.0, by + bh - m - size),
            Edge::Left => (bx + m, p - size / 2.0),
            Edge::Right => (bx + bw - m - size, p - size / 2.0),
        }
    }

    fn draw(&self) {
        let (c, s, cfg, v) = (&self.canvas, self.scale, &self.cfg, self.vertical());
        let (bx, by, bw, bh) = self.body;
        // przy fali większe ikony rozsuwają dock na boki
        let extra: Vec<f32> = self.items.iter().map(|i| if cfg.fala { cfg.wielkosc_ikon * s * (i.zoom - 1.0) } else { 0.0 }).collect();
        let grow: f32 = extra.iter().sum();
        let (bx, by, bw, bh) = if v { (bx, by - grow / 2.0, bw, bh + grow) } else { (bx - grow / 2.0, by, bw + grow, bh) };
        let mut before = -grow / 2.0;
        let mut at: Vec<f32> = self.items.iter().zip(&extra).map(|(i, e)| { let x = i.x + before + e / 2.0; before += e; x }).collect();
        if let Some((i, p)) = self.drag {
            at[i] = p;
        }
        c.clear();
        c.fill(bx, by, bw, bh, cfg.zaokraglenie * s, color(&cfg.tlo, cfg.krycie * 255 / 100));
        let border = if self.error.is_some() { 0xffff5a5a } else { color(&cfg.obwodka, 200) };
        c.outline(bx + 0.5, by + 0.5, bw - 1.0, bh - 1.0, cfg.zaokraglenie * s, border, 1.0);
        let icon = cfg.wielkosc_ikon * s;
        // cienka kreska w poprzek docka, `len` = długość
        let line = |p: f32, len: f32, col: u32| if v { c.fill(bx + (bw - len) / 2.0, p, len, 1.0, 0.5, col) } else { c.fill(p, by + (bh - len) / 2.0, 1.0, len, 0.5, col) };
        if let Some(i) = self.items.iter().position(|i| !i.pinned && !matches!(i.kind, Kind::Docko | Kind::Start)).filter(|i| cfg.fala && *i > self.first()) {
            line((at[i - 1] + icon * self.items[i - 1].zoom / 2.0 + at[i] - icon * self.items[i].zoom / 2.0) / 2.0, icon * 0.84, color(&cfg.tekst, 70));
        }
        for (it, p) in self.items.iter().zip(&at) {
            let size = icon * it.zoom;
            let (x, y) = self.place(*p, size);
            match self.icons.get(&it.launch) {
                Some(Some(i)) => c.image(i, x, y, size),
                _ if it.kind == Kind::Start => {
                    let (m, gap) = (size * 0.1, size * 0.05);
                    let one = (size - 2.0 * m - gap) / 2.0;
                    for (i, j) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                        c.fill(x + m + i * (one + gap), y + m + j * (one + gap), one, one, size * 0.04, 0xff29a3f5);
                    }
                }
                _ if it.kind == Kind::Group => {
                    c.fill(x, y, size, size, size * 0.22, color(&cfg.tekst, 34));
                    let one = size * 0.37;
                    for (n, p) in it.parts.iter().take(4).enumerate() {
                        let (px, py) = (x + size * 0.1 + (n % 2) as f32 * size * 0.43, y + size * 0.1 + (n / 2) as f32 * size * 0.43);
                        match self.icons.get(&p.1) {
                            Some(Some(i)) => c.image(i, px, py, one),
                            _ => c.fill(px, py, one, one, one * 0.2, color(&cfg.akcent, 160)),
                        }
                    }
                }
                _ if it.kind == Kind::Windows => {
                    c.fill(x, y, size, size, size * 0.24, color(&cfg.tekst, 30));
                    c.glyph("\u{F0E2}", x, y, size, size, size * 0.5, color(&cfg.tekst, 230));
                }
                _ if it.kind == Kind::Timer => {
                    c.fill(x, y, size, size, size * 0.24, color(&cfg.tekst, 30));
                    match self.timer {
                        Some((end, total)) => {
                            let left = end.saturating_sub(auto::now());
                            c.text(&auto::left(left), x - 4.0, y, size + 8.0, size * 0.86, size * if left >= 3600 { 0.27 } else { 0.33 }, true, color(&cfg.tekst, 255), true);
                            // ile zostało
                            c.fill(x + size * 0.14, y + size * 0.76, size * 0.72, size * 0.08, size * 0.04, color(&cfg.tekst, 60));
                            c.fill(x + size * 0.14, y + size * 0.76, size * 0.72 * (left as f32 / total.max(1) as f32).clamp(0.05, 1.0), size * 0.08, size * 0.04, color(&cfg.akcent, 255));
                        }
                        None => c.glyph("\u{E916}", x, y, size, size, size * 0.5, color(&cfg.tekst, 230)),
                    }
                }
                _ if it.kind == Kind::Tray => {
                    c.fill(x, y, size, size, size * 0.24, color(&cfg.tekst, 30));
                    let g = match self.edge() { _ if self.show_bar => "\u{E711}", Edge::Bottom => "\u{E70E}", Edge::Left => "\u{E76C}", Edge::Right => "\u{E76B}" };
                    c.glyph(g, x, y, size, size, size * 0.42, color(&cfg.tekst, 230));
                }
                _ => {
                    c.fill(x, y, size, size, 8.0 * s, color(&cfg.akcent, 120));
                    c.text(&it.name.chars().take(1).collect::<String>().to_uppercase(), x, y, size, size, size * 0.5, true, color(&cfg.tekst, 255), true);
                }
            }
            if !it.windows.is_empty() {
                let on = it.windows.contains(&self.active);
                let (len, w) = (if on { 16.0 } else { 5.0 } * s, 3.5 * s);
                let col = if on { color(&cfg.akcent, 255) } else { color(&cfg.tekst, 130) };
                // od strony krawędzi ekranu
                let m = cfg.margines * s;
                match self.edge() {
                    Edge::Bottom => c.fill(p - len / 2.0, by + bh - m, len, w, w / 2.0, col),
                    Edge::Left => c.fill(bx + m - w, p - len / 2.0, w, len, w / 2.0, col),
                    Edge::Right => c.fill(bx + bw - m, p - len / 2.0, w, len, w / 2.0, col),
                }
            }
        }
        for (it, p) in self.items.iter().zip(&at) {
            let (n, call) = self.badge(it);
            if n == 0 && !call {
                continue;
            }
            // biel na czerwieni czyta się na każdym tle; sama kropka = program woła, ale nie podał liczby
            let size = icon * it.zoom;
            let (x, y) = self.place(*p, size);
            let t = if n > 99 { "99+".into() } else { n.to_string() };
            let h = if n > 0 { 17.0 } else { 11.0 } * s;
            let w = if n > 0 { h.max(c.text(&t, 0.0, 0.0, 200.0, 40.0, 11.0 * s, true, 0, false) + 4.0 * s) } else { h };
            let (x, y) = (x + size - w + 4.0 * s, y - 4.0 * s);
            c.fill(x - 1.5 * s, y - 1.5 * s, w + 3.0 * s, h + 3.0 * s, h / 2.0 + 1.5 * s, color(&cfg.tlo, 255));
            c.fill(x, y, w, h, h / 2.0, 0xffd0261c);
            if n > 0 {
                c.text(&t, x - 4.0 * s, y, w + 8.0 * s, h, 11.0 * s, true, 0xffffffff, true);
            }
        }
        for w in self.widgets.iter().filter(|_| !self.at_top()) {
            let start = w.x + grow / 2.0;
            if v { w.draw_tall(c, bx, start, bw, self.length(w), s, cfg) } else { w.draw(c, start, by, bh, s, cfg) }
            if !self.items.is_empty() || w.x > self.widgets[0].x {
                line(start - (cfg.odstep * s).max(10.0 * s) / 2.0 - 3.0 * s, 26.0 * s, color(&cfg.tekst, 45));
            }
        }
        if cfg.zegar {
            let text = color(&cfg.tekst, 255);
            let (x, y, w, h, big) = if v { (bx, by + bh - cfg.margines * s - self.clock_w, bw, self.clock_w, 14.5) } else { (bx + bw - cfg.margines * s - self.clock_w, by, self.clock_w, bh, 17.0) };
            if cfg.data {
                let day = if v { self.clock.1.split_once(' ').map_or("", |d| d.1) } else { &self.clock.1 };
                c.text(&self.clock.0, x, y + h * 0.16, w, h * 0.38, big * s, true, text, true);
                c.text(day, x - 4.0, y + h * 0.52, w + 8.0, h * 0.3, 11.5 * s, false, color(&cfg.tekst, 170), true);
            } else {
                c.text(&self.clock.0, x, y, w, h, (big + 1.0) * s, true, text, true);
            }
        }
        if let Some((it, p)) = self.hover.and_then(|i| self.items.get(i).zip(at.get(i))).filter(|_| self.drag.is_none() && !preview::shown()) {
            let w = (c.text(&it.name, 0.0, 0.0, 2000.0, 40.0, 12.0 * s, false, 0, false) + 18.0 * s).min(176.0 * s);
            let h = 24.0 * s;
            let (ix, iy) = self.place(*p, icon * cfg.powiekszenie);
            let (x, y) = match self.edge() {
                Edge::Bottom => (p - w / 2.0, (iy - h - 4.0 * s).max(0.0)),
                Edge::Left => (ix + icon * cfg.powiekszenie + 8.0 * s, p - h / 2.0),
                Edge::Right => (ix - 8.0 * s - w, p - h / 2.0),
            };
            c.fill(x, y, w, h, 7.0 * s, color(&cfg.tlo, 245));
            c.text(&it.name, x, y, w, h, 12.0 * s, false, color(&cfg.tekst, 255), true);
        }
    }

    /// (nieprzeczytane, woła o uwagę)
    fn badge(&self, it: &Item) -> (u32, bool) {
        if !self.cfg.dodatki.liczniki {
            return (0, false);
        }
        let n = self.windows.iter().filter(|w| it.windows.contains(&w.hwnd)).map(|w| auto::count(&w.title, &w.app)).sum();
        (n, it.windows.iter().any(|w| self.calls.contains(w)))
    }

    /// Minutnik, liczniki, automatyczny profil i rozstawianie okien; true = trzeba narysować
    fn automatic(&mut self) -> bool {
        let e = self.cfg.dodatki.clone();
        let mut dirty = false;
        let timer = if e.minutnik { auto::timer() } else { None };
        if let Some((end, total)) = timer.filter(|t| t.0 <= auto::now() && self.second.is_none() && !self.snapshot) {
            auto::stop_timer();
            // zakończony dawno temu, gdy Docko nie działało, już nikogo nie obchodzi
            if auto::now() - end < 600 {
                unsafe { let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK); }
                notice::show(tr("Minutnik"), &lang::message(&format!("Minęło {} min", total.div_ceil(60))), &self.cfg.akcent, &self.cfg, self.scale, 60_000, self.test);
            }
        }
        // pasek zmienia się co sekundę tylko w czasie odliczania
        dirty |= timer.is_some() || self.timer.is_some();
        self.timer = timer.filter(|t| t.0 > auto::now());

        let active = self.active;
        self.calls.retain(|w| *w != active && self.windows.iter().any(|o| o.hwnd == *w));
        let badges: Vec<_> = self.items.iter().map(|i| self.badge(i)).collect();
        dirty |= badges != self.badges;
        self.badges = badges;

        if self.second.is_some() || self.snapshot {
            return dirty;
        }
        if e.auto_gry {
            self.game = self.game.filter(|g| unsafe { IsWindow(Some(HWND(*g as _))) }.as_bool()).or_else(|| self.windows.iter().find(|w| auto::is_game(&w.app)).map(|w| w.hwnd));
            if self.game.is_none() && unsafe { SHQueryUserNotificationState() } == Ok(QUNS_RUNNING_D3D_FULL_SCREEN) {
                self.game = Some(self.active);
            }
        } else {
            self.game = None;
        }
        if e.auto_gry || e.auto_godziny || !e.profil_przed.is_empty() {
            let t = unsafe { GetLocalTime() };
            let want = auto::wanted(&e, e.auto_gry && self.game.is_some(), t.wHour as u32 * 60 + t.wMinute as u32);
            // przełączanie poza `with`; zwykłe wyłączenie funkcji też oddaje poprzedni profil
            if self.wanted.as_ref() != Some(&want) {
                self.wanted = Some(want);
                unsafe { let _ = PostMessageW(Some(self.hwnd), AUTO, WPARAM(0), LPARAM(0)); }
            }
        }
        if let Some((good, bad)) = self.placing.as_mut().and_then(|j| j.step(&self.windows)) {
            self.placing = None;
            let text = if bad == 0 { format!("Rozstawiono okna: {good}") } else { format!("Rozstawiono okna: {good}, nie udało się: {bad}") };
            notice::show(&lang::message(&text), "", &self.cfg.akcent, &self.cfg, self.scale, 3000, self.test);
        }
        // chwilę po starcie proces aktualizacji już się zakończył
        if [5, 20].contains(&self.ticks) && self.second.is_none() && !self.snapshot && news::updated() {
            unsafe { let _ = PostMessageW(Some(self.hwnd), NEWS, WPARAM(0), LPARAM(0)); }
        }
        if e.aktualizacje && !self.hidden && !self.test && self.ticks % 600 == 60 && update::due() {
            update::check(false, || {});
        }
        dirty
    }

    /// Co sekundę: okna, zegar, plik z wyglądem. Rysuje tylko, gdy coś się zmieniło.
    fn refresh(&mut self) {
        if self.drag.is_some() {
            return;
        }
        // drugi dock kończy się razem z głównym albo po odłączeniu monitora
        if let Some((n, main)) = self.second {
            match monitors().get(n) {
                Some(m) if unsafe { IsWindow(Some(main)) }.as_bool() => self.monitor = *m,
                _ => return unsafe { PostQuitMessage(0) },
            }
        } else {
            self.monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
        }
        let old = self.stamp;
        self.load();
        self.ticks = self.ticks.wrapping_add(1);
        self.other_monitors();
        let mut dirty = old != self.stamp;
        if self.second.is_some() {
            // paskiem Windows rządzi główny dock
            let shown = self.cfg.chowaj_pasek && !taskbar::left_hidden();
            dirty |= shown != self.show_bar;
            self.show_bar = shown;
        }
        if self.bar_left > 0 {
            self.bar_left = if taskbar::in_use() { 6 } else { self.bar_left - 1 };
            if self.bar_left == 0 {
                self.show_bar = false;
                dirty = true;
            }
        }
        if self.cfg.chowaj_pasek && !self.show_bar && !self.snapshot && self.second.is_none() {
            taskbar::hide(self.cfg.dodatki.drugi_monitor);
        } else if !self.snapshot && self.second.is_none() {
            taskbar::restore();
        }
        if self.cfg.dodatki.kosz && self.ticks % 10 == 1 {
            let full = apps::bin_count() > 0;
            if full != self.bin_full {
                self.bin_full = full;
                self.icons.remove(apps::BIN);
                self.arrange();
                dirty = true;
            }
        }
        if self.screen() != self.area {
            self.arrange();
            dirty = true;
        }
        let windows = apps::windows(&self.windows);
        let ids = |v: &[Win]| v.iter().map(|w| (w.hwnd, w.app.clone())).collect::<Vec<_>>();
        if ids(&windows) != ids(&self.windows) {
            self.windows = windows;
            self.arrange();
            dirty = true;
        } else {
            self.windows = windows;
        }
        // bez widżetów nic nie jest odczytywane
        let used = !self.widgets.is_empty() || !self.cfg.pulpit.is_empty();
        if used {
            self.sys.update();
        }
        if used && self.sys.last != self.widget_tick {
            self.widget_tick = self.sys.last;
            self.read_live();
            if widgets::stamp(&self.widget_ids()) != self.widget_stamp {
                self.load_widgets();
                self.arrange();
                dirty = true;
            }
            let widths: Vec<f32> = self.widgets.iter().map(|w| w.w).collect();
            let top_widgets = self.at_top();
            for w in &mut self.widgets {
                dirty |= w.update(&self.sys) && !top_widgets;
                w.measure(&self.canvas, &self.sys, self.scale);
            }
            if self.widgets.iter().zip(widths).any(|(w, old)| (w.w - old).abs() > 0.5) {
                self.arrange();
            }
        }
        let (active, now) = (unsafe { GetForegroundWindow() }, clock());
        dirty |= active.0 as isize != self.active || now != self.clock;
        self.active = active.0 as isize;
        self.clock = now;
        let hide = !self.test && fullscreen(active, self.monitor);
        if hide != self.hidden {
            self.hidden = hide;
            unsafe { let _ = ShowWindow(self.hwnd, if hide { SW_HIDE } else { SW_SHOWNOACTIVATE }); }
            dirty = true;
            if hide {
                preview::close();
            }
        }
        self.remind();
        dirty |= self.automatic();
        // przy otwartych ustawieniach dock zostaje, żeby było widać zmiany
        self.covered = self.cfg.chowaj_dock && !self.snapshot && !panel::in_front() && self.windows.iter().any(|w| maximized(HWND(w.hwnd as _), self.monitor));
        if self.slide != self.slide_goal() {
            unsafe { SetTimer(Some(self.hwnd), ANIMATE, 15, None) };
        }
        if dirty && !self.hidden {
            self.paint();
        }
        self.extras(false);
    }

    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        if self.slide > 0.5 {
            return None;
        }
        let half = (self.cfg.wielkosc_ikon + self.cfg.odstep) * self.scale / 2.0;
        let (p, inside) = self.along(x, y);
        self.items.iter().position(|i| inside && (p - i.x).abs() < half)
    }

    /// (położenie wzdłuż docka, czy na docku razem z powiększoną ikoną)
    fn along(&self, x: i32, y: i32) -> (f32, bool) {
        // część wystająca poza ekran jest obcięta, więc okno zaczyna się dalej niż rysunek
        let x = x + if self.vertical() { 0 } else { (self.area.left - self.pos.x).max(0) };
        let (x, y) = (x as f32, y as f32);
        let grow = self.cfg.wielkosc_ikon * self.scale * (self.cfg.powiekszenie - 1.0);
        match self.edge() {
            Edge::Bottom => (x, y >= self.body.1 - grow),
            Edge::Left => (y, x <= self.body.2 + grow),
            Edge::Right => (y, x >= self.body.0 - grow),
        }
    }

    fn widget_at(&self, x: i32, y: i32) -> Option<(&widgets::Shown, f32)> {
        let (p, inside) = self.along(x, y);
        self.widgets.iter().filter(|_| inside && !self.at_top() && self.slide <= 0.5).find(|w| p >= w.x && p < w.x + self.length(w)).map(|w| (w, p - w.x))
    }

    /// Ruch z wciśniętym przyciskiem: ikona jedzie za kursorem, a sąsiednie ustępują jej miejsca.
    fn drag(&mut self, x: i32, y: i32) -> bool {
        let Some((i, from)) = self.press else { return false };
        let p = self.along(x, y).0;
        if self.drag.is_none() {
            let app = self.items.get(i).is_some_and(|i| i.kind.own());
            // inny układ na tym monitorze nie może nadpisać głównego
            if !app || self.raw.przypiete != self.cfg.przypiete || !self.cfg.dodatki.przeciaganie || (p - from).abs() < 7.0 * self.scale {
                return false;
            }
            self.set_hover(None);
            preview::close();
        }
        let mut i = self.drag.map_or(i, |d| d.0);
        let first = self.first();
        let n = first + self.items.iter().skip(first).take_while(|i| i.kind.own()).count();
        loop {
            let j = if i > first && p < self.items[i - 1].x { i - 1 } else if i + 1 < n && p > self.items[i + 1].x { i + 1 } else { break };
            // miejsca zostają, zamieniają się ikony
            let (a, b) = (self.items[i].x, self.items[j].x);
            self.items.swap(i, j);
            (self.items[i].x, self.items[j].x) = (a, b);
            i = j;
        }
        self.drag = Some((i, p));
        self.paint();
        true
    }

    /// Koniec przeciągania. Nieprzypięty program upuszczony między przypiętymi zostaje przypięty.
    fn drop(&mut self) -> Option<Vec<String>> {
        let (i, _) = self.drag.take()?;
        let pin = self.items[i + 1..].iter().any(|i| i.pinned);
        let list: Vec<String> = self.items.iter().enumerate().filter(|(n, it)| it.pinned || (*n == i && pin)).map(|(_, it)| it.launch.clone()).collect();
        let changed = list != self.cfg.przypiete;
        if changed {
            let c = Config { przypiete: list.clone(), ..self.raw.clone() };
            let _ = config::save(&c);
            self.set(c);
        }
        self.arrange();
        self.paint();
        changed.then_some(list)
    }

    /// Miniatury okien ikony pod kursorem
    fn show_preview(&mut self) {
        let Some(it) = self.hover.and_then(|i| self.items.get(i)) else { return };
        if !self.cfg.dodatki.podglad_okien || it.windows.is_empty() || self.menu || self.slide > 0.0 {
            preview::close();
            return;
        }
        let windows = it.windows.iter().map(|h| (*h, self.windows.iter().find(|w| w.hwnd == *h).map(|w| w.title.clone()).unwrap_or_default())).collect();
        let size = self.cfg.wielkosc_ikon * self.scale * self.cfg.powiekszenie;
        let ((x, y), gap) = (self.place(it.x, size), 10.0 * self.scale);
        let (x, y) = match self.edge() {
            Edge::Bottom => (it.x, y.min(self.body.1) - gap),
            Edge::Left => ((x + size).max(self.body.2) + gap, it.x),
            Edge::Right => (x.min(self.body.0) - gap, it.x),
        };
        preview::show(windows, POINT { x: self.pos.x + x as i32, y: self.pos.y + y as i32 }, self.edge(), self.shown_area(), &self.cfg, self.scale);
        self.paint();
    }

    /// Skrót klawiszowy: wysuwa zwinięty dock na dłużej albo chowa go z powrotem
    fn toggle(&mut self) {
        if self.peek {
            self.away = 3;
            self.watch();
        } else {
            self.peek();
            self.away = -20;
        }
    }

    fn set_hover(&mut self, h: Option<usize>) {
        if h != self.hover {
            self.hover = h;
            unsafe {
                SetTimer(Some(self.hwnd), ANIMATE, 15, None);
                if h.is_some() && self.cfg.dodatki.podglad_okien {
                    // przy otwartym podglądzie następna ikona pokazuje swój od razu
                    SetTimer(Some(self.hwnd), HOVER, if preview::shown() { 60 } else { 450 }, None);
                } else {
                    let _ = KillTimer(Some(self.hwnd), HOVER);
                }
            }
            self.paint();
        }
    }

    fn animate(&mut self) {
        let goal = self.slide_goal();
        self.slide += (goal - self.slide).clamp(-0.1, 0.1);
        if (goal - self.slide).abs() < 0.001 {
            self.slide = goal;
        }
        let mut moving = self.slide != goal;
        for (i, it) in self.items.iter_mut().enumerate() {
            let part = match self.hover.map(|h| h.abs_diff(i)) {
                Some(0) => 1.0,
                Some(n) if self.cfg.fala && n < 3 => WAVE[n],
                _ => 0.0,
            };
            let goal = 1.0 + (self.cfg.powiekszenie - 1.0) * part;
            if (goal - it.zoom).abs() > 0.004 {
                it.zoom += (goal - it.zoom) * 0.3;
                moving = true;
            } else {
                it.zoom = goal;
            }
        }
        if !moving {
            unsafe { let _ = KillTimer(Some(self.hwnd), ANIMATE); }
        }
        self.paint();
    }
}

fn work_area() -> RECT {
    let mut a = RECT::default();
    unsafe { let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut a as *mut _ as _), Default::default()); }
    a
}

/// Cały monitor, razem z paskami
fn whole(m: HMONITOR) -> RECT {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { let _ = GetMonitorInfoW(m, &mut i); }
    i.rcMonitor
}

/// Prosi drugi dock o zamknięcie, żeby oddał miejsce zajęte przez górny pasek
fn stop(c: &mut std::process::Child) {
    unsafe {
        let mut last = None;
        while let Ok(h) = FindWindowExW(None, last, w!("DockMonitor"), None) {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == c.id() {
                let _ = PostMessageW(Some(h), QUIT, WPARAM(0), LPARAM(0));
                return;
            }
            last = Some(h);
        }
    }
    let _ = c.kill();
}

/// Monitory poza głównym, od lewej
fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, r: *mut RECT, l: LPARAM) -> windows::core::BOOL {
        (*(l.0 as *mut Vec<(i32, i32, HMONITOR)>)).push(((*r).left, (*r).top, m));
        true.into()
    }
    let mut v: Vec<(i32, i32, HMONITOR)> = vec![];
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut v as *mut _ as isize)); }
    v.sort_by_key(|m| (m.0, m.1));
    v.into_iter().filter(|m| (m.0, m.1) != (0, 0)).map(|m| m.2).collect()
}

/// Zmaksymalizowane okno na tym monitorze
fn maximized(h: HWND, m: HMONITOR) -> bool {
    unsafe { IsZoomed(h).as_bool() && !IsIconic(h).as_bool() && MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) == m }
}

/// Gra lub film na pełnym ekranie tego monitora.
fn fullscreen(h: HWND, on: HMONITOR) -> bool {
    unsafe {
        let mut class = [0u16; 64];
        GetClassNameW(h, &mut class);
        if h.is_invalid() || ["Progman", "WorkerW", "Shell_TrayWnd", "XamlExplorerHostIslandWindow"].contains(&apps::wide(&class).as_str()) {
            return false;
        }
        // bez paska Windows zwykłe zmaksymalizowane okno też zajmuje cały ekran, ale ma ramkę; gry i filmy jej nie mają
        if IsZoomed(h).as_bool() && GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0 {
            return false;
        }
        let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut r = RECT::default();
        let _ = GetMonitorInfoW(m, &mut i);
        let _ = GetWindowRect(h, &mut r);
        let s = i.rcMonitor;
        m == on && r.left <= s.left && r.top <= s.top && r.right >= s.right && r.bottom >= s.bottom
    }
}

fn open(target: &str) {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(target), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
}

/// Klik: uruchom, pokaż, zminimalizuj aktywne albo przejdź do kolejnego okna programu.
fn click(windows: &[isize], launch: &str) {
    let active = unsafe { GetForegroundWindow() }.0 as isize;
    let h = |i: isize| HWND(i as _);
    match windows.iter().position(|w| *w == active) {
        _ if windows.is_empty() => open(launch),
        Some(_) if windows.len() == 1 => unsafe { let _ = ShowWindowAsync(h(active), SW_MINIMIZE); },
        p => activate(windows[p.map_or(0, |i| (i + 1) % windows.len())]),
    }
}

pub fn activate(w: isize) {
    let h = HWND(w as _);
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
}

/// Menu przy kursorze; zwraca numer wybranej pozycji. Zwinięty dock czeka z chowaniem, aż się zamknie.
fn popup(hwnd: HWND, items: &[(String, bool)]) -> usize {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return 0 };
        for (i, (t, on)) in items.iter().enumerate() {
            let _ = if t.is_empty() { AppendMenuW(m, MF_SEPARATOR, 0, None) } else { AppendMenuW(m, if *on { MF_STRING } else { MF_GRAYED }, i + 1, &HSTRING::from(t.replace('&', "&&"))) };
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        with(|d| d.menu = true);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None);
        with(|d| d.menu = false);
        let _ = DestroyMenu(m);
        cmd.0 as usize
    }
}

/// Lista najnowszych plików folderu
fn folder_menu(hwnd: HWND, path: &str) {
    let files = apps::listing(path, 25);
    let mut v: Vec<_> = files.iter().map(|f| (if f.0.chars().count() > 60 { f.0.chars().take(59).chain(['…']).collect() } else { f.0.clone() }, true)).collect();
    if v.is_empty() {
        v.push((tr("Folder jest pusty").into(), false));
    }
    let last = v.len() + 2;
    v.extend([(String::new(), false), (tr("Otwórz folder").into(), true)]);
    match popup(hwnd, &v) {
        n if n == last => open(path),
        n if n > 0 => open(&files[n - 1].1),
        _ => {}
    }
}

fn bin_menu(hwnd: HWND) {
    let n = apps::bin_count();
    match popup(hwnd, &[(tr("Otwórz kosz").into(), true), (lang::message(&if n > 0 { format!("Opróżnij kosz ({n})") } else { "Kosz jest pusty".into() }), n > 0)]) {
        1 => open("shell:RecycleBinFolder"),
        // o potwierdzenie pyta sam Windows
        2 => unsafe {
            let _ = SHEmptyRecycleBinW(Some(hwnd), None, 0);
            with(|d| d.ticks = 0);
        },
        _ => {}
    }
}

/// Menu pod logo Windows, jak w menu Start: (ikona, nazwa, polecenie dla `tools::power`)
const POWER: [(&str, &str, usize); 4] = [("\u{E72E}", "Zablokuj", 0), ("\u{E708}", "Uśpij", 1), ("\u{E7E8}", "Zamknij", 3), ("\u{E72C}", "Uruchom ponownie", 2)];

/// Wiersz menu z ikoną
struct Row {
    glyph: &'static str,
    /// program, którego ikonę pokazać zamiast symbolu
    icon: String,
    name: String,
    /// kropka: program ma otwarte okno
    open: bool,
}
impl Row {
    fn new(glyph: &'static str, name: &str) -> Self {
        Self { glyph, icon: String::new(), name: lang::message(name), open: false }
    }
}
thread_local!(static ROWS: RefCell<Vec<Row>> = const { RefCell::new(vec![]) });

/// Menu otwarte nad ikoną docka. Zwraca numer wiersza od 0.
fn icon_menu(hwnd: HWND, item: usize, rows: Vec<Row>) -> Option<usize> {
    let (x, y, edge, back) = with(|d| {
        let size = d.cfg.wielkosc_ikon * d.scale * d.cfg.powiekszenie;
        let p = d.items.get(item)?.x;
        let ((ix, iy), gap) = (d.place(p, size), 8.0 * d.scale);
        let (x, y) = match d.edge() {
            Edge::Bottom => (p, iy.min(d.body.1) - gap),
            Edge::Left => ((ix + size).max(d.body.2) + gap, p),
            Edge::Right => (ix.min(d.body.0) - gap, p),
        };
        d.menu = true;
        d.set_hover(None);
        Some((d.pos.x + x as i32, d.pos.y + y as i32, d.edge(), color(&d.cfg.tlo, 255)))
    })??;
    let n = rows.len();
    ROWS.with(|r| *r.borrow_mut() = rows);
    unsafe {
        let brush = CreateSolidBrush(tools::bgr(back));
        let mut cmd = 0;
        if let Ok(m) = CreatePopupMenu() {
            // wiersze rysuje `menu_row`
            let _ = SetMenuInfo(m, &MENUINFO { cbSize: size_of::<MENUINFO>() as u32, fMask: MIM_BACKGROUND | MIM_STYLE, dwStyle: MNS_NOCHECK, hbrBack: brush, ..Default::default() });
            for i in 0..n {
                let _ = AppendMenuW(m, MF_OWNERDRAW, i + 1, PCWSTR(i as _));
            }
            let _ = SetForegroundWindow(hwnd);
            let at = match edge { Edge::Bottom => TPM_CENTERALIGN | TPM_BOTTOMALIGN, Edge::Left => TPM_LEFTALIGN | TPM_VCENTERALIGN, Edge::Right => TPM_RIGHTALIGN | TPM_VCENTERALIGN };
            cmd = TrackPopupMenu(m, TPM_RETURNCMD | at, x, y, None, hwnd, None).0 as usize;
            let _ = DestroyMenu(m);
        }
        let _ = DeleteObject(brush.into());
        with(|d| d.menu = false);
        cmd.checked_sub(1)
    }
}

fn menu_row(r: &DRAWITEMSTRUCT) {
    ROWS.with(|rows| {
        let rows = rows.borrow();
        let Some(row) = rows.get(r.itemData) else { return };
        let (w, h) = (r.rcItem.right - r.rcItem.left, r.rcItem.bottom - r.rcItem.top);
        let (c, wf, hf) = (Canvas::new(w, h), w as f32, h as f32);
        let drawn = with(|d| {
            let (cfg, s) = (&d.cfg, d.scale);
            c.fill(-9.0, -9.0, wf + 18.0, hf + 18.0, 0.0, color(&cfg.tlo, 255));
            if r.itemState.0 & ODS_SELECTED.0 != 0 {
                c.fill(4.0 * s, 2.0 * s, wf - 8.0 * s, hf - 4.0 * s, 6.0 * s, color(&cfg.tekst, 34));
            }
            match d.icons.get(&row.icon) {
                Some(Some(i)) => c.image(i, 14.0 * s, (hf - 24.0 * s) / 2.0, 24.0 * s),
                _ => c.glyph(row.glyph, 12.0 * s, 0.0, 26.0 * s, hf, 16.0 * s, color(&cfg.tekst, 255)),
            }
            c.label(&row.name, 50.0 * s, 0.0, wf - 70.0 * s, hf, 14.0 * s, false, color(&cfg.tekst, 255));
            if row.open {
                c.fill(wf - 18.0 * s, hf / 2.0 - 3.0 * s, 6.0 * s, 6.0 * s, 3.0 * s, color(&cfg.akcent, 255));
            }
        });
        if drawn.is_none() {
            return;
        }
        unsafe {
            let mut old = POINT::default();
            let _ = OffsetViewportOrgEx(r.hDC, r.rcItem.left, r.rcItem.top, Some(&mut old));
            c.blit(r.hDC);
            let _ = SetViewportOrgEx(r.hDC, old.x, old.y, None);
        }
    });
}

/// Tak jak w Windows działa bez dodatkowego pytania
fn power_menu(hwnd: HWND, item: usize) {
    if let Some(i) = icon_menu(hwnd, item, POWER.iter().map(|p| Row::new(p.0, p.1)).collect()) {
        if with(|d| d.test) == Some(false) {
            tools::power(POWER[i].2);
        }
    }
}

fn group_menu(hwnd: HWND, item: usize) {
    let Some(Some(parts)) = with(|d| d.items.get(item).map(|i| i.parts.clone())) else { return };
    let rows = parts.iter().map(|p| Row { glyph: "\u{ECAA}", icon: p.1.clone(), name: p.0.clone(), open: !p.2.is_empty() }).collect();
    if let Some((_, launch, windows)) = icon_menu(hwnd, item, rows).and_then(|i| parts.get(i)) {
        click(windows, launch);
    }
}

const MINUTES: [u64; 6] = [5, 10, 15, 25, 45, 60];

fn timer_menu(hwnd: HWND, item: usize) {
    let running = auto::timer().is_some_and(|t| t.0 > auto::now());
    let mut rows: Vec<Row> = if running { vec![Row::new("\u{E71A}", "Zatrzymaj"), Row::new("\u{E710}", "Dodaj 5 min")] } else { vec![] };
    if !running {
        rows.extend(MINUTES.iter().map(|m| Row::new("\u{E916}", &format!("{m} min"))));
    }
    match icon_menu(hwnd, item, rows) {
        Some(0) if running => auto::stop_timer(),
        Some(_) if running => auto::change_timer(5),
        Some(i) => auto::start_timer(MINUTES[i] * 60),
        None => return,
    }
    with(|d| d.refresh());
}

fn windows_menu(hwnd: HWND, item: usize) {
    match icon_menu(hwnd, item, vec![Row::new("\u{F0E2}", "Rozstaw okna"), Row::new("\u{E74E}", "Zapamiętaj ten układ")]) {
        Some(i) => layout(i == 1),
        None => {}
    }
}

/// Zapamiętuje układ okien albo go odtwarza; prowadzi to główny dock
fn layout(save: bool) {
    if let Some(main) = main_dock() {
        unsafe { let _ = PostMessageW(Some(main), LAYOUT, WPARAM(save as usize), LPARAM(0)); }
        return;
    }
    let Some((c, s, test, old)) = with(|d| (d.cfg.clone(), d.scale, d.test, d.windows.clone())) else { return };
    let windows = apps::windows(&old);
    let say = |t: &str| notice::show(&lang::message(t), "", &c.akcent, &c, s, 3500, test);
    if save {
        return match places::save(&c.profil, &windows) {
            Ok(n) => say(&format!("Zapamiętano układ, okna: {n}")),
            Err(e) => say(&e),
        };
    }
    let list = places::load(&c.profil);
    if list.is_empty() {
        return say("Najpierw ustaw okna i zapamiętaj ich układ");
    }
    let (job, run) = places::plan(list, &windows);
    let pins = with(|d| { d.placing = Some(job); d.pins.clone() }).unwrap_or_default();
    for app in run {
        // skrót z docka przetrwa aktualizację programu, a ścieżka do pliku nie zawsze
        let pin = pins.iter().flat_map(|p| if p.parts.is_empty() { std::slice::from_ref(p) } else { &p.parts[..] }).find(|p| same_app(&app, &p.target));
        match pin {
            Some(p) => open(&p.launch),
            None if app.starts_with("shell:") || std::path::Path::new(&app).exists() => open(&app),
            None => {}
        }
    }
}

/// Gra albo pora dnia: włącza ustawiony profil, a potem oddaje poprzedni
fn auto_profile() {
    let Some((want, mut raw)) = with(|d| (d.wanted.clone().flatten(), d.raw.clone())) else { return };
    let e = raw.dodatki.clone();
    match want {
        Some(p) if raw.profil != p => {
            if !profiles::list().contains(&p) {
                return;
            }
            if e.profil_przed.is_empty() {
                // układ bez profilu też musi mieć dokąd wrócić
                if raw.profil.is_empty() {
                    match profiles::create(tr("Zwykły"), &raw) {
                        Ok(c) => raw = c,
                        Err(_) => return,
                    }
                }
                raw.dodatki.profil_przed = raw.profil.clone();
            }
            with(|d| d.raw = raw);
            switch_profile(&p);
        }
        None if !e.profil_przed.is_empty() => {
            let auto = raw.profil == e.profil_gry || raw.profil == e.profil_godziny;
            raw.dodatki.profil_przed.clear();
            with(|d| d.raw = raw.clone());
            // profil zmieniony w międzyczasie ręcznie zostaje
            if auto && raw.profil != e.profil_przed {
                switch_profile(&e.profil_przed);
            } else {
                let _ = config::save(&raw);
                panel::changed(raw);
            }
        }
        _ => {}
    }
}

fn main_dock() -> Option<HWND> {
    with(|d| d.second).flatten().map(|s| s.1)
}

fn quit() {
    unsafe {
        match main_dock() {
            Some(main) => { let _ = PostMessageW(Some(main), QUIT, WPARAM(0), LPARAM(0)); }
            None => PostQuitMessage(0),
        }
    }
}

fn toggle_bar(seconds: u8) {
    match main_dock() {
        Some(main) => unsafe { let _ = PostMessageW(Some(main), BAR, WPARAM(seconds as usize), LPARAM(0)); },
        None => { with(|d| { d.show_bar = !d.show_bar; d.bar_left = if d.show_bar { seconds } else { 0 }; d.refresh() }); }
    }
}

/// Ustawienia prowadzi główny dock; drugi tylko go o to prosi.
fn settings() {
    match with(|d| d.second) {
        Some(Some((_, main))) => unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = PostMessageW(Some(main), WM_APP, WPARAM(0), LPARAM(0));
        },
        _ => panel::open(),
    }
}

fn switch_profile(name: &str) {
    if let Some(main) = main_dock() {
        if let Some(i) = profiles::list().iter().position(|n| n == name) {
            unsafe { let _ = PostMessageW(Some(main), PROFILE, WPARAM(i), LPARAM(0)); }
        }
        return;
    }
    let Some((c, s, test)) = with(|d| (d.raw.clone(), d.scale, d.test)) else { return };
    let r = profiles::switch(name, &c).and_then(|n| config::save(&n).map(|_| n).map_err(|e| format!("Nie udało się zapisać: {e}")));
    match r {
        Ok(n) => {
            with(|d| d.preview(n.clone(), true));
            panel::changed(n);
            let look = with(|d| d.cfg.clone()).unwrap_or(c);
            notice::show(&lang::message(&format!("Profil: {name}")), "", &look.akcent, &look, s, 2500, test);
            if look.dodatki.uklad_z_profilem && !places::load(name).is_empty() {
                layout(false);
            }
        }
        Err(e) => notice::show(&lang::message(&e), "", &c.akcent, &c, s, 6000, test),
    }
}

fn menu(hwnd: HWND, item: Option<(Vec<isize>, String)>, error: Option<String>, bar: Option<bool>) {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        if let Some(e) = error {
            let _ = AppendMenuW(m, MF_GRAYED, 0, &lang::wide(&format!("Błąd w dock.toml: {}", e.lines().next().unwrap_or(""))));
        }
        if let Some((w, _)) = &item {
            let group = apps::members(&item.as_ref().map_or("", |i| &i.1)).is_some();
            let _ = if group { AppendMenuW(m, MF_STRING, MENU_SPLIT, &lang::wide("Rozdziel grupę")) } else { AppendMenuW(m, MF_STRING, MENU_NEW, &lang::wide("Otwórz nowe okno")) };
            if !w.is_empty() {
                let _ = AppendMenuW(m, MF_STRING, MENU_CLOSE, &if w.len() > 1 { lang::wide("Zamknij wszystkie okna") } else { lang::wide("Zamknij okno") });
            }
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        }
        if let Some(shown) = bar {
            let _ = AppendMenuW(m, MF_STRING, MENU_BAR, &if shown { lang::wide("Schowaj pasek Windows") } else { lang::wide("Pokaż pasek Windows") });
        }
        let names = profiles::list();
        let now = with(|d| d.cfg.profil.clone()).unwrap_or_default();
        if names.len() > 1 {
            if let Ok(sub) = CreatePopupMenu() {
                for (i, n) in names.iter().enumerate() {
                    let _ = AppendMenuW(sub, if *n == now { MF_STRING | MF_CHECKED } else { MF_STRING }, MENU_PROFILE + i, &HSTRING::from(n.replace('&', "&&")));
                }
                let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, &lang::wide("Profil"));
            }
        }
        let _ = AppendMenuW(m, MF_STRING, MENU_EDIT, &lang::wide("Ustawienia"));
        let _ = AppendMenuW(m, MF_STRING, MENU_QUIT, &lang::wide("Zakończ Docko"));
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(hwnd);
        with(|d| d.menu = true);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None);
        with(|d| d.menu = false);
        let _ = DestroyMenu(m);
        match (cmd.0 as usize, item) {
            (MENU_NEW, Some((_, l))) => open(&l),
            (MENU_CLOSE, Some((w, _))) => w.iter().for_each(|w| { let _ = PostMessageW(Some(HWND(*w as _)), WM_CLOSE, WPARAM(0), LPARAM(0)); }),
            (MENU_SPLIT, Some((_, l))) => split_group(&l),
            (MENU_EDIT, _) => settings(),
            (n, _) if n >= MENU_PROFILE => switch_profile(&names[n - MENU_PROFILE]),
            (MENU_BAR, _) => toggle_bar(0),
            (MENU_QUIT, _) => quit(),
            _ => {}
        }
    }
}

/// Programy z grupy wracają na dock w jej miejscu
fn split(list: &[String], group: &str) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for p in list {
        let parts: Vec<String> = if p == group { apps::members(p).map_or(vec![], |g| g.1.into_iter().map(String::from).collect()) } else { vec![p.clone()] };
        for p in parts {
            if !v.contains(&p) {
                v.push(p);
            }
        }
    }
    v
}

fn split_group(group: &str) {
    let list = with(|d| {
        let c = Config { przypiete: split(&d.raw.przypiete, group), ..d.raw.clone() };
        let _ = config::save(&c);
        let list = c.przypiete.clone();
        // drugi dock wczyta zmianę z pliku
        if d.second.is_none() {
            d.preview(c, true);
        }
        list
    });
    if let Some(l) = list {
        panel::pins_moved(l);
    }
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    with(|d| d.refresh());
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
    match msg {
        WM_TIMER if wp.0 == REFRESH => { with(|d| d.refresh()); }
        WM_TIMER if wp.0 == HOVER => {
            let _ = KillTimer(Some(hwnd), HOVER);
            with(|d| d.show_preview());
        }
        WM_HOTKEY if wp.0 == 1 => { with(|d| d.toggle()); }
        WM_HOTKEY => {
            if let Some((c, s, t)) = with(|d| (d.cfg.clone(), d.scale, d.test)) {
                tools::run(wp.0 - 2, &c, s, t);
            }
        }
        WM_TIMER if wp.0 == zones::TIMER => {
            if let Some(c) = with(|d| d.cfg.clone()) {
                zones::tick(&c);
            }
        }
        BAR => toggle_bar(wp.0 as u8),
        AUTO => auto_profile(),
        LAYOUT => layout(wp.0 == 1),
        NEWS => panel::news(),
        WM_CLIPBOARDUPDATE => clip::changed(),
        PROFILE => {
            if let Some(n) = profiles::list().get(wp.0) {
                switch_profile(n);
            }
        }
        WM_TIMER if wp.0 == PEEK => { with(|d| d.watch()); }
        WM_TIMER if wp.0 == ANIMATE => { with(|d| d.animate()); }
        WM_MOUSEMOVE => {
            with(|d| {
                d.peek();
                if !d.drag(x, y) {
                    let h = d.hit(x, y);
                    d.set_hover(h)
                }
            });
            let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 });
        }
        // w teście kursora nie ma nad dockiem, więc odejście zgłasza tylko sam test
        WM_MOUSELEAVE => { with(|d| if !d.test || wp.0 == 1 { d.set_hover(None) }); }
        WM_LBUTTONDOWN => {
            if with(|d| { d.press = d.hit(x, y).map(|i| (i, d.along(x, y).0)); d.press.is_some() }) == Some(true) {
                SetCapture(hwnd);
            }
        }
        WM_CAPTURECHANGED => {
            // przeciąganie przerwane, np. przez Alt+Tab: kolejność wraca
            with(|d| {
                d.press = None;
                if d.drag.take().is_some() {
                    d.arrange();
                    d.paint();
                }
            });
        }
        WM_MOUSEWHEEL => {
            let mut p = POINT { x, y };
            let _ = ScreenToClient(hwnd, &mut p);
            if matches!(with(|d| d.widget_at(p.x, p.y).and_then(|w| w.0.live)), Some(Some(Live::Volume | Live::Music))) {
                live::change_volume((wp.0 >> 16) as i16 as i32 / 120);
                with(|d| d.refresh_live());
            } else if with(|d| d.hit(p.x, p.y).is_some_and(|i| d.items[i].kind == Kind::Timer)) == Some(true) {
                auto::change_timer((wp.0 >> 16) as i16 as i64 / 120);
                with(|d| d.refresh());
            }
        }
        // działania poza `with`, bo same mogą wywołać kolejne komunikaty
        WM_LBUTTONUP | WM_MBUTTONUP => {
            let dropped = with(|d| (d.drag.is_some(), d.drop()));
            let _ = ReleaseCapture();
            if let Some((true, list)) = dropped {
                if let Some(l) = list {
                    panel::pins_moved(l);
                }
                return LRESULT(0);
            }
            preview::close();
            if let Some((k, w, l, list)) = with(|d| d.hit(x, y).map(|i| (d.items[i].kind, d.items[i].windows.clone(), d.items[i].launch.clone(), d.cfg.dodatki.lista_folderu))).flatten() {
                match k {
                    Kind::Folder if list && msg == WM_LBUTTONUP => folder_menu(hwnd, &l),
                    Kind::Bin => open("shell:RecycleBinFolder"),
                    Kind::Tray => toggle_bar(6),
                    Kind::Docko => settings(),
                    Kind::Windows if places::load(&with(|d| d.cfg.profil.clone()).unwrap_or_default()).is_empty() => if let Some(Some(i)) = with(|d| d.hit(x, y)) { windows_menu(hwnd, i) },
                    Kind::Windows => layout(false),
                    Kind::Start | Kind::Group | Kind::Timer => {
                        if let Some(Some(i)) = with(|d| d.hit(x, y)) {
                            match k { Kind::Start => power_menu(hwnd, i), Kind::Group => group_menu(hwnd, i), _ => timer_menu(hwnd, i) }
                        }
                    }
                    _ if msg == WM_MBUTTONUP => open(&l),
                    _ => click(&w, &l),
                }
            } else if let Some((k, link, next)) = with(|d| d.widget_at(x, y).map(|(w, p)| (w.live, w.widget.klik.clone(), !d.vertical() && p > w.w - widgets::NEXT * d.scale))).flatten() {
                match k {
                    Some(k) => {
                        live::click(k, next);
                        with(|d| d.refresh_live());
                    }
                    None if widgets::safe_link(&link) => open(&link),
                    None => {}
                }
            }
        }
        WM_RBUTTONUP if with(|d| d.hit(x, y).is_some_and(|i| d.items[i].kind == Kind::Bin)) == Some(true) => bin_menu(hwnd),
        WM_RBUTTONUP if with(|d| d.hit(x, y).is_some_and(|i| matches!(d.items[i].kind, Kind::Timer | Kind::Windows))) == Some(true) => {
            if let Some(Some((i, k))) = with(|d| d.hit(x, y).map(|i| (i, d.items[i].kind))) {
                if k == Kind::Timer { timer_menu(hwnd, i) } else { windows_menu(hwnd, i) }
            }
        }
        WM_RBUTTONUP if with(|d| d.hit(x, y).is_some_and(|i| d.items[i].kind == Kind::Start)) == Some(true) => if with(|d| d.test) == Some(false) { topbar::keys(&[VK_LWIN]) },
        WM_MEASUREITEM => {
            let (m, s) = (&mut *(lp.0 as *mut MEASUREITEMSTRUCT), with(|d| d.scale).unwrap_or(1.0));
            (m.itemWidth, m.itemHeight) = ((220.0 * s) as u32, (38.0 * s) as u32);
            return LRESULT(1);
        }
        WM_DRAWITEM => {
            menu_row(&*(lp.0 as *const DRAWITEMSTRUCT));
            return LRESULT(1);
        }
        WM_RBUTTONUP => {
            preview::close();
            if let Some((i, e, b)) = with(|d| (d.hit(x, y).filter(|i| !matches!(d.items[*i].kind, Kind::Tray | Kind::Docko)).map(|i| (d.items[i].windows.clone(), d.items[i].launch.clone())), d.error.clone(), d.cfg.chowaj_pasek.then_some(d.show_bar))) {
                menu(hwnd, i, e, b);
            }
        }
        // drugie uruchomienie programu otwiera ustawienia
        WM_APP => settings(),
        QUIT => PostQuitMessage(0),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => { with(|d| { d.scale = scale(d.monitor); let c = d.raw.clone(); d.set(c); d.icons.clear(); d.arrange(); d.paint(); d.extras(false) }); }
        // wylogowanie lub zamknięcie systemu
        WM_ENDSESSION if wp.0 != 0 && with(|d| d.second.is_none()) == Some(true) => {
            topbar::close();
            taskbar::restore()
        }
        WM_DESTROY => PostQuitMessage(0),
        // program mruga na pasku zadań, czyli woła użytkownika
        _ if msg == shell_message() => {
            if wp.0 as u32 & 0xffff == HSHELL_FLASH {
                with(|d| if d.active != lp.0 && !d.calls.contains(&lp.0) { d.calls.push(lp.0) });
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

const HSHELL_FLASH: u32 = 0x8006;
fn shell_message() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) })
}

fn scale(m: HMONITOR) -> f32 {
    unsafe {
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        x as f32 / 96.0
    }
}

fn main() -> windows::core::Result<()> {
    unsafe {
        let args: Vec<String> = std::env::args().collect();
        if args.get(1).is_some_and(|a| a == "--straznik") {
            taskbar::run_guard(args.get(2).and_then(|p| p.parse().ok()).unwrap_or(0));
            return Ok(());
        }
        if args.get(1).is_some_and(|a| a == "--kalendarze") {
            lang::init();
            fetch::run(args.len() > 2);
            return Ok(());
        }
        if args.get(1).is_some_and(|a| a == "--pogoda") {
            lang::init();
            live::run_weather(args.get(2).map_or("", |a| a));
            return Ok(());
        }
        if args.get(1).is_some_and(|a| a == "--aktualizacja") {
            lang::init();
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            update::run(args.iter().any(|a| a == "teraz"), args.iter().any(|a| a == "--zgoda"));
            return Ok(());
        }
        let exe = std::env::current_exe().map(|e| e.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()).unwrap_or_default();
        let (install, remove) = (exe.contains("setup") || exe.contains("instalator") || args.iter().any(|a| a == "--instaluj"), args.iter().any(|a| a == "--odinstaluj"));
        if install || remove {
            lang::init();
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let quiet = args.iter().any(|a| a == "--cicho");
            let to = args.iter().position(|a| a == "--do").and_then(|i| args.get(i + 1));
            setup::failed(if remove { setup::uninstall(quiet) } else { setup::install(to.map(|s| s.as_str()), quiet) });
            return Ok(());
        }
        // drugi dock: --monitor numer okno_głównego
        let second = args.iter().position(|a| a == "--monitor").and_then(|i| Some((args.get(i + 1)?.parse::<usize>().ok()?, HWND(args.get(i + 2)?.parse::<isize>().ok()? as _))));
        let test = args.iter().any(|a| a == "--test" || a.starts_with("--zrzut"));
        if args.get(1).is_some_and(|a| a == "--narzedzie") {
            lang::init();
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            draw::init();
            tools::main(args.get(2).map_or("", |a| a), test);
            return Ok(());
        }
        let _m = CreateMutexW(None, false, if test { w!("dock-prototyp-test") } else { w!("dock-prototyp") })?;
        if second.is_none() && GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(h) = FindWindowW(w!("DockPrototyp"), None) {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = PostMessageW(Some(h), WM_APP, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        draw::init();
        let module = GetModuleHandleW(None)?;
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module.into(), lpszClassName: if second.is_some() { w!("DockMonitor") } else { w!("DockPrototyp") }, hCursor: LoadCursorW(None, IDC_HAND)?, ..Default::default() };
        RegisterClassW(&class);
        panel::register(module.into());
        topbar::register(module.into());
        desktop::register(module.into());
        preview::register(module.into());
        notice::register(module.into());
        clip::register(module.into());
        let primary = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let monitor = second.and_then(|(n, _)| monitors().get(n).copied()).unwrap_or(primary);
        let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class.lpszClassName, w!("Docko"), WS_POPUP, 0, 0, 1, 1, None, None, Some(module.into()), None)?;
        let mut d = Dock {
            hwnd, raw: Config::default(), cfg: Config::default(), error: None, stamp: None, pins: vec![], windows: vec![], items: vec![], icons: HashMap::new(), canvas: Canvas::new(1, 1),
            pos: POINT::default(), body: (0.0, 0.0, 1.0, 1.0), clock_w: 0.0, widgets: vec![], widget_stamp: vec![], sys: Default::default(), widget_tick: 0, scale: scale(monitor), hover: None, active: 0, clock: clock(), hidden: false, covered: false, peek: false, away: 0, slide: 0.0, menu: false,
            second, children: vec![], monitor, press: None, drag: None, bin_full: false, ticks: 0, bar_left: 0,
            test, show_bar: false, reserve: !test || args.iter().any(|a| a == "--rezerwuj"), icon_px: 0, drawn: Default::default(), dragging: false, snapshot: args.get(1).is_some_and(|a| a.starts_with("--zrzut")), area: RECT::default(), busy: [false; config::KEYS],
            fresh: false, calls: vec![], badges: vec![], timer: None, game: None, wanted: None, placing: None,
        };
        if !d.snapshot && d.second.is_none() && taskbar::left_hidden() {
            taskbar::guard();
        }
        d.refresh();
        d.paint();
        // --zrzut plik.png: zapisuje obraz samego docka i kończy (do sprawdzania wyglądu)
        if args.get(1).is_some_and(|a| a == "--zrzut") {
            d.hover = args.get(3).and_then(|n| n.parse().ok());
            for _ in 0..40 {
                d.animate();
            }
            d.paint();
            d.canvas.save_png(&args[2]);
            topbar::snapshot(&args[2]);
            desktop::snapshot(&args[2]);
            return Ok(());
        }
        let fresh = d.fresh && d.second.is_none() && !d.snapshot;
        DOCK.with(|c| *c.borrow_mut() = Some(d));
        if args.get(1).is_some_and(|a| a == "--zrzut-panel") {
            panel::open();
            panel::snapshot(&args[2]);
            return Ok(());
        }
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = RegisterShellHookWindow(hwnd);
        if fresh {
            panel::welcome();
        }
        SetTimer(Some(hwnd), REFRESH, 1000, None);
        let hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if panel::field_key(&m) {
                continue;
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        let _ = UnhookWinEvent(hook);
        preview::close();
        tools::release();
        topbar::close();
        if second.is_none() {
            with(|d| d.children.iter_mut().for_each(|c| stop(&mut c.1)));
            desktop::close();
            taskbar::restore();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Prawdziwe, ale niewidoczne okna (warstwowe bez ustawionej treści) na głównym ekranie.
    unsafe fn window(style: WINDOW_STYLE) -> HWND {
        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        CreateWindowExW(ex, w!("Static"), w!("dock test"), style | WS_VISIBLE, 0, 0, w, h, None, None, None, None).unwrap()
    }

    #[test]
    fn only_borderless_windows_are_full_screen() {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            // zwykły program, program z własnym paskiem tytułu, gra, gra zmaksymalizowana bez ramki
            for (style, full) in [(WS_OVERLAPPEDWINDOW | WS_MAXIMIZE, false), (WS_POPUP | WS_THICKFRAME | WS_MAXIMIZE, false), (WS_POPUP, true), (WS_POPUP | WS_MAXIMIZE, true)] {
                let h = window(style);
                let mut r = RECT::default();
                let _ = GetWindowRect(h, &mut r);
                println!("{:#x}: zmaksymalizowane {}, {r:?}", style.0, IsZoomed(h).as_bool());
                let main = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
                let got = fullscreen(h, main);
                assert_eq!(maximized(h, main), style.0 & WS_MAXIMIZE.0 != 0);
                let _ = DestroyWindow(h);
                assert_eq!(got, full, "styl {:#x}", style.0);
            }
        }
    }
}

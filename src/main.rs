#![windows_subsystem = "windows"]
mod apps;
mod auto;
mod blur;
mod clip;
mod config;
mod desktop;
mod draw;
mod edit;
mod editor;
mod events;
mod fetch;
mod ics;
mod installer;
mod lang;
mod live;
mod names;
mod gallery;
mod holidays;
mod login;
mod backup;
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

/// how much of the magnification the icon under the cursor (half per side) and its neighbors get
const WAVE: [f32; 3] = [0.5, 0.55, 0.2];
const REFRESH: usize = 1;
const ANIMATE: usize = 2;
const PEEK: usize = 3;
const HOVER: usize = 4;
/// a request from another process to close the dock
pub const QUIT: u32 = WM_APP + 2;
/// switch the profile; its number in the list
pub const PROFILE: u32 = WM_APP + 3;
/// show or hide the Windows taskbar; for this many seconds, 0 = until called off
const BAR: u32 = WM_APP + 4;
/// time to check whether the profile should change on its own
const AUTO: u32 = WM_APP + 5;
/// arrange the windows (0) or remember the layout (1)
const LAYOUT: u32 = WM_APP + 6;
/// shows the patch notes after an update
const NEWS: u32 = WM_APP + 7;
/// Program name. Texts have it written in, because it is inflected in Polish.
pub const NAME: &str = "Docko";
/// the button with the icons next to the clock
const TRAY: &str = "@tray";
const START: &str = "@start";
const TIMER: &str = "@timer";
const WINDOWS: &str = "@layout";
/// names of the remaining elements in the order of the dock
const DOCKO: &str = "@docko";
const TRASH: &str = "@bin";
const CLOCK: &str = "@clock";
/// mouse actions: (saved name, label); besides them "@button|id" runs a custom button
pub const ACTIONS: [(&str, &str); 8] = [("", "Zwykłe działanie"), ("none", "Nic"), ("new", "Otwórz nowe okno"), ("minimize", "Minimalizuj okna"), ("close", "Zamknij okna"), ("menu", "Pokaż menu"), ("search", "Otwórz szukajkę"), ("settings", "Otwórz ustawienia Docko")];
pub const WHEEL: [(&str, &str); 4] = [("", "Zwykłe działanie"), ("none", "Nic"), ("windows", "Przełączaj okna programu"), ("volume", "Zmieniaj głośność")];
const MENU_NEW: usize = 1;
const MENU_CLOSE: usize = 2;
const MENU_EDIT: usize = 3;
const MENU_QUIT: usize = 4;
const MENU_BAR: usize = 5;
const MENU_SPLIT: usize = 6;
const MENU_OWN: usize = 7;
const MENU_PROFILE: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// program settings
    Docko,
    /// Start menu
    Start,
    App,
    Folder,
    Bin,
    Tray,
    /// several apps under one icon
    Group,
    Timer,
    /// the remembered window layout
    Windows,
    /// a custom button
    Button,
    /// number in `Dock::widgets`
    Widget(usize),
    Clock,
    Line,
    Space,
}

impl Kind {
    /// drawn as an icon: it grows, has a label and can be clicked like one
    fn icon(self) -> bool {
        !matches!(self, Kind::Widget(_) | Kind::Clock | Kind::Line | Kind::Space)
    }
}

struct Item {
    kind: Kind,
    /// entry in the order of the dock
    key: String,
    name: String,
    launch: String,
    /// where the picture comes from: the program or an image chosen by the user
    image: String,
    windows: Vec<isize>,
    /// group: (name, launch, windows)
    parts: Vec<(String, String, Vec<isize>)>,
    pinned: bool,
    /// center along the dock, relative to the window, and length
    x: f32,
    w: f32,
    zoom: f32,
}

struct Dock {
    hwnd: HWND,
    /// settings from the file; only these may be saved
    raw: Config,
    /// what is visible: with the Windows theme and this monitor's layout applied
    cfg: Config,
    error: Option<String>,
    stamp: Option<SystemTime>,
    pins: Vec<Pin>,
    windows: Vec<Win>,
    items: Vec<Item>,
    icons: HashMap<String, Option<Image>>,
    canvas: Canvas,
    pos: POINT,
    /// the dock's rectangle in the window
    body: (f32, f32, f32, f32),
    clock_w: f32,
    widgets: Vec<widgets::Shown>,
    widget_stamp: Vec<Option<SystemTime>>,
    sys: widgets::System,
    /// the reading already shown on the dock; the settings window refreshes the data too
    widget_tick: u64,
    scale: f32,
    hover: Option<usize>,
    active: isize,
    clock: (String, String),
    hidden: bool,
    /// there is a maximized window on the main screen, so the dock should hide
    covered: bool,
    /// brought out with the mouse despite such a window
    peek: bool,
    /// how many times in a row the cursor was not at the dock while it was out
    away: i8,
    /// 0 = visible, 1 = hidden down to a line
    slide: f32,
    menu: bool,
    /// second dock: (number of the extra monitor, window of the main dock); it takes the look and data from files
    second: Option<(usize, HWND)>,
    /// an additional dock on the main screen: the name of its profile
    extra: Option<String>,
    /// their processes: the monitor's number or "@" and the profile
    children: Vec<(String, std::process::Child)>,
    /// the starting app and the time since the click, 0-1
    bounce: Option<(String, f32)>,
    /// the background image and what it was made from
    back: Option<(String, Canvas)>,
    monitor: HMONITOR,
    /// the pressed icon and where it was pressed
    press: Option<(usize, f32)>,
    /// the dragged icon and the cursor position
    drag: Option<(usize, f32)>,
    bin_full: bool,
    ticks: u32,
    /// the Windows taskbar shown with the button; it hides after this many seconds without use
    bar_left: u8,
    /// --test: draws off the screen and doesn't hide in full screen
    test: bool,
    /// the Windows taskbar shown for a moment from the menu
    show_bar: bool,
    /// the top bar reserves space on the screen
    reserve: bool,
    icon_px: i32,
    /// draw counter; the settings window refreshes the preview only after a change
    drawn: std::cell::Cell<u32>,
    dragging: bool,
    /// --zrzut mode: leaves the taskbar alone
    snapshot: bool,
    area: RECT,
    /// tool hotkeys that are invalid or taken by another program
    busy: [bool; config::KEYS],
    /// there was no settings file yet
    fresh: bool,
    /// windows that flash on the taskbar
    calls: Vec<isize>,
    /// (count, flashing) on the icons; to compare on refresh
    badges: Vec<(u32, bool)>,
    /// (end, how long it was set to)
    timer: Option<(u64, u64)>,
    game: Option<isize>,
    /// the automatic profile checked last
    wanted: Option<Option<String>>,
    placing: Option<places::Job>,
}

thread_local!(static DOCK: RefCell<Option<Dock>> = const { RefCell::new(None) });

const M: [&str; 12] = ["sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru"];

/// A busy state (e.g. a message that came while drawing) is skipped; the timer will catch up.
fn with<R>(f: impl FnOnce(&mut Dock) -> R) -> Option<R> {
    DOCK.with(|d| d.try_borrow_mut().ok().and_then(|mut d| d.as_mut().map(f)))
}

/// The hour in the chosen format
pub fn hour(h: u32, m: u32, s: &config::Style) -> String {
    if s.hours_12 { format!("{}:{m:02} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" }) } else { format!("{h:02}:{m:02}") }
}

/// The date written by Windows in the program's language
fn long_date(format: &str) -> Option<String> {
    use windows::Win32::Globalization::{GetDateFormatEx, DATE_SHORTDATE, ENUM_DATE_FORMATS_FLAGS};
    let mut b = [0u16; 80];
    let code = lang::code();
    let f = HSTRING::from(format);
    let n = unsafe { GetDateFormatEx(&HSTRING::from(if code == "en" { "en-US" } else { &code }), if format.is_empty() { DATE_SHORTDATE } else { ENUM_DATE_FORMATS_FLAGS(0) }, None, if format.is_empty() { PCWSTR::null() } else { PCWSTR(f.as_ptr()) }, Some(&mut b), PCWSTR::null()) };
    (n > 0).then(|| apps::wide(&b))
}

/// (hour, date) for the dock
fn clock(s: &config::Style) -> (String, String) {
    let t = unsafe { GetLocalTime() };
    let mut time = hour(t.wHour as u32, t.wMinute as u32, s);
    if s.seconds {
        let at = time.find(' ').unwrap_or(time.len());
        time.insert_str(at, &format!(":{:02}", t.wSecond));
    }
    let date = match s.date_format.as_str() {
        "full" => long_date("dddd, d MMMM"),
        "numbers" => long_date(""),
        "iso" => Some(format!("{}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)),
        _ => None,
    };
    (time, date.unwrap_or_else(|| short_date().join(" ")))
}

/// (day of the week, date)
fn short_date() -> [String; 2] {
    let t = unsafe { GetLocalTime() };
    const D: [&str; 7] = ["ndz.", "pon.", "wt.", "śr.", "czw.", "pt.", "sob."];
    let day = tr(D[t.wDayOfWeek as usize % 7]).to_string();
    [day, if lang::polish() { format!("{:02}.{:02}", t.wDay, t.wMonth) } else { format!("{} {}", t.wDay, tr(M[(t.wMonth as usize).clamp(1, 12) - 1])) }]
}

impl Dock {
    fn load(&mut self) {
        let stamp = std::fs::metadata(config::path()).and_then(|m| m.modified()).ok();
        if stamp == self.stamp && stamp.is_some() {
            return;
        }
        if stamp.is_none() {
            self.fresh = true;
            let _ = std::fs::write(config::path(), setup::in_language(&config::template(&apps::taskbar_pins())));
            self.stamp = std::fs::metadata(config::path()).and_then(|m| m.modified()).ok();
        } else {
            self.stamp = stamp;
        }
        match std::fs::read_to_string(config::path()).map_err(|e| e.to_string()).and_then(|t| config::parse(&t)) {
            Ok(c) => {
                self.set(c);
                self.error = None;
            }
            // after a typo the previous look stays
            Err(e) => self.error = Some(e),
        }
        self.arrange();
    }

    /// The look for this monitor and Windows mode
    fn shown_config(&self, c: Config) -> Config {
        let c = match &self.extra {
            Some(name) => auto::extra(c, name),
            None if self.second.is_some() => auto::second(c),
            None => c,
        };
        // --jasny: a preview for tests
        let light = auto::light() || (self.test && std::env::args().any(|a| a == "--jasny"));
        if c.extras.wallpaper_colors { auto::painted(c, light) } else { auto::themed(c, light) }
    }

    fn set(&mut self, c: Config) {
        self.raw = c.clone();
        let c = self.shown_config(c);
        if c.pinned != self.cfg.pinned {
            self.pins = c.pinned.iter().map(|p| apps::pin(p)).collect();
        }
        let language = c.language != self.cfg.language;
        let reload = language || c.widgets != self.cfg.widgets || c.extras != self.cfg.extras;
        self.cfg = c;
        lang::set(&self.cfg.language);
        self.clock = clock(&self.cfg.style);
        if !self.snapshot && self.second.is_none() {
            self.hotkeys(true);
        }
        if reload {
            self.load_widgets();
        }
    }

    /// Hotkeys of the dock and tools. They are off while a new hotkey is being chosen in the settings.
    fn hotkeys(&mut self, on: bool) {
        let t = &mut self.cfg.tools;
        unsafe {
            for id in 1..=1 + config::KEYS as i32 {
                let _ = UnregisterHotKey(Some(self.hwnd), id);
            }
            let set = |id, m, k| RegisterHotKey(Some(self.hwnd), id, m | MOD_NOREPEAT, k).is_ok();
            if on && self.cfg.extras.hotkey {
                set(1, MOD_CONTROL | MOD_ALT, 'D' as u32);
            }
            for i in 0..config::KEYS {
                self.busy[i] = on && *t.on(i) && !tools::parse_key(t.keys()[i]).is_some_and(|(m, k)| set(2 + i as i32, m, k));
            }
            // the screen stays on too, because many laptops sleep together with it
            SetThreadExecutionState(if t.keep_awake { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS });
            zones::watch(t.zones);
            if !self.test {
                clip::watch(self.hwnd, t.clipboard);
            }
            if !t.always_on_top {
                tools::release();
            }
        }
    }

    /// Widget files in use: from the dock and from the desktop
    fn widget_ids(&self) -> Vec<String> {
        self.cfg.widgets.iter().chain(self.cfg.desktop.iter().map(|d| &d.widget)).cloned().collect()
    }

    fn at_top(&self) -> bool {
        self.cfg.top_bar && self.cfg.widgets_on_top_bar
    }

    fn edge(&self) -> Edge {
        match self.cfg.edge.as_str() {
            "left" => Edge::Left,
            "right" => Edge::Right,
            _ => Edge::Bottom,
        }
    }

    fn vertical(&self) -> bool {
        self.edge() != Edge::Bottom
    }

    /// The place on the screen where this dock is
    fn screen(&self) -> RECT {
        if self.second.is_none() {
            return work_area();
        }
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe { let _ = GetMonitorInfoW(self.monitor, &mut i); }
        i.rcWork
    }

    /// Built-in elements that are on: those at the start and the rest, in their usual order
    fn elements(&self) -> (Vec<String>, Vec<String>) {
        let (c, e) = (&self.cfg, &self.cfg.extras);
        let pick = |v: &[(bool, &str)]| v.iter().filter(|p| p.0).map(|p| p.1.to_string()).collect::<Vec<_>>();
        let mut back = pick(&[(e.window_layout, WINDOWS), (e.timer, TIMER), (e.recycle_bin, TRASH), (e.tray_button && c.hide_taskbar, TRAY)]);
        if !self.at_top() {
            back.extend(self.widgets.iter().map(|w| w.id.clone()));
        }
        back.extend(pick(&[(c.clock, CLOCK)]));
        (pick(&[(c.docko_icon, DOCKO), (c.windows_icon, START)]), back)
    }

    /// Everything on the dock from the left, for the settings window
    pub fn order(&self) -> Vec<String> {
        let (front, back) = self.elements();
        apps::order(&self.cfg.pinned, &front, &back)
    }

    /// The pinned list for a new order
    pub fn stored(&self, new: &[String]) -> Vec<String> {
        let (front, back) = self.elements();
        apps::stored(new, &self.cfg.pinned, &front, &back)
    }

    /// Length of a widget along the dock
    fn length(&self, w: &widgets::Shown) -> f32 {
        if self.vertical() { 46.0 * self.scale } else { w.w }
    }

    pub fn hovering(&self) -> bool {
        self.hover.is_some() && self.drag.is_none()
    }

    /// Top bar and desktop; `reload` loads the widgets from their files again
    fn extras(&mut self, reload: bool) {
        if self.cfg.top_bar || !self.cfg.desktop.is_empty() {
            self.sys.update();
        }
        let t = unsafe { GetLocalTime() };
        let [day, _] = short_date();
        let program = self.windows.iter().find(|w| w.hwnd == self.active).map_or(tr("Pulpit").into(), |w| apps::name(&w.app));
        let drawn = topbar::sync(&topbar::View {
            cfg: &self.cfg, widgets: if self.at_top() { &self.widgets } else { &[] }, program,
            clock: format!("{day} {} {}  {}", t.wDay, tr(M[(t.wMonth as usize).clamp(1, 12) - 1]), self.clock.0),
            scale: self.scale, hidden: self.hidden, test: self.test, reserve: self.reserve, area: whole(self.monitor), top: self.screen().top,
        });
        if drawn {
            self.drawn.set(self.drawn.get().wrapping_add(1));
        }
        // the main dock takes care of the rest
        if self.second.is_some() {
            events::tick(false);
            return;
        }
        if !self.snapshot {
            let e = &self.cfg.extras;
            events::first_holidays();
            events::tick(e.reminders || e.event || self.cfg.desktop.iter().any(|d| d.widget == "@calendar"));
            events::settle();
        }
        desktop::sync(&self.cfg, &self.sys, self.scale, self.test, reload);
    }

    fn load_widgets(&mut self) {
        self.sys.update();
        self.widget_stamp = widgets::stamp(&self.widget_ids());
        self.widgets = self.cfg.widgets.iter().filter_map(|id| {
            let mut w = widgets::Shown::new(widgets::load(id)?);
            w.id = format!("@widget|{id}");
            Some(w)
        }).collect();
        let e = &self.cfg.extras;
        for (on, k) in [(e.music, Live::Music), (e.volume, Live::Volume), (e.event, Live::Event), (e.weather, Live::Weather)] {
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

    /// Reads live data for the widgets that are on
    fn read_live(&mut self) {
        let e = &self.cfg.extras;
        let l = &mut self.sys.live;
        if !self.snapshot {
            live::watch_music(e.music);
        }
        l.track = if e.music { live::track() } else { None };
        l.volume = if e.volume { live::volume() } else { None };
        if e.weather {
            l.weather = live::weather(&e.city, self.second.is_none() && !self.snapshot);
        }
        let (y, m, d, h, min, _) = self.sys.now;
        let today = widgets::days(y, m, d);
        l.event = e.event.then(|| events::upcoming(today, (h * 60 + min) as i32, 1).pop()).flatten().map(|(e, _)| (tr(&e.title).to_string(), desktop::when(&e, today)));
    }

    /// Right after a click or turning the wheel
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
        let e = &self.cfg.extras;
        if !e.reminders || self.second.is_some() || self.snapshot || !events::any() {
            return;
        }
        self.sys.update();
        let (y, m, d, h, min, _) = self.sys.now;
        for (e, col, left) in events::due(widgets::days(y, m, d), (h * 60 + min) as i32, e.reminder_minutes as i32) {
            let when = match left {
                // a whole day, or an own reminder long before
                _ if e.from_min < 0 || left > 120 => desktop::when(&e, widgets::days(y, m, d)),
                0 => format!("{:02}:{:02}, {}", e.from_min / 60, e.from_min % 60, tr("teraz")),
                _ => format!("{:02}:{:02}, {}", e.from_min / 60, e.from_min % 60, lang::message(&format!("za {left} min"))),
            };
            notice::show(tr(&e.title), &when, &col, &self.cfg, self.scale, 20_000, self.test);
        }
    }

    /// One process for each extra monitor
    fn other_monitors(&mut self) {
        if self.second.is_some() || self.snapshot {
            return;
        }
        let n = if self.cfg.extras.second_monitor { monitors().len() } else { 0 };
        let want: Vec<String> = (0..n).map(|i| i.to_string()).chain(self.cfg.extras.docks.iter().filter(|d| !d.profile.is_empty()).map(|d| format!("@{}", d.profile))).collect();
        self.children.retain_mut(|(i, c)| {
            if !want.contains(i) {
                stop(c);
            }
            matches!(c.try_wait(), Ok(None)) && want.contains(i)
        });
        for i in want {
            if !self.children.iter().any(|c| c.0 == i) {
                let mut cmd = std::process::Command::new(std::env::current_exe().unwrap_or_default());
                cmd.args(["--monitor", &i, &(self.hwnd.0 as isize).to_string()]);
                if self.test {
                    cmd.arg("--test");
                }
                if let Ok(c) = cmd.spawn() {
                    self.children.push((i, c));
                }
            }
        }
    }

    /// A change from the settings window: visible at once, and the settings window saves it to disk.
    /// While a slider is dragged, icons are only scaled; sharp ones are loaded at the end.
    fn preview(&mut self, c: Config, done: bool) {
        self.dragging = !done;
        let language = c.language != self.cfg.language;
        self.set(c);
        self.arrange();
        if !self.hidden {
            self.paint();
        }
        self.extras(language);
    }

    /// A smaller dock for the preview in the settings window, exactly as it is on the screen.
    fn draw_preview(&self, c: &Canvas, x: f32, y: f32, w: f32, h: f32) {
        if self.hidden {
            self.paint();
        } else if self.slide >= 1.0 {
            self.draw();
        }
        let (bx, by, bw, bh) = self.body;
        let k = 0.9f32.min((w - 32.0) / bw).min((h - 24.0) / bh);
        if self.vertical() {
            if self.cfg.top_bar {
                topbar::preview(c, x, y, w, h);
            }
            let left = if self.edge() == Edge::Left { x + 12.0 } else { x + w - 12.0 - bw * k };
            c.canvas(&self.canvas, left - bx * k, y + (h - bh * k) / 2.0 - by * k, k, (x, y, w, h));
            return;
        }
        let left = match self.cfg.position.as_str() {
            "left" => x + 12.0,
            "right" => x + w - 12.0 - bw * k,
            _ => x + (w - bw * k) / 2.0,
        };
        let gap = (self.cfg.edge_distance as f32 * self.scale * k).min(h - bh * k - 8.0);
        if self.cfg.top_bar {
            topbar::preview(c, x, y, w, h);
        }
        c.canvas(&self.canvas, left - bx * k, y + h - gap - (by + bh) * k, k, (x, y, w, h));
    }

    /// Builds the list of elements and computes the layout.
    fn arrange(&mut self) {
        let windows = |p: &Pin| self.windows.iter().filter(|w| p.has(&w.app)).map(|w| w.hwnd).collect::<Vec<_>>();
        let extra = |kind, key: &str, launch: &str| Item { kind, key: key.into(), name: apps::name(key), launch: launch.into(), image: launch.into(), windows: vec![], parts: vec![], pinned: false, x: 0.0, w: 0.0, zoom: 1.0 };
        let mut items: Vec<Item> = vec![];
        for key in self.order() {
            match key.as_str() {
                DOCKO => {
                    // the settings window belongs to this icon, because it is the same program
                    items.push(extra(Kind::Docko, &key, &std::env::current_exe().unwrap_or_default().to_string_lossy()));
                }
                START => items.push(extra(Kind::Start, &key, START)),
                WINDOWS => items.push(extra(Kind::Windows, &key, WINDOWS)),
                TIMER => items.push(extra(Kind::Timer, &key, TIMER)),
                TRASH => items.push(extra(Kind::Bin, &key, apps::BIN)),
                TRAY => items.push(extra(Kind::Tray, &key, TRAY)),
                CLOCK => items.push(extra(Kind::Clock, &key, "")),
                apps::OPEN if self.cfg.open_windows => {
                    let first = items.len();
                    for w in self.windows.iter().filter(|w| !self.pins.iter().any(|p| p.has(&w.app))) {
                        match items[first..].iter_mut().find(|i| same_app(&i.launch, &w.app)) {
                            Some(i) => i.windows.push(w.hwnd),
                            None => items.push(Item { name: apps::name(&w.app), windows: vec![w.hwnd], ..extra(Kind::App, &w.app, &w.app) }),
                        }
                    }
                }
                apps::OPEN => {}
                k if k.starts_with(apps::BUTTON) => {
                    let first = self.cfg.own(k).and_then(|o| o.run.first()).map(|r| apps::command(r).0).filter(|p| !p.contains("://") && !p.starts_with("keys:")).unwrap_or_default();
                    items.push(Item { image: first, pinned: true, ..extra(Kind::Button, k, k) });
                }
                k if k.starts_with(apps::LINE) => items.push(Item { pinned: true, ..extra(Kind::Line, k, "") }),
                k if k.starts_with(apps::SPACE) => items.push(Item { pinned: true, ..extra(Kind::Space, k, "") }),
                k => match (self.widgets.iter().position(|w| w.id == k), self.pins.iter().find(|p| p.launch == k)) {
                    (Some(i), _) => items.push(extra(Kind::Widget(i), k, "")),
                    (None, Some(p)) => {
                        let kind = if !p.parts.is_empty() { Kind::Group } else if p.target.is_empty() && std::path::Path::new(k).is_dir() { Kind::Folder } else { Kind::App };
                        items.push(Item { name: p.name.clone(), windows: windows(p), parts: p.parts.iter().map(|p| (p.name.clone(), p.launch.clone(), windows(p))).collect(), pinned: true, ..extra(kind, k, k) });
                    }
                    _ => {}
                },
            }
        }
        for (i, o) in items.iter_mut().filter_map(|i| self.cfg.own(&i.key).map(|o| (i, o))) {
            if !o.name.is_empty() {
                i.name = o.name.clone();
            }
            if !o.icon.is_empty() {
                i.image = o.icon.clone();
            }
        }
        let (s, v) = (self.scale, self.vertical());
        let (icon, gap, margin) = (self.cfg.icon_size * s, self.cfg.spacing * s, self.cfg.padding * s);
        let wave = self.cfg.wave;
        self.canvas.font(&self.cfg.style);
        self.clock_w = 0.0;
        if self.cfg.clock {
            let usual = if v { 40.0 } else { 66.0 } * s;
            let style = &self.cfg.style;
            let own = !style.font.is_empty() || style.text_size != 100 || style.seconds || style.hours_12 || !style.date_format.is_empty();
            // the widest digits, so that the dock doesn't change its length every second
            let wide = |t: &str| t.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect::<String>();
            let len = |t: &str, size: f32, bold: bool| self.canvas.text(&wide(t), 0.0, 0.0, 4000.0, 60.0, size * s, bold, 0, false);
            self.clock_w = if own && !v { usual.max(len(&self.clock.0, if self.cfg.date { 17.0 } else { 18.0 }, true) + 4.0 * s).max(if self.cfg.date { len(&self.clock.1, 11.5, false) } else { 0.0 }) } else { usual };
        }
        let wider = gap.max(10.0 * s) + 4.0 * s;
        let mut x = margin;
        for i in 0..items.len() {
            let kind = items[i].kind;
            let (after_widget, after_line) = (i > 0 && matches!(items[i - 1].kind, Kind::Widget(_)), i > 0 && items[i - 1].kind == Kind::Line);
            let w = match kind {
                Kind::Widget(n) => {
                    self.widgets[n].measure(&self.canvas, &self.sys, s);
                    // without icons there is nothing to separate
                    if i > 0 {
                        x += wider;
                    }
                    self.length(&self.widgets[n])
                }
                Kind::Clock => {
                    x += gap;
                    self.clock_w
                }
                _ => {
                    if i > 0 {
                        x += if after_widget && kind.icon() { wider } else { gap };
                    }
                    // as in macOS: a line between pinned apps and the rest
                    if wave && i > 0 && kind.icon() && !items[i].pinned && items[i - 1].pinned && !after_line {
                        x += gap + 4.0 * s;
                    }
                    match kind { Kind::Line => 2.0 * s, Kind::Space => icon / 2.0, _ => icon }
                }
            };
            items[i].w = w;
            items[i].x = x + w / 2.0;
            if let Kind::Widget(n) = kind {
                self.widgets[n].x = x;
            }
            x += w;
        }
        let long = x + margin;
        let thick = icon + 2.0 * margin + 4.0 * s;
        // the shadow needs a place on the side of the screen edge
        let under = if self.cfg.style.shadow { (self.cfg.edge_distance as f32).min(16.0) * s } else { 0.0 };
        // room for a magnified icon and its label: into the screen and at the ends of the dock
        let grow = if wave { icon * (self.cfg.magnification - 1.0) * WAVE.iter().map(|w| 2.0 * w).sum::<f32>() / 2.0 } else { 0.0 };
        let side = if v { 24.0 * s } else { 90.0 * s }.max(grow + 12.0 * s);
        let deep = icon * (self.cfg.magnification - 1.0) + if v { 190.0 } else { 34.0 } * s;
        let (w, h) = if v { ((thick + deep + under).ceil() as i32 + 1, (long + 2.0 * side).ceil() as i32) } else { ((long + 2.0 * side).ceil() as i32, (deep + thick + under).ceil() as i32 + 1) };
        for it in &mut items {
            it.x += side;
        }
        for w in &mut self.widgets {
            w.x += side;
        }
        self.body = match self.edge() {
            Edge::Bottom => (side, deep, long, thick),
            Edge::Left => (under, side, thick, long),
            Edge::Right => (w as f32 - thick - under, side, thick, long),
        };
        self.items = items;
        self.hover = None;
        self.press = None;
        if (w, h) != (self.canvas.w, self.canvas.h) {
            self.canvas = Canvas::new(w, h);
            self.canvas.font(&self.cfg.style);
        }
        self.picture(long, thick);
        let a = self.screen();
        self.area = a;
        let edge = (12.0 * s) as i32;
        let away = (self.cfg.edge_distance as f32 * s) as i32 - under as i32;
        // start, middle or end of the edge
        let along = |from: i32, to: i32, size: i32| match self.cfg.position.as_str() {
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
        let size = (icon * self.cfg.magnification).ceil() as i32;
        if size != self.icon_px && !self.dragging {
            self.icons.clear();
            self.icon_px = size;
        }
        // a group is drawn from the icons of its apps
        let need: Vec<String> = self.items.iter().flat_map(|i| if i.kind == Kind::Group && i.image == i.launch { i.parts.iter().map(|p| p.1.clone()).collect() } else { vec![i.image.clone()] }).collect();
        for src in &need {
            self.icons.entry(src.clone()).or_insert_with(|| if src.is_empty() || src.starts_with('@') { None } else { apps::picture(src, size).map(Image::new) });
        }
        self.icons.retain(|k, _| need.contains(k));
    }

    /// Prepares the background image for the dock's size
    fn picture(&mut self, long: f32, thick: f32) {
        let file = &self.cfg.background_image;
        if file.is_empty() {
            self.back = None;
            return;
        }
        let (w, h) = if self.vertical() { (thick, long) } else { (long, thick) };
        // the length changes with every opened app, so a slightly larger picture stays
        let (w, h) = (((w / 64.0).ceil() * 64.0) as i32, ((h / 64.0).ceil() * 64.0) as i32);
        let key = format!("{file}|{w}|{h}|{}", self.cfg.opacity);
        if self.back.as_ref().is_none_or(|b| b.0 != key) {
            self.back = draw::picture(file, w, h, true).map(|p| {
                let c = Canvas::from_picture(p);
                c.fade(self.cfg.opacity);
                (key, c)
            });
        }
    }

    fn paint(&self) {
        let c = &self.canvas;
        let (mut p, a) = (self.pos, self.shown_area());
        let (bx, by, bw, bh) = self.body;
        if self.slide >= 1.0 {
            // just a line at the edge; a nearly transparent strip as long as the dock catches the cursor
            let (s, w, h) = (self.scale, c.w as f32, c.h as f32);
            let (tint, line) = (color(&self.cfg.background, 2), color(&self.cfg.accent, 220));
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
        // only a dock that stands still is blurred; a hidden one has nothing to blur
        blur::place(self.hwnd, (self.cfg.style.blur && self.slide == 0.0 && !self.hidden && !self.snapshot).then(|| {
            let (grow, s) = (self.grow(), self.scale);
            let (x, y, w, h) = if self.vertical() { (bx, by - grow / 2.0, bw, bh + grow) } else { (bx - grow / 2.0, by, bw + grow, bh) };
            (p.x + x.ceil() as i32 + 1, p.y + y.ceil() as i32 + 1, w as i32 - 2, h as i32 - 2, ((self.cfg.corner_radius * s).min(w.min(h) / 2.0)) as i32)
        }));
        c.show_in(self.hwnd, p.x, p.y, Some(RECT { left: a.left, top: p.y, right: a.right, bottom: a.bottom }));
    }

    /// How much longer the wave makes the dock
    fn grow(&self) -> f32 {
        if self.cfg.wave { self.items.iter().map(|i| self.cfg.icon_size * self.scale * (i.zoom - 1.0)).sum() } else { 0.0 }
    }

    /// The dock's screen in the coordinates of its window
    fn shown_area(&self) -> RECT {
        let d = if self.test { 10_000 } else { 0 };
        RECT { top: self.area.top - d, bottom: self.area.bottom - d, ..self.area }
    }

    fn slide_goal(&self) -> f32 {
        if self.covered && !self.peek { 1.0 } else { 0.0 }
    }

    /// Cursor at the edge: the dock comes out and stays as long as the cursor is near.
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
        let m = (self.cfg.icon_size * self.scale * (self.cfg.magnification - 1.0) + 12.0 * self.scale) as i32;
        let (l, t) = (self.pos.x + self.body.0 as i32, self.pos.y + self.body.1 as i32);
        let (r, b) = (l + self.body.2 as i32, t + self.body.3 as i32);
        // from the edge of the screen to just past the dock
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

    /// Rectangle of an icon centered at `p` along the dock; it grows into the screen
    fn place(&self, p: f32, size: f32) -> (f32, f32) {
        let (bx, by, bw, bh) = self.body;
        let m = (self.cfg.padding + 4.0) * self.scale;
        match self.edge() {
            Edge::Bottom => (p - size / 2.0, by + bh - m - size),
            Edge::Left => (bx + m, p - size / 2.0),
            Edge::Right => (bx + bw - m - size, p - size / 2.0),
        }
    }

    fn draw(&self) {
        let (c, s, cfg, v) = (&self.canvas, self.scale, &self.cfg, self.vertical());
        let (bx, by, bw, bh) = self.body;
        // with the wave, larger icons push the dock's ends outwards
        let extra: Vec<f32> = self.items.iter().map(|i| if cfg.wave { cfg.icon_size * s * (i.zoom - 1.0) } else { 0.0 }).collect();
        let grow: f32 = extra.iter().sum();
        let (bx, by, bw, bh) = if v { (bx, by - grow / 2.0, bw, bh + grow) } else { (bx - grow / 2.0, by, bw + grow, bh) };
        let mut before = -grow / 2.0;
        let mut at: Vec<f32> = self.items.iter().zip(&extra).map(|(i, e)| { let x = i.x + before + e / 2.0; before += e; x }).collect();
        if let Some((i, p)) = self.drag {
            at[i] = p;
        }
        c.clear();
        let r = cfg.corner_radius * s;
        if cfg.style.shadow {
            c.shadow(bx, by, bw, bh, r.min(bw.min(bh) / 2.0), 14.0 * s);
        }
        let bg = |c: &str| color(c, cfg.opacity * 255 / 100);
        match &self.back {
            Some((_, image)) => c.texture(image, bx, by, bw, bh, r),
            None if !cfg.style.background_2.is_empty() => c.gradient(bx, by, bw, bh, r, bg(&cfg.background), bg(&cfg.style.background_2), cfg.style.gradient == "across"),
            None => c.fill(bx, by, bw, bh, r, bg(&cfg.background)),
        }
        let border = if self.error.is_some() { 0xffff5a5a } else { color(&cfg.border, 200) };
        c.outline(bx + 0.5, by + 0.5, bw - 1.0, bh - 1.0, r, border, 1.0);
        let icon = cfg.icon_size * s;
        // a thin line across the dock, `len` = its length
        let line = |p: f32, len: f32, col: u32| if v { c.fill(bx + (bw - len) / 2.0, p, len, 1.0, 0.5, col) } else { c.fill(p, by + (bh - len) / 2.0, 1.0, len, 0.5, col) };
        for i in (1..self.items.len()).filter(|i| cfg.wave && self.items[*i].kind.icon() && !self.items[*i].pinned && self.items[i - 1].pinned && self.items[i - 1].kind != Kind::Line) {
            line((at[i - 1] + self.items[i - 1].w * self.items[i - 1].zoom / 2.0 + at[i] - icon * self.items[i].zoom / 2.0) / 2.0, icon * 0.84, color(&cfg.text, 70));
        }
        for (n, (it, p)) in self.items.iter().zip(&at).enumerate() {
            match it.kind {
                Kind::Widget(i) if i < self.widgets.len() => {
                    let (w, start) = (&self.widgets[i], p - it.w / 2.0);
                    if v { w.draw_tall(c, bx, start, bw, it.w, s, cfg) } else { w.draw(c, start, by, bh, s, cfg) }
                    if n > 0 {
                        line(start - (cfg.spacing * s).max(10.0 * s) / 2.0 - 3.0 * s, 26.0 * s, color(&cfg.text, 45));
                    }
                }
                Kind::Clock => self.draw_clock(p - it.w / 2.0, (bx, by, bw, bh)),
                Kind::Line => line(p - 0.5, icon * 0.84, color(&cfg.text, 70)),
                _ => {}
            }
            if !it.kind.icon() {
                continue;
            }
            if n > 0 && matches!(self.items[n - 1].kind, Kind::Widget(_)) {
                line(p - icon * it.zoom / 2.0 - (cfg.spacing * s).max(10.0 * s) / 2.0 - 3.0 * s, 26.0 * s, color(&cfg.text, 45));
            }
            let size = icon * it.zoom;
            let (mut x, mut y) = self.place(*p, size);
            if let Some((_, t)) = self.bounce.as_ref().filter(|b| b.0 == it.key) {
                // three lower and lower jumps
                let up = (t * 3.0 * std::f32::consts::PI).sin().abs() * (1.0 - t) * 18.0 * s;
                match self.edge() { Edge::Bottom => y -= up, Edge::Left => x += up, Edge::Right => x -= up }
            }
            match self.icons.get(&it.image) {
                Some(Some(i)) => c.image(i, x, y, size),
                _ if it.kind == Kind::Start => {
                    let (m, gap) = (size * 0.1, size * 0.05);
                    let one = (size - 2.0 * m - gap) / 2.0;
                    for (i, j) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                        c.fill(x + m + i * (one + gap), y + m + j * (one + gap), one, one, size * 0.04, 0xff29a3f5);
                    }
                }
                _ if it.kind == Kind::Group => {
                    c.fill(x, y, size, size, size * 0.22, color(&cfg.text, 34));
                    let one = size * 0.37;
                    for (n, p) in it.parts.iter().take(4).enumerate() {
                        let (px, py) = (x + size * 0.1 + (n % 2) as f32 * size * 0.43, y + size * 0.1 + (n / 2) as f32 * size * 0.43);
                        match self.icons.get(&p.1) {
                            Some(Some(i)) => c.image(i, px, py, one),
                            _ => c.fill(px, py, one, one, one * 0.2, color(&cfg.accent, 160)),
                        }
                    }
                }
                _ if it.kind == Kind::Button => {
                    let run = cfg.own(&it.key).map_or(&[][..], |o| &o.run);
                    let g = match run { [_, _, ..] => "\u{E8FD}", [r] if r.starts_with("keys:") => "\u{E765}", [r] if r.contains("://") => "\u{E774}", _ => "\u{E768}" };
                    c.fill(x, y, size, size, size * 0.24, color(&cfg.accent, 255));
                    c.glyph(g, x, y, size, size, size * 0.5, config::ink(color(&cfg.accent, 255)));
                }
                _ if it.kind == Kind::Windows => {
                    c.fill(x, y, size, size, size * 0.24, color(&cfg.text, 30));
                    c.glyph("\u{F0E2}", x, y, size, size, size * 0.5, color(&cfg.text, 230));
                }
                _ if it.kind == Kind::Timer => {
                    c.fill(x, y, size, size, size * 0.24, color(&cfg.text, 30));
                    match self.timer {
                        Some((end, total)) => {
                            let left = end.saturating_sub(auto::now());
                            c.text(&auto::left(left), x - 4.0, y, size + 8.0, size * 0.86, size * if left >= 3600 { 0.27 } else { 0.33 }, true, color(&cfg.text, 255), true);
                            // how much is left
                            c.fill(x + size * 0.14, y + size * 0.76, size * 0.72, size * 0.08, size * 0.04, color(&cfg.text, 60));
                            c.fill(x + size * 0.14, y + size * 0.76, size * 0.72 * (left as f32 / total.max(1) as f32).clamp(0.05, 1.0), size * 0.08, size * 0.04, color(&cfg.accent, 255));
                        }
                        None => c.glyph("\u{E916}", x, y, size, size, size * 0.5, color(&cfg.text, 230)),
                    }
                }
                _ if it.kind == Kind::Tray => {
                    c.fill(x, y, size, size, size * 0.24, color(&cfg.text, 30));
                    let g = match self.edge() { _ if self.show_bar => "\u{E711}", Edge::Bottom => "\u{E70E}", Edge::Left => "\u{E76C}", Edge::Right => "\u{E76B}" };
                    c.glyph(g, x, y, size, size, size * 0.42, color(&cfg.text, 230));
                }
                _ => {
                    c.fill(x, y, size, size, 8.0 * s, color(&cfg.accent, 120));
                    c.text(&it.name.chars().take(1).collect::<String>().to_uppercase(), x, y, size, size, size * 0.5, true, color(&cfg.text, 255), true);
                }
            }
            if !it.windows.is_empty() && cfg.style.mark != "none" {
                let on = it.windows.contains(&self.active);
                let (len, w) = match cfg.style.mark.as_str() {
                    "dot" => (6.0 * s, 6.0 * s),
                    "bar" => (icon * 0.7, 3.0 * s),
                    _ => (if on { 16.0 } else { 5.0 } * s, 3.5 * s),
                };
                let own = &cfg.style.mark_color;
                let col = match (on, own.is_empty()) { (true, true) => color(&cfg.accent, 255), (false, true) => color(&cfg.text, 130), (true, false) => color(own, 255), _ => color(own, 140) };
                // on the side of the screen edge
                let m = cfg.padding * s;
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
            // white on red is readable on any background; a dot alone = the app wants attention but gave no number
            let size = icon * it.zoom;
            let (x, y) = self.place(*p, size);
            let t = if n > 99 { "99+".into() } else { n.to_string() };
            let h = if n > 0 { 17.0 } else { 11.0 } * s;
            let w = if n > 0 { h.max(c.text(&t, 0.0, 0.0, 200.0, 40.0, 11.0 * s, true, 0, false) + 4.0 * s) } else { h };
            let (x, y) = (x + size - w + 4.0 * s, y - 4.0 * s);
            c.fill(x - 1.5 * s, y - 1.5 * s, w + 3.0 * s, h + 3.0 * s, h / 2.0 + 1.5 * s, color(&cfg.background, 255));
            c.fill(x, y, w, h, h / 2.0, 0xffd0261c);
            if n > 0 {
                c.text(&t, x - 4.0 * s, y, w + 8.0 * s, h, 11.0 * s, true, 0xffffffff, true);
            }
        }
        if let Some((it, p)) = self.hover.and_then(|i| self.items.get(i).zip(at.get(i))).filter(|_| self.drag.is_none() && !preview::shown()) {
            let w = (c.text(&it.name, 0.0, 0.0, 2000.0, 40.0, 12.0 * s, false, 0, false) + 18.0 * s).min(176.0 * s);
            let h = 24.0 * s;
            let (ix, iy) = self.place(*p, icon * cfg.magnification);
            let (x, y) = match self.edge() {
                Edge::Bottom => (p - w / 2.0, (iy - h - 4.0 * s).max(0.0)),
                Edge::Left => (ix + icon * cfg.magnification + 8.0 * s, p - h / 2.0),
                Edge::Right => (ix - 8.0 * s - w, p - h / 2.0),
            };
            c.fill(x, y, w, h, 7.0 * s, color(&cfg.background, 245));
            c.text(&it.name, x, y, w, h, 12.0 * s, false, color(&cfg.text, 255), true);
        }
    }

    fn draw_clock(&self, at: f32, (bx, by, bw, bh): (f32, f32, f32, f32)) {
        let (c, s, cfg, v) = (&self.canvas, self.scale, &self.cfg, self.vertical());
        let text = color(&cfg.text, 255);
        let (x, y, w, h, big) = if v { (bx, at, bw, self.clock_w, 14.5) } else { (at, by, self.clock_w, bh, 17.0) };
        // a narrow dock on the side fits only the hour and a short date
        let time = if v { self.clock.0.split(' ').next().unwrap_or("") } else { &self.clock.0 };
        let big = if v && cfg.style.seconds { 11.0 } else { big };
        if cfg.date {
            let [_, short] = short_date();
            c.text(time, x, y + h * 0.16, w, h * 0.38, big * s, true, text, true);
            c.text(if v { &short } else { &self.clock.1 }, x - 4.0, y + h * 0.52, w + 8.0, h * 0.3, 11.5 * s, false, color(&cfg.text, 170), true);
        } else {
            c.text(time, x, y, w, h, (big + 1.0) * s, true, text, true);
        }
    }

    /// (unread, wants attention)
    fn badge(&self, it: &Item) -> (u32, bool) {
        if !self.cfg.extras.badges {
            return (0, false);
        }
        let n = self.windows.iter().filter(|w| it.windows.contains(&w.hwnd)).map(|w| auto::count(&w.title, &w.app)).sum();
        (n, it.windows.iter().any(|w| self.calls.contains(w)))
    }

    /// Timer, badges, automatic profile and arranging windows; true = needs drawing
    fn automatic(&mut self) -> bool {
        let e = self.cfg.extras.clone();
        let mut dirty = false;
        let timer = if e.timer { auto::timer() } else { None };
        if let Some((end, total)) = timer.filter(|t| t.0 <= auto::now() && self.second.is_none() && !self.snapshot) {
            auto::stop_timer();
            // one that ended long ago, while Docko wasn't running, no longer matters to anyone
            if auto::now() - end < 600 {
                unsafe { let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK); }
                notice::show(tr("Minutnik"), &lang::message(&format!("Minęło {} min", total.div_ceil(60))), &self.cfg.accent, &self.cfg, self.scale, 60_000, self.test);
            }
        }
        // the bar changes every second only during a countdown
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
        if e.auto_games {
            self.game = self.game.filter(|g| unsafe { IsWindow(Some(HWND(*g as _))) }.as_bool()).or_else(|| self.windows.iter().find(|w| auto::is_game(&w.app)).map(|w| w.hwnd));
            if self.game.is_none() && unsafe { SHQueryUserNotificationState() } == Ok(QUNS_RUNNING_D3D_FULL_SCREEN) {
                self.game = Some(self.active);
            }
        } else {
            self.game = None;
        }
        if e.auto_games || e.auto_hours || !e.previous_profile.is_empty() {
            let t = unsafe { GetLocalTime() };
            let want = auto::wanted(&e, e.auto_games && self.game.is_some(), t.wHour as u32 * 60 + t.wMinute as u32);
            // switched outside `with`; simply turning the feature off also brings back the previous profile
            if self.wanted.as_ref() != Some(&want) {
                self.wanted = Some(want);
                unsafe { let _ = PostMessageW(Some(self.hwnd), AUTO, WPARAM(0), LPARAM(0)); }
            }
        }
        if let Some((good, bad)) = self.placing.as_mut().and_then(|j| j.step(&self.windows)) {
            self.placing = None;
            let text = if bad == 0 { format!("Rozstawiono okna: {good}") } else { format!("Rozstawiono okna: {good}, nie udało się: {bad}") };
            notice::show(&lang::message(&text), "", &self.cfg.accent, &self.cfg, self.scale, 3000, self.test);
        }
        // a moment after the start the update process has already ended
        if [5, 20].contains(&self.ticks) && self.second.is_none() && !self.snapshot && news::updated() {
            unsafe { let _ = PostMessageW(Some(self.hwnd), NEWS, WPARAM(0), LPARAM(0)); }
        }
        if e.updates && !self.hidden && !self.test && self.ticks % 600 == 60 && update::due() {
            update::check(false, || {});
        }
        dirty
    }

    /// Every second: windows, clock, the settings file. Draws only when something changed.
    fn refresh(&mut self) {
        if self.drag.is_some() {
            return;
        }
        // the second dock ends together with the main one or after its monitor is disconnected
        if let (Some(_), Some((_, main))) = (&self.extra, self.second) {
            if !unsafe { IsWindow(Some(main)) }.as_bool() {
                return unsafe { PostQuitMessage(0) };
            }
            self.monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
        } else if let Some((n, main)) = self.second {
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
        // a translation being written shows up right after it is saved
        lang::set(&self.cfg.language);
        self.other_monitors();
        let mut dirty = old != self.stamp;
        if self.second.is_some() {
            // the main dock controls the Windows taskbar
            let shown = self.raw.hide_taskbar && !taskbar::left_hidden();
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
        if self.cfg.hide_taskbar && !self.show_bar && !self.snapshot && self.second.is_none() {
            taskbar::hide(self.cfg.extras.second_monitor);
        } else if !self.snapshot && self.second.is_none() {
            taskbar::restore();
        }
        if self.cfg.extras.recycle_bin && self.ticks % 10 == 1 {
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
        // without widgets nothing is read
        let used = !self.widgets.is_empty() || !self.cfg.desktop.is_empty();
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
        let (active, now) = (unsafe { GetForegroundWindow() }, clock(&self.cfg.style));
        dirty |= active.0 as isize != self.active || now != self.clock;
        self.active = active.0 as isize;
        let longer = self.cfg.style != config::Style::default() && now.1 != self.clock.1;
        self.clock = now;
        if longer {
            self.arrange();
        }
        if self.cfg.clock {
            // right after the next second starts, so that none is skipped
            let ms = if self.cfg.style.seconds { 1010 - unsafe { GetLocalTime() }.wMilliseconds as u32 } else { 1000 };
            unsafe { SetTimer(Some(self.hwnd), REFRESH, ms, None) };
        }
        if self.cfg.extras.wallpaper_colors && self.ticks % 5 == 0 && auto::new_wallpaper() {
            let c = self.raw.clone();
            self.set(c);
            dirty = true;
        }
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
        // while the settings are open the dock stays out, so that changes are visible
        self.covered = self.cfg.auto_hide && !self.snapshot && !panel::in_front() && self.windows.iter().any(|w| maximized(HWND(w.hwnd as _), self.monitor));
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
        self.slot(x, y).filter(|i| self.items[*i].kind.icon())
    }

    /// Any element, also a widget, the clock, a line or a gap
    fn slot(&self, x: i32, y: i32) -> Option<usize> {
        let (p, inside) = self.along(x, y);
        self.items.iter().position(|i| inside && self.slide <= 0.5 && (p - i.x).abs() < (i.w + self.cfg.spacing * self.scale) / 2.0)
    }

    /// (position along the dock, whether it is on the dock including a magnified icon)
    fn along(&self, x: i32, y: i32) -> (f32, bool) {
        // the part outside the screen is cut off, so the window starts further in than the drawing
        let x = x + if self.vertical() { 0 } else { (self.area.left - self.pos.x).max(0) };
        let (x, y) = (x as f32, y as f32);
        let grow = self.cfg.icon_size * self.scale * (self.cfg.magnification - 1.0);
        match self.edge() {
            Edge::Bottom => (x, y >= self.body.1 - grow),
            Edge::Left => (y, x <= self.body.0 + self.body.2 + grow),
            Edge::Right => (y, x >= self.body.0 - grow),
        }
    }

    fn widget_at(&self, x: i32, y: i32) -> Option<(&widgets::Shown, f32)> {
        let (p, inside) = self.along(x, y);
        self.widgets.iter().filter(|_| inside && !self.at_top() && self.slide <= 0.5).find(|w| p >= w.x && p < w.x + self.length(w)).map(|w| (w, p - w.x))
    }

    /// Moving with the button pressed: the icon follows the cursor and its neighbors make room.
    fn drag(&mut self, x: i32, y: i32) -> bool {
        let Some((i, from)) = self.press else { return false };
        let p = self.along(x, y).0;
        if self.drag.is_none() {
            // a different layout on this monitor must not overwrite the main one
            if i >= self.items.len() || self.extra.is_some() || self.raw.pinned != self.cfg.pinned || !self.cfg.extras.drag_and_drop || (p - from).abs() < 7.0 * self.scale {
                return false;
            }
            self.set_hover(None);
            preview::close();
        }
        let mut i = self.drag.map_or(i, |d| d.0);
        let n = self.items.len();
        loop {
            let j = if i > 0 && p < self.items[i - 1].x { i - 1 } else if i + 1 < n && p > self.items[i + 1].x { i + 1 } else { break };
            // the two swap within the place they take together
            let (a, b) = (i.min(j), i.max(j));
            let (from, to) = (self.items[a].x - self.items[a].w / 2.0, self.items[b].x + self.items[b].w / 2.0);
            self.items.swap(a, b);
            self.items[a].x = from + self.items[a].w / 2.0;
            self.items[b].x = to - self.items[b].w / 2.0;
            i = j;
        }
        self.drag = Some((i, p));
        self.paint();
        true
    }

    /// End of dragging. An unpinned app dropped between pinned ones becomes pinned.
    fn drop(&mut self) -> Option<Vec<String>> {
        let (i, _) = self.drag.take()?;
        let pin = self.items[i + 1..].iter().any(|i| i.pinned && i.kind.icon());
        let mut new: Vec<String> = vec![];
        for (n, it) in self.items.iter().enumerate() {
            let open = it.kind == Kind::App && !it.pinned && !(n == i && pin);
            let key = if open { apps::OPEN } else { &it.key };
            if !new.iter().any(|k| k == key) {
                new.push(key.into());
            }
        }
        // no app is open right now, but their place stays
        if !new.iter().any(|k| k == apps::OPEN) {
            let was = self.order();
            let before = was.iter().take_while(|k| *k != apps::OPEN).collect::<Vec<_>>();
            let at = before.iter().rev().find_map(|b| new.iter().position(|k| k == *b)).map_or(0, |i| i + 1);
            new.insert(at, apps::OPEN.into());
        }
        let list = self.stored(&new);
        let changed = list != self.cfg.pinned;
        if changed {
            let c = Config { pinned: list.clone(), ..self.raw.clone() };
            let _ = config::save(&c);
            self.set(c);
        }
        self.arrange();
        self.paint();
        changed.then_some(list)
    }

    /// Window thumbnails for the icon under the cursor
    fn show_preview(&mut self) {
        let Some(it) = self.hover.and_then(|i| self.items.get(i)) else { return };
        if !self.cfg.extras.window_previews || it.windows.is_empty() || self.menu || self.slide > 0.0 {
            preview::close();
            return;
        }
        let windows = it.windows.iter().map(|h| (*h, self.windows.iter().find(|w| w.hwnd == *h).map(|w| w.title.clone()).unwrap_or_default())).collect();
        let size = self.cfg.icon_size * self.scale * self.cfg.magnification;
        let ((x, y), gap) = (self.place(it.x, size), 10.0 * self.scale);
        let (x, y) = match self.edge() {
            Edge::Bottom => (it.x, y.min(self.body.1) - gap),
            Edge::Left => ((x + size).max(self.body.0 + self.body.2) + gap, it.x),
            Edge::Right => (x.min(self.body.0) - gap, it.x),
        };
        preview::show(windows, POINT { x: self.pos.x + x as i32, y: self.pos.y + y as i32 }, self.edge(), self.shown_area(), &self.cfg, self.scale);
        self.paint();
    }

    /// Hotkey: brings a hidden dock out for longer or hides it again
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
                if h.is_some() && self.cfg.extras.window_previews {
                    // while a preview is open, the next icon shows its own at once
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
        let (slide, zoom) = match self.cfg.style.speed.as_str() { "slow" => (0.05, 0.14), "fast" => (0.2, 0.55), "off" => (1.0, 1.0), _ => (0.1, 0.3) };
        self.slide += (goal - self.slide).clamp(-slide, slide);
        if (goal - self.slide).abs() < 0.001 {
            self.slide = goal;
        }
        if let Some((_, t)) = &mut self.bounce {
            *t += slide * 0.16;
            if *t >= 1.0 {
                self.bounce = None;
            }
        }
        let mut moving = self.slide != goal || self.bounce.is_some();
        for (i, it) in self.items.iter_mut().enumerate() {
            let part = match self.hover.map(|h| h.abs_diff(i)).filter(|_| it.kind.icon()) {
                Some(0) => 1.0,
                Some(n) if self.cfg.wave && n < 3 => WAVE[n],
                _ => 0.0,
            };
            let goal = 1.0 + (self.cfg.magnification - 1.0) * part;
            if (goal - it.zoom).abs() > 0.004 {
                it.zoom += (goal - it.zoom) * zoom;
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

/// The whole monitor, including taskbars
fn whole(m: HMONITOR) -> RECT {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { let _ = GetMonitorInfoW(m, &mut i); }
    i.rcMonitor
}

/// Asks the second dock to close, so that it gives back the space taken by the top bar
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

/// Monitors other than the main one, from the left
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

/// A maximized window on this monitor
fn maximized(h: HWND, m: HMONITOR) -> bool {
    unsafe { IsZoomed(h).as_bool() && !IsIconic(h).as_bool() && MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) == m }
}

/// A full-screen game or video on this monitor.
fn fullscreen(h: HWND, on: HMONITOR) -> bool {
    unsafe {
        let mut class = [0u16; 64];
        GetClassNameW(h, &mut class);
        if h.is_invalid() || ["Progman", "WorkerW", "Shell_TrayWnd", "XamlExplorerHostIslandWindow"].contains(&apps::wide(&class).as_str()) {
            return false;
        }
        // without the Windows taskbar an ordinary maximized window also fills the screen, but it has a frame; games and videos don't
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

/// Opens an entry of the dock; a custom button does everything from its list
fn start(launch: &str) {
    with(|d| {
        if d.cfg.style.bounce && d.cfg.style.speed != "off" {
            d.bounce = Some((launch.into(), 0.0));
            unsafe { SetTimer(Some(d.hwnd), ANIMATE, 15, None) };
        }
    });
    if !launch.starts_with(apps::BUTTON) {
        return open(launch);
    }
    let run = with(|d| d.cfg.own(launch).map(|o| o.run.clone())).flatten().unwrap_or_default();
    if run.is_empty() {
        // a new button without anything to do
        return edit_icon(launch);
    }
    for r in run {
        if let Some(k) = r.strip_prefix("keys:") {
            if let Some((m, k)) = tools::parse_key(k) {
                let mut v: Vec<VIRTUAL_KEY> = [(MOD_CONTROL, VK_CONTROL), (MOD_ALT, VK_MENU), (MOD_SHIFT, VK_SHIFT), (MOD_WIN, VK_LWIN)].into_iter().filter(|p| m.0 & p.0 .0 != 0).map(|p| p.1).collect();
                v.push(VIRTUAL_KEY(k as u16));
                topbar::keys(&v);
            }
            continue;
        }
        let (program, args) = apps::command(&r);
        // a program looks for its files in its own folder
        let dir = std::path::Path::new(&program).parent().map(|p| p.to_string_lossy().into_owned()).filter(|d| std::path::Path::new(d).is_dir()).unwrap_or_default();
        unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(program), &HSTRING::from(args), &HSTRING::from(dir), SW_SHOWNORMAL) };
    }
}

/// Opens the settings of one icon; the main dock runs the settings window
fn edit_icon(key: &str) {
    if main_dock().is_some() {
        return settings();
    }
    panel::edit_icon(key);
}

/// A mouse action chosen by the user
fn perform(hwnd: HWND, action: &str, item: usize) {
    let Some(Some((key, windows, launch))) = with(|d| d.items.get(item).map(|i| (i.key.clone(), i.windows.clone(), i.launch.clone()))) else { return };
    match action {
        "new" => if !launch.is_empty() && (!launch.starts_with('@') || launch.starts_with(apps::BUTTON)) && apps::members(&launch).is_none() { start(&launch) },
        "minimize" => windows.iter().for_each(|w| unsafe { let _ = ShowWindowAsync(HWND(*w as _), SW_MINIMIZE); }),
        "close" => windows.iter().for_each(|w| unsafe { let _ = PostMessageW(Some(HWND(*w as _)), WM_CLOSE, WPARAM(0), LPARAM(0)); }),
        "menu" => {
            let Some((e, b)) = with(|d| (d.error.clone(), d.cfg.hide_taskbar.then_some(d.show_bar))) else { return };
            menu(hwnd, Some((windows, launch, key)), e, b);
        }
        "search" => {
            if let Some((c, s, t)) = with(|d| (d.cfg.clone(), d.scale, d.test)) {
                tools::run(0, &c, s, t);
            }
        }
        "settings" => settings(),
        b if b.starts_with(apps::BUTTON) => start(b),
        _ => {}
    }
}

/// The action that the user gave to a mouse button on this element
fn chosen(x: i32, y: i32, f: fn(&config::Own) -> &String) -> Option<(usize, String)> {
    with(|d| d.slot(x, y).and_then(|i| d.cfg.own(&d.items[i].key).map(|o| (i, f(o).clone()))).filter(|a| !a.1.is_empty())).flatten()
}

/// Click: launch, show, minimize the active one or go to the app's next window.
fn click(windows: &[isize], launch: &str) {
    let active = unsafe { GetForegroundWindow() }.0 as isize;
    let h = |i: isize| HWND(i as _);
    match windows.iter().position(|w| *w == active) {
        _ if windows.is_empty() => start(launch),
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

/// A menu at the cursor; returns the number of the chosen item. A hidden dock waits with hiding until it closes.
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

/// List of the newest files in a folder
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
        // Windows itself asks for confirmation
        2 => unsafe {
            let _ = SHEmptyRecycleBinW(Some(hwnd), None, 0);
            with(|d| d.ticks = 0);
        },
        _ => {}
    }
}

/// The menu under the Windows logo, like in the Start menu: (icon, name, command for `tools::power`)
const POWER: [(&str, &str, usize); 4] = [("\u{E72E}", "Zablokuj", 0), ("\u{E708}", "Uśpij", 1), ("\u{E7E8}", "Zamknij", 3), ("\u{E72C}", "Uruchom ponownie", 2)];

/// A menu row with an icon
struct Row {
    glyph: &'static str,
    /// the app whose icon to show instead of a symbol
    icon: String,
    name: String,
    /// dot: the app has an open window
    open: bool,
}
impl Row {
    fn new(glyph: &'static str, name: &str) -> Self {
        Self { glyph, icon: String::new(), name: lang::message(name), open: false }
    }
}
thread_local!(static ROWS: RefCell<Vec<Row>> = const { RefCell::new(vec![]) });

/// A menu opened above a dock icon. Returns the row number, starting from 0.
fn icon_menu(hwnd: HWND, item: usize, rows: Vec<Row>) -> Option<usize> {
    let (x, y, edge, back) = with(|d| {
        let size = d.cfg.icon_size * d.scale * d.cfg.magnification;
        let p = d.items.get(item)?.x;
        let ((ix, iy), gap) = (d.place(p, size), 8.0 * d.scale);
        let (x, y) = match d.edge() {
            Edge::Bottom => (p, iy.min(d.body.1) - gap),
            Edge::Left => ((ix + size).max(d.body.0 + d.body.2) + gap, p),
            Edge::Right => (ix.min(d.body.0) - gap, p),
        };
        d.menu = true;
        d.set_hover(None);
        Some((d.pos.x + x as i32, d.pos.y + y as i32, d.edge(), color(&d.cfg.background, 255)))
    })??;
    let n = rows.len();
    ROWS.with(|r| *r.borrow_mut() = rows);
    unsafe {
        let brush = CreateSolidBrush(tools::bgr(back));
        let mut cmd = 0;
        if let Ok(m) = CreatePopupMenu() {
            // the rows are drawn by `menu_row`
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
            c.fill(-9.0, -9.0, wf + 18.0, hf + 18.0, 0.0, color(&cfg.background, 255));
            if r.itemState.0 & ODS_SELECTED.0 != 0 {
                c.fill(4.0 * s, 2.0 * s, wf - 8.0 * s, hf - 4.0 * s, 6.0 * s, color(&cfg.text, 34));
            }
            match d.icons.get(&row.icon) {
                Some(Some(i)) => c.image(i, 14.0 * s, (hf - 24.0 * s) / 2.0, 24.0 * s),
                _ => c.glyph(row.glyph, 12.0 * s, 0.0, 26.0 * s, hf, 16.0 * s, color(&cfg.text, 255)),
            }
            c.label(&row.name, 50.0 * s, 0.0, wf - 70.0 * s, hf, 14.0 * s, false, color(&cfg.text, 255));
            if row.open {
                c.fill(wf - 18.0 * s, hf / 2.0 - 3.0 * s, 6.0 * s, 6.0 * s, 3.0 * s, color(&cfg.accent, 255));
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

/// As in Windows, it works without an extra question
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

/// Remembers the window layout or restores it; the main dock does this
fn layout(save: bool) {
    if let Some(main) = main_dock() {
        unsafe { let _ = PostMessageW(Some(main), LAYOUT, WPARAM(save as usize), LPARAM(0)); }
        return;
    }
    let Some((c, s, test, old)) = with(|d| (d.cfg.clone(), d.scale, d.test, d.windows.clone())) else { return };
    let windows = apps::windows(&old);
    let say = |t: &str| notice::show(&lang::message(t), "", &c.accent, &c, s, 3500, test);
    if save {
        return match places::save(&c.profile, &windows) {
            Ok(n) => say(&format!("Zapamiętano układ, okna: {n}")),
            Err(e) => say(&e),
        };
    }
    let list = places::load(&c.profile);
    if list.is_empty() {
        return say("Najpierw ustaw okna i zapamiętaj ich układ");
    }
    let (job, run) = places::plan(list, &windows);
    let pins = with(|d| { d.placing = Some(job); d.pins.clone() }).unwrap_or_default();
    for app in run {
        // a shortcut from the dock survives an app update, a path to the file doesn't always
        let pin = pins.iter().flat_map(|p| if p.parts.is_empty() { std::slice::from_ref(p) } else { &p.parts[..] }).find(|p| same_app(&app, &p.target));
        match pin {
            Some(p) => open(&p.launch),
            None if app.starts_with("shell:") || std::path::Path::new(&app).exists() => open(&app),
            None => {}
        }
    }
}

/// A game or time of day: turns on the chosen profile and then brings back the previous one
fn auto_profile() {
    let Some((want, mut raw)) = with(|d| (d.wanted.clone().flatten(), d.raw.clone())) else { return };
    let e = raw.extras.clone();
    match want {
        Some(p) if raw.profile != p => {
            if !profiles::list().contains(&p) {
                return;
            }
            if e.previous_profile.is_empty() {
                // a layout without a profile also needs somewhere to return to
                if raw.profile.is_empty() {
                    match profiles::create(tr("Zwykły"), &raw) {
                        Ok(c) => raw = c,
                        Err(_) => return,
                    }
                }
                raw.extras.previous_profile = raw.profile.clone();
            }
            with(|d| d.raw = raw);
            switch_profile(&p);
        }
        None if !e.previous_profile.is_empty() => {
            let auto = raw.profile == e.games_profile || raw.profile == e.hours_profile;
            raw.extras.previous_profile.clear();
            with(|d| d.raw = raw.clone());
            // a profile changed by hand in the meantime stays
            if auto && raw.profile != e.previous_profile {
                switch_profile(&e.previous_profile);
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

/// The main dock runs the settings window; the second one only asks for it.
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
            notice::show(&lang::message(&format!("Profil: {name}")), "", &look.accent, &look, s, 2500, test);
            if look.extras.layout_with_profile && !places::load(name).is_empty() {
                layout(false);
            }
        }
        Err(e) => notice::show(&lang::message(&e), "", &c.accent, &c, s, 6000, test),
    }
}

/// `item` = windows, what it launches and its place in the order
fn menu(hwnd: HWND, item: Option<(Vec<isize>, String, String)>, error: Option<String>, bar: Option<bool>) {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        if let Some(e) = error {
            let _ = AppendMenuW(m, MF_GRAYED, 0, &lang::wide(&format!("Błąd w dock.toml: {}", e.lines().next().unwrap_or(""))));
        }
        if let Some((w, launch, key)) = &item {
            let group = apps::members(launch).is_some();
            if group {
                let _ = AppendMenuW(m, MF_STRING, MENU_SPLIT, &lang::wide("Rozdziel grupę"));
            } else if !launch.is_empty() && (!launch.starts_with('@') || launch.starts_with(apps::BUTTON)) {
                let _ = AppendMenuW(m, MF_STRING, MENU_NEW, &if launch.starts_with(apps::BUTTON) { lang::wide("Uruchom") } else { lang::wide("Otwórz nowe okno") });
            }
            if !key.starts_with(apps::LINE) && !key.starts_with(apps::SPACE) && main_dock().is_none() {
                let _ = AppendMenuW(m, MF_STRING, MENU_OWN, &lang::wide("Zmień ikonę i działanie"));
            }
            if !w.is_empty() {
                let _ = AppendMenuW(m, MF_STRING, MENU_CLOSE, &if w.len() > 1 { lang::wide("Zamknij wszystkie okna") } else { lang::wide("Zamknij okno") });
            }
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        }
        if let Some(shown) = bar {
            let _ = AppendMenuW(m, MF_STRING, MENU_BAR, &if shown { lang::wide("Schowaj pasek Windows") } else { lang::wide("Pokaż pasek Windows") });
        }
        let names = profiles::list();
        let now = with(|d| d.cfg.profile.clone()).unwrap_or_default();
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
            (MENU_NEW, Some((_, l, _))) => start(&l),
            (MENU_OWN, Some((_, _, k))) => edit_icon(&k),
            (MENU_CLOSE, Some((w, ..))) => w.iter().for_each(|w| { let _ = PostMessageW(Some(HWND(*w as _)), WM_CLOSE, WPARAM(0), LPARAM(0)); }),
            (MENU_SPLIT, Some((_, l, _))) => split_group(&l),
            (MENU_EDIT, _) => settings(),
            (n, _) if n >= MENU_PROFILE => switch_profile(&names[n - MENU_PROFILE]),
            (MENU_BAR, _) => toggle_bar(0),
            (MENU_QUIT, _) => quit(),
            _ => {}
        }
    }
}

/// Apps from a group return to the dock in its place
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
        let c = Config { pinned: split(&d.raw.pinned, group), ..d.raw.clone() };
        let _ = config::save(&c);
        let list = c.pinned.clone();
        // the second dock will load the change from the file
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
        // in a test the cursor is not over the dock, so only the test itself reports that it left
        WM_MOUSELEAVE => { with(|d| if !d.test || wp.0 == 1 { d.set_hover(None) }); }
        WM_LBUTTONDOWN => {
            if with(|d| { d.press = d.slot(x, y).map(|i| (i, d.along(x, y).0)); d.press.is_some() }) == Some(true) {
                SetCapture(hwnd);
            }
        }
        WM_CAPTURECHANGED => {
            // dragging was interrupted, e.g. by Alt+Tab: the order returns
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
            let turn = (wp.0 >> 16) as i16 as i32 / 120;
            if let Some((i, a)) = chosen(p.x, p.y, |o| &o.wheel) {
                match a.as_str() {
                    "volume" => {
                        live::change_volume(turn);
                        with(|d| d.refresh_live());
                    }
                    "windows" => {
                        let w = with(|d| d.items.get(i).map(|i| i.windows.clone())).flatten().unwrap_or_default();
                        if !w.is_empty() && turn != 0 {
                            let now = GetForegroundWindow().0 as isize;
                            let next = w.iter().position(|h| *h == now).map_or(0, |n| (n as i32 - turn.signum()).rem_euclid(w.len() as i32) as usize);
                            activate(w[next]);
                        }
                    }
                    _ => {}
                }
            } else if matches!(with(|d| d.widget_at(p.x, p.y).and_then(|w| w.0.live)), Some(Some(Live::Volume | Live::Music))) {
                live::change_volume((wp.0 >> 16) as i16 as i32 / 120);
                with(|d| d.refresh_live());
            } else if with(|d| d.hit(p.x, p.y).is_some_and(|i| d.items[i].kind == Kind::Timer)) == Some(true) {
                auto::change_timer((wp.0 >> 16) as i16 as i64 / 120);
                with(|d| d.refresh());
            }
        }
        // actions outside `with`, because they may cause further messages themselves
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
            if let Some((i, a)) = if msg == WM_LBUTTONUP { chosen(x, y, |o| &o.click) } else { chosen(x, y, |o| &o.middle) } {
                perform(hwnd, &a, i);
            } else if let Some((k, w, l, list)) = with(|d| d.hit(x, y).map(|i| (d.items[i].kind, d.items[i].windows.clone(), d.items[i].launch.clone(), d.cfg.extras.folder_list))).flatten() {
                match k {
                    Kind::Folder if list && msg == WM_LBUTTONUP => folder_menu(hwnd, &l),
                    Kind::Bin => open("shell:RecycleBinFolder"),
                    Kind::Tray => toggle_bar(6),
                    Kind::Docko => settings(),
                    Kind::Windows if places::load(&with(|d| d.cfg.profile.clone()).unwrap_or_default()).is_empty() => if let Some(Some(i)) = with(|d| d.hit(x, y)) { windows_menu(hwnd, i) },
                    Kind::Windows => layout(false),
                    Kind::Start | Kind::Group | Kind::Timer => {
                        if let Some(Some(i)) = with(|d| d.hit(x, y)) {
                            match k { Kind::Start => power_menu(hwnd, i), Kind::Group => group_menu(hwnd, i), _ => timer_menu(hwnd, i) }
                        }
                    }
                    _ if msg == WM_MBUTTONUP => start(&l),
                    _ => click(&w, &l),
                }
            } else if let Some((k, link, next)) = with(|d| d.widget_at(x, y).map(|(w, p)| (w.live, w.widget.link.clone(), !d.vertical() && p > w.w - widgets::NEXT * d.scale))).flatten() {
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
        WM_RBUTTONUP if chosen(x, y, |o| &o.right).is_some() => {
            preview::close();
            if let Some((i, a)) = chosen(x, y, |o| &o.right) {
                perform(hwnd, &a, i);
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
            if let Some((i, e, b)) = with(|d| (d.slot(x, y).filter(|i| !matches!(d.items[*i].kind, Kind::Tray | Kind::Docko | Kind::Line | Kind::Space)).map(|i| (d.items[i].windows.clone(), d.items[i].launch.clone(), d.items[i].key.clone())), d.error.clone(), d.cfg.hide_taskbar.then_some(d.show_bar))) {
                menu(hwnd, i, e, b);
            }
        }
        // starting the program a second time opens the settings
        WM_APP => settings(),
        QUIT => PostQuitMessage(0),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => { with(|d| { d.scale = scale(d.monitor); let c = d.raw.clone(); d.set(c); d.icons.clear(); d.arrange(); d.paint(); d.extras(false) }); }
        // signing out or shutting down the system
        WM_ENDSESSION if wp.0 != 0 && with(|d| d.second.is_none()) == Some(true) => {
            topbar::close();
            taskbar::restore()
        }
        WM_DESTROY => PostQuitMessage(0),
        // the app flashes on the taskbar, so it is calling the user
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
        if args.get(1).is_some_and(|a| a == "--galeria") {
            lang::init();
            gallery::run();
            return Ok(());
        }
        if args.get(1).is_some_and(|a| a == "--aktualizacja") {
            lang::init();
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            update::run(args.iter().any(|a| a == "teraz"), args.iter().any(|a| a == "--zgoda"));
            return Ok(());
        }
        if let Some(a) = args.get(1).filter(|a| [setup::PLACE, setup::REMOVE].contains(&a.as_str())) {
            let _ = windows::Win32::System::LibraryLoader::SetDefaultDllDirectories(windows::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32);
            lang::init();
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let r = if a == setup::PLACE { setup::place() } else { setup::remove() };
            let bad = r.is_err();
            setup::failed(r);
            std::process::exit(bad as i32);
        }
        let exe = std::env::current_exe().map(|e| e.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()).unwrap_or_default();
        let (install, remove) = (exe.contains("setup") || exe.contains("instalator") || args.iter().any(|a| a == "--instaluj"), args.iter().any(|a| a == "--odinstaluj"));
        if install || remove {
            lang::init();
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let quiet = args.iter().any(|a| a == "--cicho");
            setup::failed(if remove { setup::uninstall(quiet) } else { setup::install(quiet) });
            return Ok(());
        }
        // second dock: --monitor number main_dock_window
        // or an additional one: --monitor @profile main_dock_window
        let extra = args.iter().position(|a| a == "--monitor").and_then(|i| args.get(i + 1)?.strip_prefix('@').map(String::from));
        let second = args.iter().position(|a| a == "--monitor").and_then(|i| Some((args.get(i + 1)?.parse::<usize>().ok().or(extra.as_ref().map(|_| usize::MAX))?, HWND(args.get(i + 2)?.parse::<isize>().ok()? as _))));
        let test = args.iter().any(|a| a == "--test" || a.starts_with("--zrzut"));
        if args.get(1).is_some_and(|a| a == "--narzedzie") {
            lang::init();
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            draw::init();
            tools::main(args.get(2).map_or("", |a| a), test);
            return Ok(());
        }
        let logon = args.get(1).is_some_and(|a| a == setup::LOGON);
        if logon {
            setup::wait_for_taskbar();
        }
        if second.is_none() && !test && FindWindowW(w!("DockPrototyp"), None).is_err() {
            lang::init();
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if setup::offer_move() {
                return Ok(());
            }
            if let Err(e) = setup::settle() {
                setup::failed(Err(e));
                return Ok(());
            }
        }
        let _m = CreateMutexW(None, false, if test { w!("dock-prototyp-test") } else { w!("dock-prototyp") })?;
        if second.is_none() && GetLastError() == ERROR_ALREADY_EXISTS {
            // the user was faster than Windows and doesn't expect the settings
            if logon {
                return Ok(());
            }
            if let Ok(h) = FindWindowW(w!("DockPrototyp"), None) {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = PostMessageW(Some(h), WM_APP, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
        // now this is the only main dock, and nothing has read the user's files yet
        if second.is_none() {
            names::rename_files(&config::home());
            if !test {
                setup::faster_start();
            }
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
        editor::register(module.into());
        preview::register(module.into());
        notice::register(module.into());
        clip::register(module.into());
        let primary = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let monitor = second.and_then(|(n, _)| monitors().get(n).copied()).unwrap_or(primary);
        let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class.lpszClassName, w!("Docko"), WS_POPUP, 0, 0, 1, 1, None, None, Some(module.into()), None)?;
        let mut d = Dock {
            hwnd, raw: Config::default(), cfg: Config::default(), error: None, stamp: None, pins: vec![], windows: vec![], items: vec![], icons: HashMap::new(), canvas: Canvas::new(1, 1),
            pos: POINT::default(), body: (0.0, 0.0, 1.0, 1.0), clock_w: 0.0, widgets: vec![], widget_stamp: vec![], sys: Default::default(), widget_tick: 0, scale: scale(monitor), hover: None, active: 0, clock: Default::default(), hidden: false, covered: false, peek: false, away: 0, slide: 0.0, menu: false,
            second, extra, children: vec![], bounce: None, back: None, monitor, press: None, drag: None, bin_full: false, ticks: 0, bar_left: 0,
            test, show_bar: false, reserve: !test || args.iter().any(|a| a == "--rezerwuj"), icon_px: 0, drawn: Default::default(), dragging: false, snapshot: args.get(1).is_some_and(|a| a.starts_with("--zrzut")), area: RECT::default(), busy: [false; config::KEYS],
            fresh: false, calls: vec![], badges: vec![], timer: None, game: None, wanted: None, placing: None,
        };
        if !d.snapshot && d.second.is_none() && taskbar::left_hidden() {
            taskbar::guard();
        }
        d.refresh();
        d.paint();
        // --zrzut file.png: saves a picture of the dock alone and exits (for checking the look)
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
            if panel::field_key(&m) || editor::key(&m) {
                continue;
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        let _ = UnhookWinEvent(hook);
        blur::close();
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

    /// Real but invisible windows (layered, with no content set) on the main screen.
    unsafe fn window(style: WINDOW_STYLE) -> HWND {
        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        CreateWindowExW(ex, w!("Static"), w!("dock test"), style | WS_VISIBLE, 0, 0, w, h, None, None, None, None).unwrap()
    }

    #[test]
    fn only_borderless_windows_are_full_screen() {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            // an ordinary app, an app with its own title bar, a game, a maximized borderless game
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

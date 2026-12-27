//! Dock widgets: .toml files in the `widgets` folder. They are only descriptions, with no commands to run,
//! so that someone else's widget from a theme can't do anything on the computer.
use crate::config::{color, Config};
use crate::draw::Canvas;
use crate::lang::{polish, tr};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;
use windows::core::w;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::{Power::*, SystemInformation::*, Threading::GetSystemTimes};

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Widget {
    #[serde(alias = "nazwa")]
    pub name: String,
    /// character code from the Segoe Fluent Icons font, e.g. E950
    #[serde(alias = "ikona")]
    pub icon: String,
    #[serde(alias = "tekst")]
    pub text: String,
    #[serde(alias = "opis")]
    pub caption: String,
    /// progress bar: cpu, ram, disk, battery or nothing
    #[serde(alias = "pasek", deserialize_with = "crate::names::choice")]
    pub bar: String,
    /// an https:// or ms-settings: address
    #[serde(alias = "klik")]
    pub link: String,
    /// up to two more lines under the caption
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<String>,
    /// percent; 0 = the usual size
    #[serde(skip_serializing_if = "zero")]
    pub size: u32,
    /// color of the icon, bar and chart; empty = the accent
    #[serde(skip_serializing_if = "String::is_empty")]
    pub color: String,
    /// history of the last minutes: cpu, ram, net_down, net_up or nothing
    #[serde(skip_serializing_if = "String::is_empty")]
    pub chart: String,
}

fn zero(n: &u32) -> bool {
    *n == 0
}

pub const DAYS: [&str; 7] = ["niedziela", "poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota"];

/// Data to insert in the text: (how to write it, what it means)
pub const VARS: [(&str, &str); 12] = [
    ("{cpu}", "CPU %"), ("{ram}", "Pamięć %"), ("{ram_gb}", "Pamięć GB"), ("{disk_free}", "Wolne GB"), ("{battery}", "Bateria %"),
    ("{time}", "Godzina"), ("{day}", "Dzień"), ("{week}", "Tydzień"), ("{uptime}", "Od startu"), ("{days_until:01-01}", "Dni do"),
    ("{net_down}", "Pobieranie"), ("{net_up}", "Wysyłanie"),
];
pub const CHARTS: [(&str, &str); 5] = [("Brak", ""), ("CPU", "cpu"), ("RAM", "ram"), ("Sieć ↓", "net_down"), ("Sieć ↑", "net_up")];
pub const BARS: [(&str, &str); 5] = [("Brak", ""), ("CPU", "cpu"), ("RAM", "ram"), ("Dysk", "disk"), ("Bateria", "battery")];
pub const ICONS: [&str; 16] = ["E9D9", "E950", "EDA2", "E83F", "E787", "E823", "E70B", "E734", "EB51", "E945", "E7FC", "E774", "E8D6", "E753", "E716", ""];

impl Widget {
    fn new(name: &str, icon: &str, text: &str, caption: &str, bar: &str, link: &str) -> Self {
        Self { name: name.into(), icon: icon.into(), text: text.into(), caption: caption.into(), bar: bar.into(), link: link.into(), ..Default::default() }
    }

    /// Limits and checks; also used for widgets from other people.
    pub fn checked(mut self) -> Result<Self, String> {
        for (s, n) in [(&mut self.name, 40), (&mut self.icon, 8), (&mut self.text, 120), (&mut self.caption, 120), (&mut self.bar, 10), (&mut self.link, 300)] {
            *s = s.chars().filter(|c| !c.is_control()).take(n).collect::<String>().trim().to_string();
        }
        self.more = self.more.iter().map(|s| s.chars().filter(|c| !c.is_control()).take(120).collect::<String>().trim().to_string()).filter(|s| !s.is_empty()).take(2).collect();
        self.size = if [0, 100].contains(&self.size) { 0 } else { self.size.clamp(70, 160) };
        if !crate::config::is_color(&self.color) {
            self.color.clear();
        }
        if !CHARTS.iter().any(|c| c.1 == self.chart) {
            self.chart.clear();
        }
        (self.text, self.caption) = (crate::names::data(&self.text), crate::names::data(&self.caption));
        if self.name.is_empty() {
            return Err("Wpisz nazwę widżetu".into());
        }
        if self.text.is_empty() && self.caption.is_empty() {
            return Err("Wpisz tekst albo podpis".into());
        }
        if !self.link.is_empty() && !safe_link(&self.link) {
            return Err("Odnośnik musi zaczynać się od https:// albo ms-settings:".into());
        }
        Ok(self)
    }

    pub fn glyph(&self) -> String {
        u32::from_str_radix(&self.icon, 16).ok().filter(|c| (0xE000..0xF900).contains(c)).and_then(char::from_u32).map(String::from).unwrap_or_default()
    }
}

pub fn safe_link(s: &str) -> bool {
    let l = s.to_lowercase();
    ["https://", "http://", "ms-settings:"].iter().any(|p| l.starts_with(p)) && !s.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"')
}

fn dir() -> PathBuf {
    folder("widgets")
}

pub fn folder(name: &str) -> PathBuf {
    crate::config::home().join(name)
}

/// no profile name can produce "_"
pub const NO_PROFILE: &str = "_no-profile";

/// A separate file for each profile
pub fn per_profile(dir: &str, profile: &str) -> PathBuf {
    folder(dir).join(format!("{}.toml", if profile.is_empty() { NO_PROFILE.into() } else { slug(profile) }))
}

/// A safe file name from a name typed by a person
pub fn slug(s: &str) -> String {
    let t: String = s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).take(40).collect();
    let t = t.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    let reserved = ["con", "prn", "aux", "nul"].contains(&t.as_str()) || (t.len() == 4 && (t.starts_with("com") || t.starts_with("lpt")));
    if t.is_empty() || reserved { format!("plik-{t}").trim_end_matches('-').into() } else { t }
}

/// A free file name in the folder
pub fn free(dir: &std::path::Path, name: &str) -> String {
    let base = slug(name);
    (1..).map(|i| if i == 1 { base.clone() } else { format!("{base}-{i}") }).find(|n| !dir.join(format!("{n}.toml")).exists()).unwrap()
}

fn file(id: &str) -> Option<PathBuf> {
    // a name from the settings file must not lead outside the folder
    (id == slug(id)).then(|| dir().join(format!("{id}.toml")))
}

pub fn load(id: &str) -> Option<Widget> {
    let w = parse(&std::fs::read_to_string(file(id)?).ok()?)?;
    if [&w.text, &w.caption, &w.chart].into_iter().chain(&w.more).any(|t| t.contains("net_")) {
        NET.store(true, Ordering::Relaxed);
    }
    Some(w)
}

/// some widget shows the network transfer; otherwise it isn't read
static NET: AtomicBool = AtomicBool::new(false);

/// Bytes received and sent by the network cards since Windows started
fn traffic() -> Option<(u64, u64)> {
    use windows::Win32::NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp};
    unsafe {
        let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut t).0 != 0 || t.is_null() {
            return None;
        }
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        // real cards only: the same data also passes through virtual ones
        let sum = rows.iter().filter(|r| r.InterfaceAndOperStatusFlags._bitfield & 1 != 0 && r.OperStatus == IfOperStatusUp).fold((0u64, 0u64), |s, r| (s.0 + r.InOctets, s.1 + r.OutOctets));
        FreeMibTable(t as _);
        Some(sum)
    }
}

fn speed(bytes: f32) -> String {
    if bytes < 1_048_576.0 { format!("{:.0} KB/s", bytes / 1024.0) } else { format!("{:.1} MB/s", bytes / 1_048_576.0).replace('.', if polish() { "," } else { "." }) }
}

/// Free space on another drive, in GB
fn free_on(drive: &str) -> Option<u64> {
    let l = drive.chars().next().filter(|c| c.is_ascii_alphabetic() && drive.len() == 1)?;
    let root = windows::core::HSTRING::from(format!("{l}:\\"));
    let mut free = 0u64;
    unsafe {
        // a network drive could stop the dock for many seconds
        (matches!(windows::Win32::Storage::FileSystem::GetDriveTypeW(&root), 2 | 3) && GetDiskFreeSpaceExW(&root, Some(&mut free), None, None).is_ok()).then_some(free >> 30)
    }
}

pub fn parse(text: &str) -> Option<Widget> {
    toml::from_str::<Widget>(text).ok()?.checked().ok().map(|w| sample(&w, false))
}

/// Sample widgets are English in their files, but inside the program every built-in text is Polish and gets translated
/// when shown. A widget that the user has changed stays as it is.
fn sample(w: &Widget, to_file: bool) -> Widget {
    let english = |e: &Widget| Widget { name: crate::lang::english(&e.name).into(), text: crate::lang::english(&e.text).into(), caption: crate::lang::english(&e.caption).into(), ..e.clone() };
    let texts = |w: &Widget| (w.name.clone(), w.text.clone(), w.caption.clone());
    for (_, pl) in examples() {
        let en = english(&pl);
        let (from, to) = if to_file { (pl, en) } else { (en, pl) };
        if texts(w) == texts(&from) {
            return Widget { name: to.name, text: to.text, caption: to.caption, ..w.clone() };
        }
    }
    w.clone()
}

/// Saves an unchanged sample widget again, with English texts
pub fn refresh(path: &std::path::Path) {
    let Some(w) = std::fs::read_to_string(path).ok().and_then(|t| parse(&t)) else { return };
    if examples().iter().any(|e| (&e.1.name, &e.1.text, &e.1.caption, &e.1.icon, &e.1.link) == (&w.name, &w.text, &w.caption, &w.icon, &w.link)) {
        if let Ok(t) = toml::to_string(&sample(&w, true)) {
            let _ = std::fs::write(path, t);
        }
    }
}

pub fn stamp(ids: &[String]) -> Vec<Option<SystemTime>> {
    ids.iter().map(|i| std::fs::metadata(file(i)?).and_then(|m| m.modified()).ok()).collect()
}

/// All widgets from the folder; sample ones are created on first use.
pub fn all() -> Vec<(String, Widget)> {
    if !dir().exists() {
        for (id, w) in examples() {
            let _ = save(Some(id), &w);
        }
    }
    let mut v: Vec<_> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.path().extension().is_some_and(|x| x == "toml").then(|| e.path().file_stem().map(|s| s.to_string_lossy().into_owned())).flatten())
        .filter_map(|id| load(&id).map(|w| (id, w)))
        .collect();
    v.sort_by_key(|(_, w)| w.name.to_lowercase());
    v
}

pub fn save(id: Option<&str>, w: &Widget) -> Result<String, String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let id = id.map_or_else(|| free(&dir(), &w.name), String::from);
    let text = toml::to_string(&sample(w, true)).map_err(|e| e.to_string())?;
    std::fs::write(file(&id).ok_or("zła nazwa")?, text).map_err(|e| e.to_string())?;
    Ok(id)
}

pub fn delete(id: &str) {
    if let Some(f) = file(id) {
        let _ = std::fs::remove_file(f);
    }
}

/// Adds a widget from a theme; an identical existing one is used again.
pub fn adopt(w: &Widget) -> Result<String, String> {
    match all().into_iter().find(|(_, o)| o == w) {
        Some((id, _)) => Ok(id),
        None => save(None, w),
    }
}

fn examples() -> [(&'static str, Widget); 8] {
    [
        ("cpu", Widget::new("Procesor", "E9D9", "{cpu}%", "Procesor", "cpu", "")),
        ("memory", Widget::new("Pamięć", "E950", "{ram}%", "{ram_gb} GB", "ram", "")),
        ("disk", Widget::new("Dysk C", "EDA2", "{disk_free} GB", "wolne na C", "disk", "ms-settings:storagesense")),
        ("battery", Widget::new("Bateria", "E83F", "{battery}%", "Bateria", "battery", "ms-settings:batterysaver")),
        ("week", Widget::new("Tydzień", "E787", "{day}", "tydzień {week}", "", "")),
        ("new-year", Widget::new("Do Nowego Roku", "E734", "{days_until:01-01} dni", "do Nowego Roku", "", "")),
        ("network", Widget { chart: "net_down".into(), ..Widget::new("Sieć", "E839", "{net_down}", "{net_up}", "", "") }),
        ("uptime", Widget::new("Czas pracy", "E823", "{uptime}", "od włączenia", "", "")),
    ]
}

/// Days since 1970-01-01 (Gregorian calendar)
pub fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

/// ISO week: it belongs to the year that contains its Thursday
fn week(y: i64, m: i64, d: i64) -> i64 {
    let n = days(y, m, d);
    let thursday = n - (n + 3).rem_euclid(7) + 3;
    let year = (y - 1..=y + 1).rev().find(|y| days(*y, 1, 1) <= thursday).unwrap_or(y);
    (thursday - days(year, 1, 1)) / 7 + 1
}

/// "YYYY-MM-DD", or "MM-DD" for every year
fn until(date: &str, (y, m, d): (i64, i64, i64)) -> Option<i64> {
    let p: Vec<i64> = date.split('-').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let ok = |m: i64, d: i64| (1..=12).contains(&m) && (1..=31).contains(&d);
    let today = days(y, m, d);
    match p[..] {
        [a, b, c] if ok(b, c) && (1..10_000).contains(&a) => Some(days(a, b, c) - today),
        [b, c] if ok(b, c) => (0..2).map(|i| days(y + i, b, c) - today).find(|n| *n >= 0),
        _ => None,
    }
}

/// Built-in dock widgets that do something when clicked
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Live {
    Music,
    Volume,
    Weather,
    Event,
}

/// Data for them; empty when the widget is off
#[derive(Default)]
pub struct LiveData {
    pub track: Option<crate::live::Track>,
    pub volume: Option<(u32, bool)>,
    /// (temperature, description, icon)
    pub weather: (String, String, String),
    /// (name, when)
    pub event: Option<(String, String)>,
}

/// System readings, refreshed every two seconds
#[derive(Default)]
pub struct System {
    pub last: u64,
    times: (u64, u64),
    cpu: u32,
    ram: u32,
    ram_gb: f64,
    disk_free: u64,
    disk: u32,
    battery: Option<u32>,
    /// bytes received, sent and when they were read
    traffic: Option<(u64, u64, u64)>,
    /// bytes per second
    net: (f32, f32),
    /// cpu, ram, received, sent: the last minutes
    past: [Vec<f32>; 4],
    /// year, month, day, hour, minute, day of the week
    pub now: (i64, i64, i64, i64, i64, usize),
    pub live: LiveData,
}

impl System {
    /// true = a new reading
    pub fn update(&mut self) -> bool {
        unsafe {
            let tick = GetTickCount64();
            if self.last != 0 && tick - self.last < 1900 {
                return false;
            }
            self.last = tick;
            if NET.load(Ordering::Relaxed) {
                if let Some((down, up)) = traffic() {
                    if let Some((d, u, t)) = self.traffic {
                        let k = 1000.0 / (tick - t).max(1) as f32;
                        self.net = (down.saturating_sub(d) as f32 * k, up.saturating_sub(u) as f32 * k);
                    }
                    self.traffic = Some((down, up, tick));
                }
            }
            let mut f = [FILETIME::default(); 3];
            let [i, k, u] = &mut f;
            let _ = GetSystemTimes(Some(i), Some(k), Some(u));
            let [idle, kernel, user] = f.map(|t| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64);
            // kernel time includes idle time
            let (busy, total) = ((kernel + user).saturating_sub(idle), kernel + user);
            if self.times.1 != 0 && total > self.times.1 {
                self.cpu = (busy.saturating_sub(self.times.0) * 100 / (total - self.times.1)).min(100) as u32;
            }
            self.times = (busy, total);
            let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            let _ = GlobalMemoryStatusEx(&mut m);
            self.ram = m.dwMemoryLoad;
            self.ram_gb = m.ullTotalPhys.saturating_sub(m.ullAvailPhys) as f64 / (1u64 << 30) as f64;
            let (mut free, mut all) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(w!("C:\\"), Some(&mut free), Some(&mut all), None).is_ok() && all > 0 {
                self.disk_free = free >> 30;
                self.disk = ((all - free) * 100 / all) as u32;
            }
            let now = [self.cpu as f32 / 100.0, self.ram as f32 / 100.0, self.net.0, self.net.1];
            for (v, n) in self.past.iter_mut().zip(now) {
                v.push(n);
                v.drain(..v.len().saturating_sub(PAST));
            }
            let mut p = SYSTEM_POWER_STATUS::default();
            let _ = GetSystemPowerStatus(&mut p);
            self.battery = (p.BatteryLifePercent <= 100).then_some(p.BatteryLifePercent as u32);
            let t = GetLocalTime();
            self.now = (t.wYear as i64, t.wMonth as i64, t.wDay as i64, t.wHour as i64, t.wMinute as i64, t.wDayOfWeek as usize % 7);
            true
        }
    }

    pub fn bar(&self, name: &str) -> Option<f32> {
        let v = match name {
            "cpu" => self.cpu,
            "ram" => self.ram,
            "disk" => self.disk,
            "battery" => self.battery.unwrap_or(0),
            _ => return None,
        };
        Some(v as f32 / 100.0)
    }

    /// Points of a chart, 0-1; the network is shown relative to its highest moment
    fn chart(&self, name: &str) -> Vec<f32> {
        let Some(i) = ["cpu", "ram", "net_down", "net_up"].iter().position(|n| *n == name) else { return vec![] };
        let top = if i < 2 { 1.0 } else { self.past[i].iter().fold(65_536f32, |a, b| a.max(*b)) };
        self.past[i].iter().map(|v| v / top).collect()
    }

    fn value(&self, name: &str) -> Option<String> {
        let (y, m, d, h, min, wd) = self.now;
        Some(match name {
            "cpu" => self.cpu.to_string(),
            "ram" => self.ram.to_string(),
            "ram_gb" => format!("{:.1}", self.ram_gb).replace('.', if polish() { "," } else { "." }),
            "disk" => self.disk.to_string(),
            "disk_free" => self.disk_free.to_string(),
            "battery" => self.battery.map_or("–".into(), |b| b.to_string()),
            "time" => format!("{h:02}:{min:02}"),
            "date" => format!("{d}.{m:02}"),
            "day" => tr(DAYS[wd]).into(),
            "week" => week(y, m, d).to_string(),
            "uptime" => {
                let s = self.last / 60_000;
                if s >= 1440 { format!("{} d {} h", s / 1440, s / 60 % 24) } else { format!("{} h {:02} min", s / 60, s % 60) }
            }
            "track" => self.live.track.as_ref().map_or(tr("Nic nie gra").into(), |t| t.title.clone()),
            "artist" => self.live.track.as_ref().map(|t| t.artist.clone()).unwrap_or_default(),
            "volume" => match self.live.volume {
                Some((_, true)) => tr("cisza").into(),
                Some((v, _)) => format!("{v}%"),
                None => tr("brak").into(),
            },
            "weather" => self.live.weather.0.clone(),
            "weather_text" => self.live.weather.1.clone(),
            "event" => self.live.event.as_ref().map_or(tr("Brak wydarzeń").into(), |e| tr(&e.0).into()),
            "when" => self.live.event.as_ref().map(|e| e.1.clone()).unwrap_or_default(),
            "net_down" => speed(self.net.0),
            "net_up" => speed(self.net.1),
            n if n.starts_with("disk_free:") => free_on(&n[10..]).map_or("–".into(), |f| f.to_string()),
            _ => until(name.strip_prefix("days_until:")?, (y, m, d))?.to_string(),
        })
    }

    /// Puts data in place of {names}; unknown ones stay, so that a typo is visible
    pub fn expand(&self, text: &str) -> String {
        // a computer without a battery: "none" instead of "–%"
        let text = if self.battery.is_none() { text.replace("{battery}%", tr("brak")) } else { text.into() };
        replace(&text, |n| self.value(n))
    }

    /// The widest form of the text: numbers shouldn't stretch the dock with every change
    fn widest(&self, text: &str) -> String {
        replace(text, |n| if ["cpu", "ram", "battery"].contains(&n) { Some("100".into()) } else if n.starts_with("net_") { Some("888,8 MB/s".into()) } else if n == "volume" { Some("100%".into()) } else { self.value(n) })
    }
}

pub fn replace(text: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(a) = rest.find('{') {
        out += &rest[..a];
        rest = &rest[a..];
        let Some(b) = rest.find('}') else { break };
        match value(&rest[1..b]) {
            Some(v) => out += &v,
            None => out += &rest[..=b],
        }
        rest = &rest[b + 1..];
    }
    out + rest
}

/// readings kept for charts, every two seconds
const PAST: usize = 60;
/// width of a chart next to the text
const CHART: f32 = 56.0;
/// width of the "next track" arrow
pub const NEXT: f32 = 26.0;

/// A widget ready to be drawn
pub struct Shown {
    pub widget: Widget,
    pub x: f32,
    pub w: f32,
    pub live: Option<Live>,
    /// its place in the order of the dock, e.g. "@widget|cpu"
    pub id: String,
    text: (String, String),
    bar: Option<f32>,
    more: Vec<String>,
    chart: Vec<f32>,
}

impl Shown {
    pub fn new(widget: Widget) -> Self {
        Self { widget, x: 0.0, w: 0.0, live: None, id: String::new(), text: Default::default(), bar: None, more: vec![], chart: vec![] }
    }

    pub fn live(k: Live) -> Self {
        let w = match k {
            Live::Music => Widget::new("Muzyka", "E768", "{track}", "{artist}", "", ""),
            Live::Volume => Widget::new("Głośność", "E767", "{volume}", "Głośność", "", ""),
            Live::Weather => Widget::new("Pogoda", "E753", "{weather}", "{weather_text}", "", ""),
            Live::Event => Widget::new("Najbliższe wydarzenie", "E787", "{event}", "{when}", "", ""),
        };
        let id = match k { Live::Music => "@music", Live::Volume => "@volume", Live::Weather => "@weather", Live::Event => "@event" };
        Self { live: Some(k), id: id.into(), ..Self::new(w) }
    }

    /// What is visible; a different key = it has to be drawn again
    pub fn key(&self) -> String {
        format!("{:?} {:?} {} {:?} {:?} {:?}", self.text, self.bar, self.widget.icon, self.more, self.chart, (&self.widget.color, self.widget.size))
    }

    /// One line for the top bar
    pub fn line(&self) -> String {
        if self.text.0.is_empty() { self.text.1.clone() } else { self.text.0.clone() }
    }

    /// true = something changed
    pub fn update(&mut self, s: &System) -> bool {
        let new = (s.expand(tr(&self.widget.text)), s.expand(tr(&self.widget.caption)));
        let bar = s.bar(&self.widget.bar);
        let icon = match self.live {
            Some(Live::Music) => if s.live.track.as_ref().is_some_and(|t| t.playing) { "E769" } else { "E768" },
            Some(Live::Volume) => if s.live.volume.is_some_and(|v| v.1) { "E74F" } else { "E767" },
            Some(Live::Weather) if !s.live.weather.2.is_empty() => &s.live.weather.2,
            _ => &self.widget.icon,
        }
        .to_string();
        let more: Vec<String> = self.widget.more.iter().map(|t| s.expand(tr(t))).collect();
        let chart = s.chart(&self.widget.chart);
        let changed = new != self.text || bar != self.bar || icon != self.widget.icon || more != self.more || chart != self.chart;
        (self.more, self.chart) = (more, chart);
        self.widget.icon = icon;
        (self.text, self.bar) = (new, bar);
        changed
    }

    /// The widget's own size
    fn zoom(&self) -> f32 {
        if self.widget.size == 0 { 1.0 } else { self.widget.size as f32 / 100.0 }
    }

    /// What is under the main text
    fn below(&self) -> impl Iterator<Item = &String> {
        std::iter::once(&self.text.1).chain(&self.more).filter(|t| !t.is_empty())
    }

    pub fn measure(&mut self, c: &Canvas, sys: &System, s: f32) {
        let s = s * self.zoom();
        let m = |t: &str, size: f32, bold: bool| if t.is_empty() { 0.0 } else { c.text(t, 0.0, 0.0, 4000.0, 60.0, size * s, bold, 0, false) };
        let text = m(&sys.widest(tr(&self.widget.text)), if self.below().next().is_none() { 15.5 } else { 14.5 }, true).max(self.widget.more.iter().map(|t| m(&sys.widest(tr(t)), 11.0, false)).fold(0.0, f32::max)).max(m(&sys.widest(tr(&self.widget.caption)), 11.0, false));
        self.w = (text + self.icon_w(s)).clamp(24.0 * s, 240.0 * s);
        if !self.widget.chart.is_empty() {
            self.w += (CHART + 8.0) * s;
        }
        match self.live {
            // a fixed width, so that each track doesn't move the dock
            Some(Live::Music) => self.w = 190.0 * s,
            Some(_) => self.w = self.w.min(190.0 * s),
            None => {}
        }
    }

    fn icon_w(&self, s: f32) -> f32 {
        if self.widget.glyph().is_empty() { 0.0 } else { 24.0 * s }
    }

    /// A dock on the side of the screen: an icon with a short text below it
    pub fn draw_tall(&self, c: &Canvas, x: f32, y: f32, w: f32, h: f32, s: f32, cfg: &Config) {
        let accent = color(if self.widget.color.is_empty() { &cfg.accent } else { &self.widget.color }, 255);
        let g = self.widget.glyph();
        let top = if g.is_empty() { 0.0 } else { 22.0 * s };
        if top > 0.0 {
            c.glyph(&g, x, y + 2.0 * s, w, 22.0 * s, 16.0 * s, accent);
        }
        // on the side of the screen the time says more than a cut-off event name
        let t = match self.live {
            Some(Live::Event) => if self.text.1.is_empty() { tr("Brak") } else { &self.text.1 },
            _ => &self.line(),
        };
        c.text(t, x + 1.0, y + top, w - 2.0, (h - top).min(20.0 * s), 11.0 * s, true, color(&cfg.text, 255), true);
    }

    /// `y`, `h` is the dock's rectangle
    pub fn draw(&self, c: &Canvas, x: f32, y: f32, h: f32, s: f32, cfg: &Config) {
        let accent = color(if self.widget.color.is_empty() { &cfg.accent } else { &self.widget.color }, 255);
        let n = self.below().count().saturating_sub(1) as f32;
        // on a low dock a large widget shrinks to the lines that have to fit
        let need = 38.0 + n * 14.0 + if self.bar.is_some() { 6.0 } else { 0.0 };
        let s = (s * self.zoom()).min(h / need.min(h / (s * 0.7)));
        let icon = self.icon_w(s);
        let chart = if self.widget.chart.is_empty() { 0.0 } else { (CHART + 8.0) * s };
        let mut tw = self.w - icon - chart + 3.0 * s;
        if self.live == Some(Live::Music) {
            tw -= NEXT * s;
            c.glyph("\u{E893}", x + self.w - NEXT * s, y, NEXT * s, h, 13.0 * s, color(&cfg.text, 220));
        }
        let tx = x + icon;
        let ink = color(&cfg.text, 255);
        // laid out in the middle of the dock's height, so that it also works with large icons
        let mid = y + h / 2.0;
        if icon > 0.0 {
            c.glyph(&self.widget.glyph(), x - 2.0 * s, mid - 14.0 * s, 24.0 * s, 28.0 * s, 17.0 * s, accent);
        }
        let up = if self.bar.is_some() { 3.0 * s } else { 0.0 };
        let up = up + 7.0 * n * s;
        if chart > 0.0 {
            let (cx, ch) = (x + self.w - chart + 6.0 * s, 26.0 * s);
            c.chart(&self.chart, cx, mid - ch / 2.0, CHART * s, ch, 1.6 * s, accent);
            c.fill(cx, mid + ch / 2.0, CHART * s, 1.0, 0.0, color(&cfg.text, 60));
        }
        if self.below().next().is_none() {
            c.label(&self.text.0, tx, mid - 12.0 * s - up, tw, 24.0 * s, 15.5 * s, true, ink);
        } else {
            c.label(&self.text.0, tx, mid - 18.0 * s - up, tw, 20.0 * s, 14.5 * s, true, ink);
            for (i, t) in self.below().enumerate() {
                c.label(t, tx, mid - 1.0 * s - up + i as f32 * 14.0 * s, tw, 16.0 * s, 11.0 * s, false, color(&cfg.text, 170));
            }
        }
        if let Some(b) = self.bar {
            let w = self.w - icon - chart - 4.0 * s;
            let mid = mid + 7.0 * n * s;
            c.fill(tx + 2.0 * s, mid + 14.5 * s, w, 3.0 * s, 1.5 * s, color(&cfg.text, 50));
            if b > 0.0 {
                c.fill(tx + 2.0 * s, mid + 14.5 * s, (w * b.min(1.0)).max(3.0 * s), 3.0 * s, 1.5 * s, accent);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(days(2024, 3, 1) - days(2024, 2, 28), 2);
        for (d, w) in [((2026, 12, 26), 52), ((2027, 1, 1), 53), ((2027, 1, 4), 1), ((2024, 12, 30), 1), ((2025, 1, 1), 1)] {
            assert_eq!(week(d.0, d.1, d.2), w, "{d:?}");
        }
        let today = (2026, 12, 26);
        assert_eq!((until("01-01", today), until("12-26", today), until("2027-01-06", today)), (Some(6), Some(0), Some(11)));
        assert_eq!((until("13-01", today), until("abc", today), until("", today)), (None, None, None));
    }

    #[test]
    fn text_and_safety() {
        let mut s = System::default();
        s.update();
        assert_eq!(s.expand("a {nieznane} {cpu}% {"), "a {nieznane} 0% {");
        for bad in ["C:\\x.exe", "file:///c:/x", "calc", "https://a b", "ms-settings:\"x", "javascript:1", "\\\\serwer\\x"] {
            assert!(!safe_link(bad), "{bad}");
        }
        assert!(safe_link("https://example.com/a?b=1") && safe_link("ms-settings:display"));
        assert_eq!((slug("../../a B!").as_str(), slug("Żółw 1").as_str(), slug("con").as_str(), slug("..").as_str()), ("a-b", "żółw-1", "plik-con", "plik"));
        assert!(file("../dock").is_none() && file("procesor").is_some());
        for (id, w) in examples() {
            assert_eq!(slug(id), id);
            assert_eq!(w.clone().checked().unwrap(), w);
            assert_eq!(toml::from_str::<Widget>(&toml::to_string(&w).unwrap()).unwrap(), w);
            assert!(!s.expand(&(w.text + &w.caption)).contains('{'));
        }
    }
}

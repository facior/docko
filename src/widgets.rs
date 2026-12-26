//! Widżety docka: pliki .toml w folderze `widzety`. To same opisy, bez poleceń do uruchomienia,
//! żeby cudzy widżet z szablonu nie mógł niczego zrobić na komputerze.
use crate::config::{color, Config};
use crate::draw::Canvas;
use crate::lang::{polish, tr};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::SystemTime;
use windows::core::w;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::{Power::*, SystemInformation::*, Threading::GetSystemTimes};

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Widget {
    #[serde(rename = "name", alias = "nazwa")]
    pub nazwa: String,
    /// numer znaku z czcionki Segoe Fluent Icons, np. E950
    #[serde(rename = "icon", alias = "ikona")]
    pub ikona: String,
    #[serde(rename = "text", alias = "tekst")]
    pub tekst: String,
    #[serde(rename = "caption", alias = "opis")]
    pub opis: String,
    /// pasek postępu: cpu, ram, disk, battery albo nic
    #[serde(rename = "bar", alias = "pasek", deserialize_with = "crate::names::choice")]
    pub pasek: String,
    /// adres https:// albo ms-settings:
    #[serde(rename = "link", alias = "klik")]
    pub klik: String,
}

pub const DAYS: [&str; 7] = ["niedziela", "poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota"];

/// Dane do wstawienia w tekst: (zapis, co znaczy)
pub const VARS: [(&str, &str); 10] = [
    ("{cpu}", "Procesor %"), ("{ram}", "Pamięć %"), ("{ram_gb}", "Pamięć GB"), ("{disk_free}", "Wolne GB"), ("{battery}", "Bateria %"),
    ("{time}", "Godzina"), ("{day}", "Dzień"), ("{week}", "Tydzień"), ("{uptime}", "Od startu"), ("{days_until:01-01}", "Dni do daty"),
];
pub const BARS: [(&str, &str); 5] = [("Brak", ""), ("CPU", "cpu"), ("RAM", "ram"), ("Dysk", "disk"), ("Bateria", "battery")];
pub const ICONS: [&str; 16] = ["E9D9", "E950", "EDA2", "E83F", "E787", "E823", "E70B", "E734", "EB51", "E945", "E7FC", "E774", "E8D6", "E753", "E716", ""];

impl Widget {
    fn new(nazwa: &str, ikona: &str, tekst: &str, opis: &str, pasek: &str, klik: &str) -> Self {
        Self { nazwa: nazwa.into(), ikona: ikona.into(), tekst: tekst.into(), opis: opis.into(), pasek: pasek.into(), klik: klik.into() }
    }

    /// Przycina i sprawdza; używane też dla widżetów od innych osób.
    pub fn checked(mut self) -> Result<Self, String> {
        for (s, n) in [(&mut self.nazwa, 40), (&mut self.ikona, 8), (&mut self.tekst, 120), (&mut self.opis, 120), (&mut self.pasek, 10), (&mut self.klik, 300)] {
            *s = s.chars().filter(|c| !c.is_control()).take(n).collect::<String>().trim().to_string();
        }
        (self.tekst, self.opis) = (crate::names::data(&self.tekst), crate::names::data(&self.opis));
        if self.nazwa.is_empty() {
            return Err("Wpisz nazwę widżetu".into());
        }
        if self.tekst.is_empty() && self.opis.is_empty() {
            return Err("Wpisz tekst albo podpis".into());
        }
        if !self.klik.is_empty() && !safe_link(&self.klik) {
            return Err("Odnośnik musi zaczynać się od https:// albo ms-settings:".into());
        }
        Ok(self)
    }

    pub fn glyph(&self) -> String {
        u32::from_str_radix(&self.ikona, 16).ok().filter(|c| (0xE000..0xF900).contains(c)).and_then(char::from_u32).map(String::from).unwrap_or_default()
    }
}

pub fn safe_link(s: &str) -> bool {
    let l = s.to_lowercase();
    ["https://", "http://", "ms-settings:"].iter().any(|p| l.starts_with(p)) && !s.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"')
}

fn dir() -> PathBuf {
    folder("widzety")
}

pub fn folder(name: &str) -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name(name)
}

/// Bezpieczna nazwa pliku z nazwy wpisanej przez człowieka
pub fn slug(s: &str) -> String {
    let t: String = s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).take(40).collect();
    let t = t.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    let reserved = ["con", "prn", "aux", "nul"].contains(&t.as_str()) || (t.len() == 4 && (t.starts_with("com") || t.starts_with("lpt")));
    if t.is_empty() || reserved { format!("plik-{t}").trim_end_matches('-').into() } else { t }
}

/// Wolna nazwa pliku w folderze
pub fn free(dir: &std::path::Path, name: &str) -> String {
    let base = slug(name);
    (1..).map(|i| if i == 1 { base.clone() } else { format!("{base}-{i}") }).find(|n| !dir.join(format!("{n}.toml")).exists()).unwrap()
}

fn file(id: &str) -> Option<PathBuf> {
    // nazwa z pliku ustawień nie może wyjść poza folder
    (id == slug(id)).then(|| dir().join(format!("{id}.toml")))
}

pub fn load(id: &str) -> Option<Widget> {
    let t = std::fs::read_to_string(file(id)?).ok()?;
    toml::from_str::<Widget>(&t).ok()?.checked().ok()
}

pub fn stamp(ids: &[String]) -> Vec<Option<SystemTime>> {
    ids.iter().map(|i| std::fs::metadata(file(i)?).and_then(|m| m.modified()).ok()).collect()
}

/// Wszystkie widżety z folderu; przy pierwszym użyciu powstają przykładowe.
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
    v.sort_by_key(|(_, w)| w.nazwa.to_lowercase());
    v
}

pub fn save(id: Option<&str>, w: &Widget) -> Result<String, String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let id = id.map_or_else(|| free(&dir(), &w.nazwa), String::from);
    let text = toml::to_string(w).map_err(|e| e.to_string())?;
    std::fs::write(file(&id).ok_or("zła nazwa")?, text).map_err(|e| e.to_string())?;
    Ok(id)
}

pub fn delete(id: &str) {
    if let Some(f) = file(id) {
        let _ = std::fs::remove_file(f);
    }
}

/// Dodaje widżet z szablonu; identyczny już istniejący jest używany ponownie.
pub fn adopt(w: &Widget) -> Result<String, String> {
    match all().into_iter().find(|(_, o)| o == w) {
        Some((id, _)) => Ok(id),
        None => save(None, w),
    }
}

fn examples() -> [(&'static str, Widget); 7] {
    [
        ("procesor", Widget::new("Procesor", "E9D9", "{cpu}%", "Procesor", "cpu", "")),
        ("pamiec", Widget::new("Pamięć", "E950", "{ram}%", "{ram_gb} GB", "ram", "")),
        ("dysk", Widget::new("Dysk C", "EDA2", "{disk_free} GB", "wolne na C", "disk", "ms-settings:storagesense")),
        ("bateria", Widget::new("Bateria", "E83F", "{battery}%", "Bateria", "battery", "ms-settings:batterysaver")),
        ("tydzien", Widget::new("Tydzień", "E787", "{day}", "tydzień {week}", "", "")),
        ("nowy-rok", Widget::new("Do Nowego Roku", "E734", "{days_until:01-01} dni", "do Nowego Roku", "", "")),
        ("od-wlaczenia", Widget::new("Czas pracy", "E823", "{uptime}", "od włączenia", "", "")),
    ]
}

/// Dni od 1970-01-01 (kalendarz gregoriański)
pub fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

/// Tydzień według ISO: należy do roku, w którym wypada jego czwartek
fn week(y: i64, m: i64, d: i64) -> i64 {
    let n = days(y, m, d);
    let thursday = n - (n + 3).rem_euclid(7) + 3;
    let year = (y - 1..=y + 1).rev().find(|y| days(*y, 1, 1) <= thursday).unwrap_or(y);
    (thursday - days(year, 1, 1)) / 7 + 1
}

/// "RRRR-MM-DD" albo co roku "MM-DD"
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

/// Wbudowane widżety docka, które coś robią po kliknięciu
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Live {
    Music,
    Volume,
    Weather,
    Event,
}

/// Dane dla nich; puste, gdy widżet jest wyłączony
#[derive(Default)]
pub struct LiveData {
    pub track: Option<crate::live::Track>,
    pub volume: Option<(u32, bool)>,
    /// (temperatura, opis, ikona)
    pub weather: (String, String, String),
    /// (nazwa, kiedy)
    pub event: Option<(String, String)>,
}

/// Odczyty systemowe, odświeżane co dwie sekundy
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
    /// rok, miesiąc, dzień, godzina, minuta, dzień tygodnia
    pub now: (i64, i64, i64, i64, i64, usize),
    pub live: LiveData,
}

impl System {
    /// true = nowy odczyt
    pub fn update(&mut self) -> bool {
        unsafe {
            let tick = GetTickCount64();
            if self.last != 0 && tick - self.last < 1900 {
                return false;
            }
            self.last = tick;
            let mut f = [FILETIME::default(); 3];
            let [i, k, u] = &mut f;
            let _ = GetSystemTimes(Some(i), Some(k), Some(u));
            let [idle, kernel, user] = f.map(|t| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64);
            // czas jądra zawiera bezczynność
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
            _ => until(name.strip_prefix("days_until:")?, (y, m, d))?.to_string(),
        })
    }

    /// Wstawia dane w miejsce {nazw}; nieznane zostają, żeby było widać literówkę
    pub fn expand(&self, text: &str) -> String {
        // komputer bez baterii: „brak” zamiast „–%”
        let text = if self.battery.is_none() { text.replace("{battery}%", tr("brak")) } else { text.into() };
        replace(&text, |n| self.value(n))
    }

    /// Najszerszy wariant tekstu: liczby nie mają rozpychać docka przy każdej zmianie
    fn widest(&self, text: &str) -> String {
        replace(text, |n| if ["cpu", "ram", "battery"].contains(&n) { Some("100".into()) } else if n == "volume" { Some("100%".into()) } else { self.value(n) })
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

/// szerokość strzałki „następny utwór”
pub const NEXT: f32 = 26.0;

/// Widżet przygotowany do narysowania
pub struct Shown {
    pub widget: Widget,
    pub x: f32,
    pub w: f32,
    pub live: Option<Live>,
    text: (String, String),
    bar: Option<f32>,
}

impl Shown {
    pub fn new(widget: Widget) -> Self {
        Self { widget, x: 0.0, w: 0.0, live: None, text: Default::default(), bar: None }
    }

    pub fn live(k: Live) -> Self {
        let w = match k {
            Live::Music => Widget::new("Muzyka", "E768", "{track}", "{artist}", "", ""),
            Live::Volume => Widget::new("Głośność", "E767", "{volume}", "Głośność", "", ""),
            Live::Weather => Widget::new("Pogoda", "E753", "{weather}", "{weather_text}", "", ""),
            Live::Event => Widget::new("Najbliższe wydarzenie", "E787", "{event}", "{when}", "", ""),
        };
        Self { live: Some(k), ..Self::new(w) }
    }

    /// To, co widać; inny klucz = trzeba narysować od nowa
    pub fn key(&self) -> String {
        format!("{:?} {:?} {}", self.text, self.bar, self.widget.ikona)
    }

    /// Jedna linia na górny pasek
    pub fn line(&self) -> String {
        if self.text.0.is_empty() { self.text.1.clone() } else { self.text.0.clone() }
    }

    /// true = coś się zmieniło
    pub fn update(&mut self, s: &System) -> bool {
        let new = (s.expand(tr(&self.widget.tekst)), s.expand(tr(&self.widget.opis)));
        let bar = s.bar(&self.widget.pasek);
        let icon = match self.live {
            Some(Live::Music) => if s.live.track.as_ref().is_some_and(|t| t.playing) { "E769" } else { "E768" },
            Some(Live::Volume) => if s.live.volume.is_some_and(|v| v.1) { "E74F" } else { "E767" },
            Some(Live::Weather) if !s.live.weather.2.is_empty() => &s.live.weather.2,
            _ => &self.widget.ikona,
        }
        .to_string();
        let changed = new != self.text || bar != self.bar || icon != self.widget.ikona;
        self.widget.ikona = icon;
        (self.text, self.bar) = (new, bar);
        changed
    }

    pub fn measure(&mut self, c: &Canvas, sys: &System, s: f32) {
        let m = |t: &str, size: f32, bold: bool| if t.is_empty() { 0.0 } else { c.text(t, 0.0, 0.0, 4000.0, 60.0, size * s, bold, 0, false) };
        let text = m(&sys.widest(tr(&self.widget.tekst)), if self.text.1.is_empty() { 15.5 } else { 14.5 }, true).max(m(&sys.widest(tr(&self.widget.opis)), 11.0, false));
        self.w = (text + self.icon_w(s)).clamp(24.0 * s, 240.0 * s);
        match self.live {
            // stała szerokość, żeby każdy utwór nie przesuwał docka
            Some(Live::Music) => self.w = 190.0 * s,
            Some(_) => self.w = self.w.min(190.0 * s),
            None => {}
        }
    }

    fn icon_w(&self, s: f32) -> f32 {
        if self.widget.glyph().is_empty() { 0.0 } else { 24.0 * s }
    }

    /// Dock z boku ekranu: ikona, a pod nią krótki tekst
    pub fn draw_tall(&self, c: &Canvas, x: f32, y: f32, w: f32, h: f32, s: f32, cfg: &Config) {
        let g = self.widget.glyph();
        let top = if g.is_empty() { 0.0 } else { 22.0 * s };
        if top > 0.0 {
            c.glyph(&g, x, y + 2.0 * s, w, 22.0 * s, 16.0 * s, color(&cfg.akcent, 255));
        }
        // z boku ekranu godzina mówi więcej niż ucięta nazwa wydarzenia
        let t = match self.live {
            Some(Live::Event) => if self.text.1.is_empty() { tr("Brak") } else { &self.text.1 },
            _ => &self.line(),
        };
        c.text(t, x + 1.0, y + top, w - 2.0, (h - top).min(20.0 * s), 11.0 * s, true, color(&cfg.tekst, 255), true);
    }

    /// `y`, `h` to prostokąt docka
    pub fn draw(&self, c: &Canvas, x: f32, y: f32, h: f32, s: f32, cfg: &Config) {
        let icon = self.icon_w(s);
        let mut tw = self.w - icon + 3.0 * s;
        if self.live == Some(Live::Music) {
            tw -= NEXT * s;
            c.glyph("\u{E893}", x + self.w - NEXT * s, y, NEXT * s, h, 13.0 * s, color(&cfg.tekst, 220));
        }
        let tx = x + icon;
        let ink = color(&cfg.tekst, 255);
        // układ w środku wysokości docka, żeby działał też przy dużych ikonach
        let mid = y + h / 2.0;
        if icon > 0.0 {
            c.glyph(&self.widget.glyph(), x - 2.0 * s, mid - 14.0 * s, 24.0 * s, 28.0 * s, 17.0 * s, color(&cfg.akcent, 255));
        }
        let up = if self.bar.is_some() { 3.0 * s } else { 0.0 };
        if self.text.1.is_empty() {
            c.label(&self.text.0, tx, mid - 12.0 * s - up, tw, 24.0 * s, 15.5 * s, true, ink);
        } else {
            c.label(&self.text.0, tx, mid - 18.0 * s - up, tw, 20.0 * s, 14.5 * s, true, ink);
            c.label(&self.text.1, tx, mid - 1.0 * s - up, tw, 16.0 * s, 11.0 * s, false, color(&cfg.tekst, 170));
        }
        if let Some(b) = self.bar {
            let w = self.w - icon - 4.0 * s;
            c.fill(tx + 2.0 * s, mid + 14.5 * s, w, 3.0 * s, 1.5 * s, color(&cfg.tekst, 50));
            if b > 0.0 {
                c.fill(tx + 2.0 * s, mid + 14.5 * s, (w * b.min(1.0)).max(3.0 * s), 3.0 * s, 1.5 * s, color(&cfg.akcent, 255));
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
            assert!(!s.expand(&(w.tekst + &w.opis)).contains('{'));
        }
    }
}

//! Dane na żywo dla wbudowanych widżetów: muzyka, głośność, pogoda. Nic tu nie działa, dopóki widżet jest wyłączony.
use crate::fetch;
use crate::lang::tr;
use crate::widgets::{folder, Live};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Media::Control::*;
use windows::Win32::Media::Audio::{Endpoints::IAudioEndpointVolume, *};
use windows::Win32::System::Com::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

static TRACK: Mutex<Option<Track>> = Mutex::new(None);
/// 1 = odtwórz lub wstrzymaj, 2 = następny; wykonuje to wątek, który zna pokazywany odtwarzacz
static COMMAND: AtomicU8 = AtomicU8::new(0);
static MUSIC: AtomicBool = AtomicBool::new(false);

fn read_track(m: &GlobalSystemMediaTransportControlsSessionManager) -> windows::core::Result<Track> {
    let s = m.GetCurrentSession()?;
    let p = s.TryGetMediaPropertiesAsync()?.get()?;
    let playing = s.GetPlaybackInfo()?.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    Ok(Track { title: p.Title()?.to_string(), artist: p.Artist()?.to_string(), playing })
}

/// Ten sam odtwarzacz, którego tytuł widać na docku
fn control(m: &GlobalSystemMediaTransportControlsSessionManager, next: bool) -> windows::core::Result<bool> {
    let s = m.GetCurrentSession()?;
    if next { s.TrySkipNextAsync()? } else { s.TryTogglePlayPauseAsync()? }.get()
}

/// Odczyt w osobnym wątku, bo odtwarzacz potrafi długo nie odpowiadać
pub fn watch_music(on: bool) {
    if !on {
        MUSIC.store(false, Ordering::Relaxed);
        return;
    }
    if MUSIC.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        while MUSIC.load(Ordering::Relaxed) {
            if let Ok(m) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|r| r.get()) {
                while MUSIC.load(Ordering::Relaxed) {
                    *TRACK.lock().unwrap() = read_track(&m).ok().filter(|t| !t.title.is_empty());
                    for _ in 0..10 {
                        std::thread::sleep(Duration::from_millis(100));
                        let c = COMMAND.swap(0, Ordering::Relaxed);
                        if c > 0 {
                            let _ = control(&m, c == 2);
                            std::thread::sleep(Duration::from_millis(150));
                            break;
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}

pub fn track() -> Option<Track> {
    TRACK.lock().unwrap().clone()
}

/// Bieżące wyjście dźwięku; użytkownik może je zmienić, więc pytamy za każdym razem
fn endpoint() -> windows::core::Result<IAudioEndpointVolume> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        e.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)
    }
}

/// (procent, wyciszony)
pub fn volume() -> Option<(u32, bool)> {
    let v = endpoint().ok()?;
    unsafe { Some(((v.GetMasterVolumeLevelScalar().ok()? * 100.0).round() as u32, v.GetMute().ok()?.as_bool())) }
}

pub fn change_volume(steps: i32) {
    if let Ok(v) = endpoint() {
        unsafe {
            let now = v.GetMasterVolumeLevelScalar().unwrap_or(0.0);
            let _ = v.SetMasterVolumeLevelScalar((now + steps as f32 * 0.02).clamp(0.0, 1.0), std::ptr::null());
            if steps > 0 {
                let _ = v.SetMute(false, std::ptr::null());
            }
        }
    }
}

/// Kliknięcie widżetu; `next` = trafiono w strzałkę „następny”
pub fn click(k: Live, next: bool) {
    match k {
        Live::Music => COMMAND.store(if next { 2 } else { 1 }, Ordering::Relaxed),
        Live::Volume => {
            if let Ok(v) = endpoint() {
                unsafe { let _ = v.SetMute(!v.GetMute().unwrap_or_default().as_bool(), std::ptr::null()); }
            }
        }
        Live::Weather => WEATHER.with(|w| w.borrow_mut().asked = None),
        Live::Event => {}
    }
}

#[derive(Default)]
struct Weather {
    asked: Option<Instant>,
    city: String,
    child: Option<std::process::Child>,
    text: (String, String, String),
}
thread_local!(static WEATHER: RefCell<Weather> = RefCell::new(Weather::default()));

/// (temperatura, opis, ikona). `ask` = ten proces może pobierać; robi to co 30 minut osobny, krótki proces.
pub fn weather(city: &str, ask: bool) -> (String, String, String) {
    WEATHER.with(|w| {
        let mut w = w.borrow_mut();
        if let Some(c) = &mut w.child {
            if !matches!(c.try_wait(), Ok(None)) {
                w.child = None;
            }
        }
        let every = Duration::from_secs(if w.text.0 == "–" { 300 } else { 1800 });
        if ask && !city.is_empty() && w.child.is_none() && (w.city != city || w.asked.is_none_or(|t| t.elapsed() > every)) {
            w.asked = Some(Instant::now());
            w.city = city.into();
            w.child = std::env::current_exe().ok().and_then(|e| std::process::Command::new(e).args(["--pogoda", city]).spawn().ok());
        }
        w.text = read_weather(city);
        w.text.clone()
    })
}

fn read_weather(city: &str) -> (String, String, String) {
    let t = std::fs::read_to_string(folder("pogoda.txt")).unwrap_or_default();
    let p: Vec<&str> = t.trim_end().split('\t').collect();
    match p[..] {
        [c, name, temp, code] if c == city => {
            let (text, icon) = describe(code.parse().unwrap_or(-1));
            (format!("{temp}°"), format!("{name}, {}", tr(text)), icon.into())
        }
        [c, error] if c == city => ("–".into(), tr(error).into(), "E753".into()),
        _ => ("–".into(), tr(if city.is_empty() { "wpisz miasto" } else { "pobieram" }).into(), "E753".into()),
    }
}

/// Kody pogody WMO
fn describe(code: i32) -> (&'static str, &'static str) {
    match code {
        0 => ("bezchmurnie", "E706"),
        1 | 2 => ("częściowe chmury", "E706"),
        3 => ("pochmurno", "E753"),
        45 | 48 => ("mgła", "E753"),
        51..=57 => ("mżawka", "E753"),
        61..=67 | 80..=82 => ("deszcz", "E753"),
        71..=77 | 85 | 86 => ("śnieg", "E753"),
        95..=99 => ("burza", "E945"),
        _ => ("", "E753"),
    }
}

/// Wartość prostego pola z odpowiedzi JSON
fn json<'a>(t: &'a str, key: &str) -> Option<&'a str> {
    let r = &t[t.find(&format!("\"{key}\":"))? + key.len() + 3..];
    let r = r.trim_start();
    match r.strip_prefix('"') {
        Some(s) => s.split('"').next(),
        None => r.split([',', '}', ']']).next().map(str::trim),
    }
}

fn fetch_weather(city: &str) -> Result<String, String> {
    let q: String = city.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    // wyszukiwanie po polsku zna obie pisownie (Warszawa i Warsaw), po angielsku tylko jedną
    let t = fetch::get(&format!("https://geocoding-api.open-meteo.com/v1/search?name={q}&count=1&language=pl&format=json"))?;
    let none = || "nie znam tego miasta".to_string();
    let (lat, lon): (f64, f64) = (json(&t, "latitude").and_then(|v| v.parse().ok()).ok_or_else(none)?, json(&t, "longitude").and_then(|v| v.parse().ok()).ok_or_else(none)?);
    let t = fetch::get(&format!("https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code"))?;
    // pole "current_units" ma te same nazwy, więc szukamy za "current"
    let now = t.split("\"current\":").nth(1).ok_or("brak danych")?;
    let temp: f64 = json(now, "temperature_2m").and_then(|v| v.parse().ok()).ok_or("brak danych")?;
    let code: i32 = json(now, "weather_code").and_then(|v| v.parse().ok()).ok_or("brak danych")?;
    Ok(format!("{city}\t{}\t{code}", temp.round() as i64))
}

/// Cały przebieg procesu `--pogoda miasto`
pub fn run_weather(city: &str) {
    let line = fetch_weather(city).unwrap_or_else(|_| "brak danych o pogodzie".into());
    let _ = std::fs::write(folder("pogoda.txt"), format!("{city}\t{line}\n"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_answer() {
        let t = r#"{"results":[{"id":1,"name":"Łódź","latitude":51.75,"longitude":19.46667,"x":[1]}]}"#;
        assert_eq!((json(t, "name"), json(t, "latitude"), json(t, "longitude"), json(t, "brak")), (Some("Łódź"), Some("51.75"), Some("19.46667"), None));
        assert_eq!((describe(61).0, describe(-1).0), ("deszcz", ""));
    }
}

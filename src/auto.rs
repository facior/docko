//! The Automation tab: following the Windows theme, badges on icons, the timer and profiles that switch on their own.
use crate::apps;
use crate::config::{color, ink, Config, Extras};
use crate::{profiles, setup, widgets};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::w;

// ---------- theme

/// Is the Windows taskbar light right now
pub fn light() -> bool {
    setup::read(w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("SystemUsesLightTheme")).is_some_and(|b| b.first() == Some(&1))
}

/// Custom colors stay in the mode they fit; in the other one the dock uses ready-made ones. The accent never changes.
pub fn themed(c: Config, light: bool) -> Config {
    let own = ink(color(&c.background, 255)) != 0xffffffff;
    if !c.extras.follow_windows_theme || own == light {
        return c;
    }
    let d = Config::default();
    let (background, border, text) = if light { ("#f2f3f5".into(), "#b4b9c4".into(), "#14161a".into()) } else { (d.background, d.border, d.text) };
    Config { background, border, text, ..c }
}

/// Look of an extra monitor: "" = the same, "@clock" = clock and music, otherwise a profile name
pub const CLOCK: &str = "@clock";
pub fn second(c: Config) -> Config {
    match c.extras.second_monitor_layout.clone() {
        n if n.is_empty() || n == c.profile => c,
        n if n == CLOCK => {
            let extras = Extras { music: true, recycle_bin: false, tray_button: false, volume: false, event: false, weather: false, timer: false, window_layout: false, ..c.extras.clone() };
            Config { pinned: vec![], widgets: vec![], open_windows: false, docko_icon: false, windows_icon: false, top_bar: false, clock: true, extras, ..c }
        }
        n => profiles::peek(&n, &c).unwrap_or(c),
    }
}

/// The look and contents of an additional dock: a profile at its own edge
pub fn extra(c: Config, name: &str) -> Config {
    let Some(d) = c.extras.docks.iter().find(|d| d.profile == name).cloned() else { return c };
    // a profile that is being edited on the main dock is shown with its latest changes
    let look = if c.profile == name { c.clone() } else { profiles::peek(name, &c).unwrap_or_else(|| Config { pinned: vec![], ..c.clone() }) };
    let edge = if ["left", "right"].contains(&d.edge.as_str()) { d.edge } else { "bottom".into() };
    let position = if d.position.is_empty() { look.position.clone() } else { d.position };
    Config { edge, position, top_bar: false, widgets_on_top_bar: false, extras: Extras { tray_button: false, ..look.extras.clone() }, ..look }
}

// ---------- colors from the wallpaper

/// (file, time of the last change)
fn wallpaper() -> (String, Option<SystemTime>) {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDESKWALLPAPER};
    let mut b = [0u16; 1024];
    unsafe { let _ = SystemParametersInfoW(SPI_GETDESKWALLPAPER, b.len() as u32, Some(b.as_mut_ptr() as _), Default::default()); }
    let path = apps::wide(&b);
    let time = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    (path, time)
}

type Seen = ((String, Option<SystemTime>), Option<(f32, f32)>);
thread_local!(static SEEN: std::cell::RefCell<Option<Seen>> = const { std::cell::RefCell::new(None) });

pub fn new_wallpaper() -> bool {
    let now = wallpaper();
    SEEN.with_borrow(|s| s.as_ref().is_none_or(|s| s.0 != now))
}

/// Hues of a picture (BGRA pixels): the most common one and the most vivid one. None = a gray picture.
fn hues(px: &[u8]) -> Option<(f32, f32)> {
    let (mut area, mut vivid) = ([0f32; 24], [0f32; 24]);
    for p in px.chunks_exact(4).filter(|p| p[3] > 200) {
        let (b, g, r) = (p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let d = max - min;
        if d < 0.06 {
            continue;
        }
        let h = if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
        let i = (h * 4.0) as usize % 24;
        area[i] += 1.0;
        vivid[i] += d * d * max;
    }
    let total: f32 = area.iter().sum();
    let best = |v: &[f32; 24]| (0..24).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap_or(0) as f32 * 15.0 + 7.5;
    (total * 4.0 > px.len() as f32 * 0.03).then(|| (best(&area), best(&vivid)))
}

fn hsl(h: f32, s: f32, l: f32) -> String {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let (r, g, b) = match (h / 60.0) as u32 { 0 => (c, x, 0.0), 1 => (x, c, 0.0), 2 => (0.0, c, x), 3 => (0.0, x, c), 4 => (x, 0.0, c), _ => (c, 0.0, x) };
    let m = l - c / 2.0;
    format!("#{:02x}{:02x}{:02x}", ((r + m) * 255.0).round() as u8, ((g + m) * 255.0).round() as u8, ((b + m) * 255.0).round() as u8)
}

/// Contrast between two colors, 1-21
fn contrast(a: &str, b: &str) -> f32 {
    let bright = |c: &str| {
        let v = color(c, 255);
        let f = |x: u32| {
            let x = (x & 255) as f32 / 255.0;
            if x <= 0.03928 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(v >> 16) + 0.7152 * f(v >> 8) + 0.0722 * f(v)
    };
    let (a, b) = (bright(a), bright(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn paints((back, vivid): (f32, f32), light: bool) -> [String; 4] {
    let [paper, border, text] = if light { [hsl(back, 0.35, 0.93), hsl(back, 0.2, 0.7), hsl(back, 0.3, 0.1)] } else { [hsl(back, 0.32, 0.12), hsl(back, 0.22, 0.34), hsl(back, 0.25, 0.94)] };
    // greens look much brighter than blues, so the accent changes until it can be read
    let accent = (0..15).map(|i| if light { hsl(vivid, 0.75, 0.42 - i as f32 * 0.02) } else { hsl(vivid, 0.8, 0.66 + i as f32 * 0.02) }).find(|a| contrast(a, &paper) > 4.6);
    [paper, border, accent.unwrap_or(text.clone()), text]
}

/// Colors picked from the wallpaper. The file keeps the user's own ones, so turning this off brings them back.
pub fn painted(c: Config, light: bool) -> Config {
    let now = wallpaper();
    let found = SEEN.with_borrow_mut(|s| {
        if s.as_ref().is_none_or(|s| s.0 != now) {
            let hues = apps::thumbnail(&now.0, 96).and_then(|t| hues(&t.2));
            *s = Some((now, hues));
        }
        s.as_ref().and_then(|s| s.1)
    });
    let Some(h) = found else { return themed(c, light) };
    let [background, border, accent, text] = paints(h, light && c.extras.follow_windows_theme);
    let style = crate::config::Style { background_2: String::new(), mark_color: String::new(), ..c.style.clone() };
    Config { background, border, accent, text, style, ..c }
}

// ---------- badges

/// Unread count that an app puts in its own window title: "(3) Discord" or "Telegram (3)".
/// In a browser it would only describe the open tab, so browsers are skipped.
pub fn count(title: &str, app: &str) -> u32 {
    let stem = apps::stem(app).to_lowercase();
    if ["chrome", "msedge", "firefox", "opera", "brave", "vivaldi"].contains(&stem.as_str()) {
        return 0;
    }
    let number = |s: &str| s.trim_end_matches('+').parse::<u32>().ok().filter(|_| s.len() <= 5);
    let t = title.trim();
    let front = t.strip_prefix('(').and_then(|t| t.split_once(')')).filter(|t| t.1.starts_with(' ')).and_then(|t| number(t.0));
    // copies of files also end with such a number, so this form counts only for messengers
    let chat = ["telegram", "whatsapp", "signal", "messenger", "slack", "teams", "viber", "thunderbird"].iter().any(|n| app.to_lowercase().contains(n));
    front.or_else(|| t.strip_suffix(')').filter(|_| chat).and_then(|t| t.rsplit_once('(')).and_then(|t| number(t.1))).unwrap_or(0)
}

// ---------- timer

/// End of the countdown, in seconds since 1970. Kept in a file, so the second dock sees it and it survives a restart.
fn timer_file() -> std::path::PathBuf {
    widgets::folder("timer.txt")
}
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
/// (end, how many seconds it was set to)
pub fn timer() -> Option<(u64, u64)> {
    let t = std::fs::read_to_string(timer_file()).ok()?;
    let (a, b) = t.trim().split_once(' ')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}
pub fn start_timer(seconds: u64) {
    let _ = std::fs::write(timer_file(), format!("{} {seconds}", now() + seconds));
}
pub fn stop_timer() {
    let _ = std::fs::remove_file(timer_file());
}
/// The mouse wheel over the icon adds or removes minutes
pub fn change_timer(minutes: i64) {
    match timer() {
        Some((end, total)) => {
            let left = end.saturating_sub(now()) as i64 + minutes * 60;
            if left > 0 {
                let _ = std::fs::write(timer_file(), format!("{} {}", now() + left as u64, (total as i64 + minutes * 60).max(left)));
            } else {
                stop_timer();
            }
        }
        None if minutes > 0 => start_timer(minutes as u64 * 60),
        None => {}
    }
}
pub fn left(seconds: u64) -> String {
    if seconds >= 3600 { format!("{}:{:02} h", seconds / 3600, seconds / 60 % 60) } else { format!("{}:{:02}", seconds / 60, seconds % 60) }
}

// ---------- profiles

/// A game is an app from a game store's folder. The stores themselves and wallpaper apps don't count.
pub fn is_game(app: &str) -> bool {
    let a = app.to_lowercase().replace('/', "\\");
    [r"\steamapps\common\", r"\epic games\", r"\xboxgames\", r"\gog galaxy\games\", r"\gog games\", r"\riot games\", r"\ubisoft game launcher\games\", r"\ea games\"].iter().any(|d| a.contains(d))
        && ![r"\epic games\launcher\", r"\riot client\", r"\wallpaper_engine\"].iter().any(|d| a.contains(d))
}

/// The profile that should be on automatically right now. A game matters more than the hour.
pub fn wanted(e: &Extras, game: bool, minute: u32) -> Option<String> {
    let (a, b) = (e.hours_from, e.hours_to);
    // from 22:00 to 6:00 crosses midnight
    let hours = if a <= b { (a..b).contains(&minute) } else { minute >= a || minute < b };
    let pick = |on: bool, name: &String| (on && !name.is_empty()).then(|| name.clone());
    pick(e.auto_games && game, &e.games_profile).or_else(|| pick(e.auto_hours && hours, &e.hours_profile))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallpaper_colors_are_readable() {
        // mostly dark blue with a little orange, then gray
        let px: Vec<u8> = (0..1000).flat_map(|i| if i % 10 == 0 { [20, 120, 250, 255] } else { [90, 50, 30, 255] }).collect();
        let (back, vivid) = hues(&px).unwrap();
        assert!((210.0..240.0).contains(&back) && (15.0..40.0).contains(&vivid), "{back} {vivid}");
        assert_eq!(hues(&[128, 128, 128, 255].repeat(500)), None);
        for h in 0..24 {
            for light in [false, true] {
                let p = paints((h as f32 * 15.0, (h * 7 % 24) as f32 * 15.0), light);
                assert!(contrast(&p[0], &p[3]) > 7.0 && contrast(&p[0], &p[2]) > 4.5, "{h} {light} {p:?}");
            }
        }
    }


    #[test]
    fn unread_numbers() {
        for (t, a, n) in [("(3) Discord | #ogólny", r"C:\x\Discord.exe", 3), ("Telegram (12)", r"C:\x\Telegram.exe", 12), ("(99+) Slack", r"C:\slack.exe", 99), ("(4) Gmail - Opera", r"C:\opera.exe", 0), ("Raport (2)", r"C:\Windows\explorer.exe", 0), ("(2024) plan", r"C:\n.exe", 2024), ("(a) b", "x", 0), ("Discord", r"C:\x\Discord.exe", 0), ("(3)", "x", 0)] {
            assert_eq!(count(t, a), n, "{t}");
        }
    }

    #[test]
    fn theme_follows_windows_and_keeps_own_colors() {
        let mut c = Config { background: "#2d1b36".into(), ..Default::default() };
        assert_eq!(themed(c.clone(), true), c);
        c.extras.follow_windows_theme = true;
        assert_eq!(themed(c.clone(), false), c);
        let l = themed(c.clone(), true);
        assert_eq!((l.background.as_str(), l.text.as_str(), &l.accent), ("#f2f3f5", "#14161a", &c.accent));
        let own = Config { background: "#ffffff".into(), ..c };
        assert_eq!(themed(own.clone(), true), own);
        assert_eq!(themed(own, false).background, Config::default().background);
    }

    #[test]
    fn profile_by_game_and_hour() {
        let mut e = Extras { auto_games: true, auto_hours: true, games_profile: "Gry".into(), hours_profile: "Praca".into(), hours_from: 480, hours_to: 960, ..Default::default() };
        let w = |e: &Extras, g, m| wanted(e, g, m).unwrap_or_default();
        assert_eq!((w(&e, false, 479), w(&e, false, 480), w(&e, true, 480), w(&e, false, 960)), ("".into(), "Praca".into(), "Gry".into(), "".into()));
        (e.hours_from, e.hours_to) = (1320, 360);
        assert_eq!((w(&e, false, 1400), w(&e, false, 10), w(&e, false, 700)), ("Praca".into(), "Praca".into(), "".into()));
        e.auto_games = false;
        assert_eq!(w(&e, true, 700), "");
        assert!(is_game(r"D:\Steam\steamapps\common\Portal 2\portal2.exe") && is_game(r"C:\Program Files\Epic Games\Fortnite\a.exe"));
        assert!(!is_game(r"C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe") && !is_game(r"D:\Steam\steam.exe") && !is_game(r"D:\Steam\steamapps\common\wallpaper_engine\wallpaper64.exe"));
    }

    #[test]
    fn second_dock_can_differ() {
        let mut c = Config { pinned: vec!["C:\\a.lnk".into()], top_bar: true, ..Default::default() };
        assert_eq!(second(c.clone()), c);
        c.extras.second_monitor_layout = CLOCK.into();
        let s = second(c);
        assert!(s.pinned.is_empty() && s.clock && s.extras.music && !s.top_bar && !s.open_windows);
    }

    #[test]
    fn countdown_text() {
        assert_eq!((left(0), left(65), left(3600 + 300)), ("0:00".into(), "1:05".into(), "1:05 h".into()));
    }
}

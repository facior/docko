//! Karta Automatyka: motyw za Windows, liczniki na ikonach, minutnik i profile, które włączają się same.
use crate::apps;
use crate::config::{color, ink, Config, Extras};
use crate::{profiles, setup, widgets};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::w;

// ---------- motyw

/// Czy pasek Windows jest teraz jasny
pub fn light() -> bool {
    setup::read(w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("SystemUsesLightTheme")).is_some_and(|b| b.first() == Some(&1))
}

/// Własne kolory zostają w trybie, do którego pasują; w drugim dock bierze gotowe. Akcent się nie zmienia.
pub fn themed(c: Config, light: bool) -> Config {
    let own = ink(color(&c.tlo, 255)) != 0xffffffff;
    if !c.dodatki.motyw || own == light {
        return c;
    }
    let d = Config::default();
    let (tlo, obwodka, tekst) = if light { ("#f2f3f5".into(), "#b4b9c4".into(), "#14161a".into()) } else { (d.tlo, d.obwodka, d.tekst) };
    Config { tlo, obwodka, tekst, ..c }
}

/// Wygląd dodatkowego monitora: "" = taki sam, "@clock" = zegar i muzyka, inaczej nazwa profilu
pub const CLOCK: &str = "@clock";
pub fn second(c: Config) -> Config {
    match c.dodatki.drugi_uklad.clone() {
        n if n.is_empty() || n == c.profil => c,
        n if n == CLOCK => {
            let dodatki = Extras { muzyka: true, kosz: false, ikony_zegara: false, glosnosc: false, wydarzenie: false, pogoda: false, minutnik: false, uklad_okien: false, ..c.dodatki.clone() };
            Config { przypiete: vec![], widzety: vec![], otwarte_okna: false, ikona_docko: false, ikona_windows: false, gorny_pasek: false, zegar: true, dodatki, ..c }
        }
        n => profiles::peek(&n, &c).unwrap_or(c),
    }
}

// ---------- liczniki

/// Liczba nieprzeczytanych, którą program sam wpisuje w tytuł okna: „(3) Discord” albo „Telegram (3)”.
/// W przeglądarce dotyczyłaby tylko otwartej karty, więc ją pomijamy.
pub fn count(title: &str, app: &str) -> u32 {
    let stem = apps::stem(app).to_lowercase();
    if ["chrome", "msedge", "firefox", "opera", "brave", "vivaldi"].contains(&stem.as_str()) {
        return 0;
    }
    let number = |s: &str| s.trim_end_matches('+').parse::<u32>().ok().filter(|_| s.len() <= 5);
    let t = title.trim();
    let front = t.strip_prefix('(').and_then(|t| t.split_once(')')).filter(|t| t.1.starts_with(' ')).and_then(|t| number(t.0));
    // na końcu taki numer mają też kopie plików, więc tylko w komunikatorach
    let chat = ["telegram", "whatsapp", "signal", "messenger", "slack", "teams", "viber", "thunderbird"].iter().any(|n| app.to_lowercase().contains(n));
    front.or_else(|| t.strip_suffix(')').filter(|_| chat).and_then(|t| t.rsplit_once('(')).and_then(|t| number(t.1))).unwrap_or(0)
}

// ---------- minutnik

/// Koniec odliczania, w sekundach od 1970. Zapisany w pliku, więc widzi go też drugi dock i przetrwa ponowne uruchomienie.
fn timer_file() -> std::path::PathBuf {
    widgets::folder("minutnik.txt")
}
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
/// (koniec, na ile sekund ustawiono)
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
/// Kółko myszy nad ikoną dodaje albo odejmuje minuty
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

// ---------- profile

/// Gra to program z folderu sklepu z grami. Same sklepy i tapety się nie liczą.
pub fn is_game(app: &str) -> bool {
    let a = app.to_lowercase().replace('/', "\\");
    [r"\steamapps\common\", r"\epic games\", r"\xboxgames\", r"\gog galaxy\games\", r"\gog games\", r"\riot games\", r"\ubisoft game launcher\games\", r"\ea games\"].iter().any(|d| a.contains(d))
        && ![r"\epic games\launcher\", r"\riot client\", r"\wallpaper_engine\"].iter().any(|d| a.contains(d))
}

/// Profil, który ma być teraz włączony sam. Gra jest ważniejsza niż godzina.
pub fn wanted(e: &Extras, game: bool, minute: u32) -> Option<String> {
    let (a, b) = (e.godzina_od, e.godzina_do);
    // od 22:00 do 6:00 przechodzi przez północ
    let hours = if a <= b { (a..b).contains(&minute) } else { minute >= a || minute < b };
    let pick = |on: bool, name: &String| (on && !name.is_empty()).then(|| name.clone());
    pick(e.auto_gry && game, &e.profil_gry).or_else(|| pick(e.auto_godziny && hours, &e.profil_godziny))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unread_numbers() {
        for (t, a, n) in [("(3) Discord | #ogólny", r"C:\x\Discord.exe", 3), ("Telegram (12)", r"C:\x\Telegram.exe", 12), ("(99+) Slack", r"C:\slack.exe", 99), ("(4) Gmail - Opera", r"C:\opera.exe", 0), ("Raport (2)", r"C:\Windows\explorer.exe", 0), ("(2024) plan", r"C:\n.exe", 2024), ("(a) b", "x", 0), ("Discord", r"C:\x\Discord.exe", 0), ("(3)", "x", 0)] {
            assert_eq!(count(t, a), n, "{t}");
        }
    }

    #[test]
    fn theme_follows_windows_and_keeps_own_colors() {
        let mut c = Config { tlo: "#2d1b36".into(), ..Default::default() };
        assert_eq!(themed(c.clone(), true), c);
        c.dodatki.motyw = true;
        assert_eq!(themed(c.clone(), false), c);
        let l = themed(c.clone(), true);
        assert_eq!((l.tlo.as_str(), l.tekst.as_str(), &l.akcent), ("#f2f3f5", "#14161a", &c.akcent));
        let own = Config { tlo: "#ffffff".into(), ..c };
        assert_eq!(themed(own.clone(), true), own);
        assert_eq!(themed(own, false).tlo, Config::default().tlo);
    }

    #[test]
    fn profile_by_game_and_hour() {
        let mut e = Extras { auto_gry: true, auto_godziny: true, profil_gry: "Gry".into(), profil_godziny: "Praca".into(), godzina_od: 480, godzina_do: 960, ..Default::default() };
        let w = |e: &Extras, g, m| wanted(e, g, m).unwrap_or_default();
        assert_eq!((w(&e, false, 479), w(&e, false, 480), w(&e, true, 480), w(&e, false, 960)), ("".into(), "Praca".into(), "Gry".into(), "".into()));
        (e.godzina_od, e.godzina_do) = (1320, 360);
        assert_eq!((w(&e, false, 1400), w(&e, false, 10), w(&e, false, 700)), ("Praca".into(), "Praca".into(), "".into()));
        e.auto_gry = false;
        assert_eq!(w(&e, true, 700), "");
        assert!(is_game(r"D:\Steam\steamapps\common\Portal 2\portal2.exe") && is_game(r"C:\Program Files\Epic Games\Fortnite\a.exe"));
        assert!(!is_game(r"C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe") && !is_game(r"D:\Steam\steam.exe") && !is_game(r"D:\Steam\steamapps\common\wallpaper_engine\wallpaper64.exe"));
    }

    #[test]
    fn second_dock_can_differ() {
        let mut c = Config { przypiete: vec!["C:\\a.lnk".into()], gorny_pasek: true, ..Default::default() };
        assert_eq!(second(c.clone()), c);
        c.dodatki.drugi_uklad = CLOCK.into();
        let s = second(c);
        assert!(s.przypiete.is_empty() && s.zegar && s.dodatki.muzyka && !s.gorny_pasek && !s.otwarte_okna);
    }

    #[test]
    fn countdown_text() {
        assert_eq!((left(0), left(65), left(3600 + 300)), ("0:00".into(), "1:05".into(), "1:05 h".into()));
    }
}

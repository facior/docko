//! Updates. The address of the file describing the version is built in at compile time (DOCKO_UPDATES), so
//! it can't be swapped in the settings. Without an address the program connects nowhere.
use crate::{auto, fetch, setup, widgets};
use serde::Deserialize;
use std::path::Path;
use windows::core::{w, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const SOURCE: Option<&str> = option_env!("DOCKO_UPDATES");
pub const NOW: &str = env!("CARGO_PKG_VERSION");
pub const PAGE: &str = "https://github.com/facior/docko";

#[derive(Deserialize)]
struct Release {
    // older versions of Docko read these keys too, so they stay
    #[serde(rename = "wersja")]
    version: String,
    #[serde(rename = "plik")]
    file: String,
    sha256: String,
    #[serde(default)]
    pl: Vec<String>,
    #[serde(default)]
    en: Vec<String>,
}

/// What changed, in short, for the question about installing. Text from the network, so its length is limited.
fn notes(r: &Release) -> String {
    let v = if crate::lang::polish() { &r.pl } else { &r.en };
    let mut t: String = v.iter().take(8).map(|n| format!("• {}\n", n.chars().filter(|c| !c.is_control()).take(120).collect::<String>())).collect();
    if v.len() > 8 {
        t += "…\n";
    }
    if !t.is_empty() {
        t += "\n";
    }
    t
}

fn numbers(v: &str) -> Option<[u32; 3]> {
    let p: Vec<u32> = v.trim().split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    p.try_into().ok()
}

fn newer(v: &str) -> bool {
    numbers(v).zip(numbers(NOW)).is_some_and(|(v, n)| v > n)
}

fn sha256(b: &[u8]) -> String {
    let mut h = [0u8; 32];
    let ok = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, b, &mut h) }.is_ok();
    if ok { h.iter().map(|b| format!("{b:02x}")).collect() } else { String::new() }
}

/// File with the last check: the time and the newest version found
fn last() -> (u64, String) {
    let t = std::fs::read_to_string(widgets::folder("update.txt")).unwrap_or_default();
    let mut p = t.split_whitespace();
    (p.next().and_then(|n| n.parse().ok()).unwrap_or(0), p.next().unwrap_or("").into())
}

fn remember(version: &str) {
    let _ = std::fs::write(widgets::folder("update.txt"), format!("{} {version}", auto::now()));
}

/// Once a day; a file remembers it, so that a restart doesn't ask again
pub fn due() -> bool {
    let (at, version) = last();
    let due = SOURCE.is_some() && auto::now().saturating_sub(at) > 86_400;
    if due {
        remember(&version);
    }
    due
}

/// Windows may fail to pass longer addresses to the browser
pub const LONGEST: usize = 2000;

/// Text to put in an address
pub fn encode(t: &str) -> String {
    t.replace("\r\n", "\n").bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") }).collect()
}

/// Address of a new issue with the content filled in. Only the user sends it, on GitHub's website, so the program
/// contains no key to any account.
pub fn idea(title: &str, text: &str) -> Result<String, String> {
    if title.trim().is_empty() {
        return Err("Wpisz tytuł pomysłu".into());
    }
    let u = format!("{PAGE}/issues/new?title={}&body={}", encode(title.trim()), encode(format!("{}\n\n---\nDocko {NOW}", text.trim()).trim_start()));
    if u.len() > LONGEST { Err("Opis jest za długi. Skróć go, a resztę dopiszesz na GitHubie".into()) } else { Ok(u) }
}

/// The status shown in the settings; true = a new version is waiting
pub fn state() -> (String, bool) {
    let (at, version) = last();
    describe(&version, auto::now().saturating_sub(at))
}

fn describe(version: &str, ago: u64) -> (String, bool) {
    if newer(version) {
        (format!("Dostępna {version}"), true)
    } else if !version.is_empty() && ago < 86_400 {
        ("Masz najnowszą".into(), false)
    } else {
        ("Sprawdź aktualizacje".into(), false)
    }
}

/// A separate process, so that networking doesn't stay in the dock's memory
pub fn check(manual: bool, then: impl FnOnce() + Send + 'static) {
    let Ok(e) = std::env::current_exe() else { return };
    if let Ok(mut p) = std::process::Command::new(e).args(["--aktualizacja", if manual { "teraz" } else { "" }]).spawn() {
        std::thread::spawn(move || {
            let _ = p.wait();
            then();
        });
    }
}

/// The `--aktualizacja [teraz] [--zgoda]` process
pub fn run(manual: bool, agreed: bool) {
    match find() {
        Ok(None) if manual && !agreed => { setup::ask("Masz najnowszą wersję Docko.", MB_OK | MB_ICONINFORMATION); }
        Ok(None) => {}
        Ok(Some(r)) => {
            if agreed || setup::ask(&format!("Jest nowa wersja Docko: {}\n\n{}Pobrać ją i zainstalować? Windows poprosi o zgodę administratora, Docko uruchomi się ponownie, a ustawienia zostaną.", r.version, notes(&r)), MB_YESNO | MB_ICONQUESTION) == IDYES {
                if let Err(e) = install(&r) {
                    if agreed { eprintln!("{e}") } else { setup::failed(Err(e)) }
                }
            }
        }
        Err(e) if manual && !agreed => setup::failed(Err(format!("Nie udało się sprawdzić aktualizacji: {e}"))),
        Err(_) => {}
    }
}

fn find() -> Result<Option<Release>, String> {
    let r: Release = toml::from_str(&fetch::get(SOURCE.ok_or("Ta wersja nie ma jeszcze adresu aktualizacji")?)?).map_err(|_| "Zły opis wersji")?;
    // it comes from the network, so only a valid number is remembered
    numbers(&r.version).ok_or("Zły opis wersji")?;
    remember(r.version.trim());
    Ok(newer(&r.version).then_some(r))
}

fn install(r: &Release) -> Result<(), String> {
    let new = fetch::bytes(&r.file)?;
    if !new.starts_with(b"MZ") || !sha256(&new).eq_ignore_ascii_case(r.sha256.trim()) {
        return Err("Pobrany plik jest uszkodzony albo podmieniony. Nic nie zmieniono.".into());
    }
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if setup::standard(&me) {
        return elevated(new, &r.sha256);
    }
    let (fresh, old) = (me.with_file_name("docko-new.exe"), me.with_file_name("docko-previous.exe"));
    let err = |e: std::io::Error| format!("Nie udało się zapisać plików: {e}");
    std::fs::write(&fresh, new).map_err(err)?;
    if !stop(&me) {
        let _ = std::fs::remove_file(&fresh);
        return Err("Zamknij działające Docko i spróbuj jeszcze raz.".into());
    }
    // a running file can't be overwritten, but it can be renamed
    let _ = std::fs::remove_file(&old);
    let r = std::fs::rename(&me, &old).and_then(|_| std::fs::rename(&fresh, &me).inspect_err(|_| { let _ = std::fs::rename(&old, &me); })).map_err(err);
    let test = std::env::args().filter(|a| a == "--test");
    let start = std::process::Command::new(&me).args(test).current_dir(me.parent().unwrap_or(Path::new("."))).spawn();
    r?;
    start.map(|_| ()).map_err(err)
}

/// The downloaded program installs itself with administrator rights. It lies in a folder that other programs can write
/// to, so from the check until the end it stays open in a way that nobody can change or replace it.
fn elevated(new: Vec<u8>, sum: &str) -> Result<(), String> {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    let err = |e: std::io::Error| format!("Nie udało się zapisać plików: {e}");
    let dir = std::env::temp_dir().join(format!("docko-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(err)?;
    let file = dir.join("Docko-Setup.exe");
    let r = (|| {
        std::fs::write(&file, new).map_err(err)?;
        let mut held = std::fs::OpenOptions::new().read(true).share_mode(1 /* others may only read */).open(&file).map_err(err)?;
        let mut b = vec![];
        held.read_to_end(&mut b).map_err(err)?;
        if !sha256(&b).eq_ignore_ascii_case(sum.trim()) {
            return Err("Pobrany plik jest uszkodzony albo podmieniony. Nic nie zmieniono.".into());
        }
        setup::elevate(&file, setup::PLACE)
    })();
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir(&dir);
    r?;
    setup::restart(true, None)
}

/// Asks the dock started from the same file to close and waits until it ends
fn stop(me: &Path) -> bool {
    unsafe {
        let mut last = None;
        while let Ok(h) = FindWindowExW(None, last, w!("DockPrototyp"), None) {
            last = Some(h);
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid) else { continue };
            let (mut b, mut n) = ([0u16; 1024], 1024);
            let same = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok() && Path::new(&crate::apps::wide(&b)) == me;
            let mut gone = true;
            if same {
                let _ = PostMessageW(Some(h), crate::QUIT, WPARAM(0), LPARAM(0));
                gone = WaitForSingleObject(p, 15_000) == WAIT_OBJECT_0;
            }
            let _ = CloseHandle(p);
            if same {
                return gone;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_in_question() {
        let r = |t: &str| toml::from_str::<Release>(&format!("wersja = '1.0.0'\nplik = ''\nsha256 = ''\n{t}")).unwrap();
        assert_eq!(notes(&r("")), "");
        let many = notes(&r(&format!("en = [{}]", "'a\tb', ".replace("\t", "").repeat(9))));
        assert!(many.starts_with("• ab\n") && many.ends_with("…\n\n") && many.lines().count() == 10);
    }

    #[test]
    fn idea_address() {
        let u = idea(" Żółw & co ", "a b\r\nc#?").unwrap();
        assert!(u.starts_with("https://github.com/facior/docko/issues/new?title=%C5%BB%C3%B3%C5%82w+%26+co&body=a+b%0Ac%23%3F%0A%0A---%0ADocko+"), "{u}");
        assert!(idea("  ", "x").is_err() && idea("a", &"ż".repeat(400)).is_err() && idea("a", &"b".repeat(1500)).is_ok());
    }

    #[test]
    fn state_in_settings() {
        assert_eq!(describe("99.0.0", 9_999_999), ("Dostępna 99.0.0".into(), true));
        assert_eq!(describe(NOW, 60).0, "Masz najnowszą");
        assert_eq!(describe(NOW, 90_000).0, "Sprawdź aktualizacje");
        assert_eq!(describe("", 0).0, "Sprawdź aktualizacje");
    }

    #[test]
    fn versions_and_checksum() {
        let [a, b, c] = numbers(NOW).unwrap();
        assert!(newer(&format!("{a}.{b}.{}", c + 1)) && newer(&format!("{a}.{}.0", b + 1)));
        assert!(!newer(NOW) && !newer("0.0.1") && !newer("9") && !newer("9.x.1"));
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    /// GitHub's real redirects on a public file; needs internet: cargo test github -- --ignored
    #[test]
    #[ignore]
    fn github_redirects() {
        let b = fetch::bytes("https://github.com/microsoft/winget-cli/releases/latest/download/Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.txt").unwrap();
        assert!(b.len() >= 64 && b[..64].iter().all(u8::is_ascii_hexdigit), "{} B", b.len());
    }
}

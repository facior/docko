//! Podpięte kalendarze. Dock tylko czyta gotową listę wydarzeń; pobiera ją osobny, krótko żyjący proces (fetch.rs).
//! Hasła i tajne linki leżą w Menedżerze poświadczeń Windows, lista wydarzeń jest zaszyfrowana kontem użytkownika.
use crate::widgets::folder;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::{Credentials::*, Cryptography::*};

const EVERY: Duration = Duration::from_secs(15 * 60);
pub const COLORS: [&str; 7] = ["#4ca0ff", "#ff8f6b", "#7ccf8f", "#f58fb8", "#a78bfa", "#dcb98a", "#4fc4c4"];

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Icloud,
    Google,
    Outlook,
    Caldav,
    Link,
    #[serde(rename = "file", alias = "plik")]
    Plik,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Account {
    pub id: String,
    #[serde(rename = "kind", alias = "rodzaj")]
    pub rodzaj: Kind,
    #[serde(rename = "name", alias = "nazwa")]
    pub nazwa: String,
    #[serde(rename = "color", alias = "kolor")]
    pub kolor: String,
    #[serde(default)]
    #[serde(rename = "server", alias = "serwer")]
    pub serwer: String,
    #[serde(default)]
    #[serde(rename = "user", alias = "uzytkownik")]
    pub uzytkownik: String,
    #[serde(default)]
    #[serde(rename = "file", alias = "plik")]
    pub plik: String,
}

#[derive(Default, Deserialize, Serialize)]
struct Accounts {
    #[serde(default)]
    #[serde(rename = "account", alias = "konto")]
    konto: Vec<Account>,
}

/// Dni liczone od 1970-01-01, minuty od północy; `from_min` = -1 oznacza cały dzień
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub account: String,
    pub day: i64,
    pub from_min: i32,
    /// ostatni dzień, włącznie
    pub last: i64,
    pub to_min: i32,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub account: String,
    pub ok: bool,
    pub text: String,
}

#[derive(Default)]
struct State {
    loaded: bool,
    accounts: Vec<Account>,
    events: Vec<Event>,
    status: Vec<Status>,
    stamp: Option<SystemTime>,
    version: u32,
    child: Option<std::process::Child>,
    last_run: Option<Instant>,
    again: bool,
    reminded: Vec<(i64, i32, String)>,
}

thread_local!(static STATE: RefCell<State> = RefCell::new(State::default()));

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if !s.loaded {
            s.loaded = true;
            s.accounts = accounts_on_disk();
            s.reload();
        }
        f(&mut s)
    })
}

fn dir() -> PathBuf {
    folder("kalendarze")
}

pub fn accounts_on_disk() -> Vec<Account> {
    std::fs::read_to_string(dir().join("konta.toml")).ok().and_then(|t| toml::from_str::<Accounts>(&t).ok()).unwrap_or_default().konto
}

fn write(name: &str, data: &[u8]) -> Result<(), String> {
    let (path, tmp) = (dir().join(name), dir().join(format!("{name}.tmp")));
    std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(&tmp, data)).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| e.to_string())
}

fn save_accounts(v: &[Account]) -> Result<(), String> {
    write("konta.toml", toml::to_string(&Accounts { konto: v.to_vec() }).map_err(|e| e.to_string())?.as_bytes())
}

/// Szyfrowanie kluczem konta Windows: kopia pliku jest bezużyteczna na innym komputerze
fn crypt(data: &[u8], lock: bool) -> Option<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as _ };
        let mut out = CRYPT_INTEGER_BLOB::default();
        if lock {
            CryptProtectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData as _)));
        Some(v)
    }
}

fn encode(events: &[Event], status: &[Status]) -> String {
    let clean = |s: &str| s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(160).collect::<String>();
    let mut t = String::new();
    for s in status {
        t += &format!("S\t{}\t{}\t{}\n", s.account, s.ok as u8, clean(&s.text));
    }
    for e in events {
        t += &format!("E\t{}\t{}\t{}\t{}\t{}\t{}\n", e.account, e.day, e.from_min, e.last, e.to_min, clean(&e.title));
    }
    t
}

fn decode(t: &str) -> (Vec<Event>, Vec<Status>) {
    let (mut events, mut status) = (vec![], vec![]);
    for l in t.lines() {
        match l.split('\t').collect::<Vec<_>>()[..] {
            ["S", a, ok, text] => status.push(Status { account: a.into(), ok: ok == "1", text: text.into() }),
            ["E", a, d, f, l, t, title] => {
                if let (Ok(day), Ok(from_min), Ok(last), Ok(to_min)) = (d.parse(), f.parse(), l.parse(), t.parse()) {
                    events.push(Event { account: a.into(), day, from_min, last, to_min, title: title.into() });
                }
            }
            _ => {}
        }
    }
    (events, status)
}

pub fn read_cache() -> (Vec<Event>, Vec<Status>) {
    std::fs::read(dir().join("wydarzenia.dat")).ok().and_then(|d| crypt(&d, false)).and_then(|d| String::from_utf8(d).ok()).map(|t| decode(&t)).unwrap_or_default()
}

pub fn write_cache(events: &[Event], status: &[Status]) -> Result<(), String> {
    write("wydarzenia.dat", &crypt(encode(events, status).as_bytes(), true).ok_or("Nie udało się zaszyfrować wydarzeń")?)
}

fn target(id: &str) -> HSTRING {
    HSTRING::from(format!("Dock kalendarz {id}"))
}

fn save_secret(id: &str, user: &str, secret: &str) -> Result<(), String> {
    let (t, u, mut b) = (target(id), HSTRING::from(user), secret.as_bytes().to_vec());
    let c = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(t.as_ptr() as _),
        UserName: PWSTR(u.as_ptr() as _),
        CredentialBlobSize: b.len() as u32,
        CredentialBlob: b.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    unsafe { CredWriteW(&c, 0) }.map_err(|_| "Windows nie zapisał hasła w Menedżerze poświadczeń".into())
}

pub fn secret(id: &str) -> Option<String> {
    unsafe {
        let mut p = std::ptr::null_mut();
        CredReadW(&target(id), CRED_TYPE_GENERIC, None, &mut p).ok()?;
        let c = &*p;
        let v = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec();
        CredFree(p as _);
        String::from_utf8(v).ok()
    }
}

/// Dodaje kalendarz i od razu go pobiera. `secret` to hasło albo tajny link.
pub fn connect(mut a: Account, secret: &str) -> Result<(), String> {
    a.id = format!("{:x}", SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis());
    a.kolor = with(|s| COLORS.iter().find(|c| !s.accounts.iter().any(|a| a.kolor == **c)).unwrap_or(&COLORS[0]).to_string());
    if !secret.is_empty() {
        save_secret(&a.id, &a.uzytkownik, secret)?;
    }
    let id = a.id.clone();
    let r = with(|s| {
        s.accounts.push(a);
        s.version += 1;
        save_accounts(&s.accounts)
    });
    if r.is_err() {
        remove(&id);
        return r;
    }
    sync_now();
    r
}

/// Usuwa zapisane hasło lub link
pub fn forget(id: &str) {
    unsafe { let _ = CredDeleteW(&target(id), CRED_TYPE_GENERIC, None); }
}

pub fn remove(id: &str) {
    forget(id);
    with(|s| {
        s.accounts.retain(|a| a.id != id);
        s.events.retain(|e| e.account != id);
        s.status.retain(|e| e.account != id);
        s.version += 1;
        let _ = save_accounts(&s.accounts);
        // także z pliku na dysku
        let _ = write_cache(&s.events, &s.status);
        s.stamp = cache_stamp();
        // trwające pobieranie znało jeszcze to konto
        s.again |= s.child.is_some();
    });
}

pub fn next_color(id: &str) {
    with(|s| {
        if let Some(a) = s.accounts.iter_mut().find(|a| a.id == id) {
            let i = COLORS.iter().position(|c| *c == a.kolor).map_or(0, |i| (i + 1) % COLORS.len());
            a.kolor = COLORS[i].into();
        }
        s.version += 1;
        let _ = save_accounts(&s.accounts);
    });
}

fn cache_stamp() -> Option<SystemTime> {
    std::fs::metadata(dir().join("wydarzenia.dat")).and_then(|m| m.modified()).ok()
}

impl State {
    fn reload(&mut self) {
        self.stamp = cache_stamp();
        (self.events, self.status) = read_cache();
        let known = |id: &str| self.accounts.iter().any(|a| a.id == id);
        self.events.retain(|e| known(&e.account));
        self.events.sort_by(|a, b| (a.day, a.from_min, &a.title).cmp(&(b.day, b.from_min, &b.title)));
        self.version += 1;
    }

    fn start(&mut self, asked: bool) {
        self.last_run = Some(Instant::now());
        self.again = false;
        self.version += 1;
        self.child = std::env::current_exe().ok().and_then(|e| std::process::Command::new(e).arg("--kalendarze").args(asked.then_some("teraz")).spawn().ok());
    }
}

pub fn sync_now() {
    with(|s| if s.child.is_some() { s.again = true } else if !s.accounts.is_empty() { s.start(true) });
}

/// Co sekundę: odbiera wynik pobierania, a co 15 minut zaczyna następne.
pub fn tick(in_use: bool) {
    with(|s| {
        if let Some(c) = &mut s.child {
            match c.try_wait() {
                Ok(None) if s.last_run.is_some_and(|t| t.elapsed() < Duration::from_secs(180)) => return,
                Ok(None) => { let _ = c.kill(); }
                _ => {}
            }
            s.child = None;
            s.version += 1;
            if s.again {
                s.start(true);
            }
        }
        if cache_stamp() != s.stamp {
            s.reload();
        }
        if in_use && !s.accounts.is_empty() && s.child.is_none() && s.last_run.is_none_or(|t| t.elapsed() > EVERY) {
            s.start(false);
        }
    });
}

pub fn version() -> u32 {
    with(|s| s.version)
}

/// (konto, opis stanu, czy błąd)
pub fn overview() -> Vec<(Account, String, bool)> {
    with(|s| {
        let busy = s.child.is_some();
        s.accounts
            .iter()
            .map(|a| match s.status.iter().find(|x| x.account == a.id) {
                Some(x) => (a.clone(), x.text.clone(), !x.ok),
                None => (a.clone(), if busy { "Pobieram wydarzenia…".into() } else { "Jeszcze nie pobrano".into() }, false),
            })
            .collect()
    })
}

pub fn any() -> bool {
    with(|s| !s.accounts.is_empty())
}

fn color(s: &State, e: &Event) -> String {
    s.accounts.iter().find(|a| a.id == e.account).map_or(COLORS[0].into(), |a| a.kolor.clone())
}

/// Do trzech różnych kolorów kropek pod dniem
pub fn dots(day: i64) -> Vec<String> {
    with(|s| {
        let mut v: Vec<String> = vec![];
        for e in s.events.iter().filter(|e| e.day <= day && day <= e.last) {
            let c = color(s, e);
            if !v.contains(&c) && v.len() < 3 {
                v.push(c);
            }
        }
        v
    })
}

pub fn on_day(day: i64) -> Vec<(Event, String)> {
    with(|s| s.events.iter().filter(|e| e.day <= day && day <= e.last).map(|e| (e.clone(), color(s, e))).collect())
}

/// Trwające i nadchodzące
pub fn upcoming(day: i64, min: i32, n: usize) -> Vec<(Event, String)> {
    with(|s| s.events.iter().filter(|e| e.last > day || (e.last == day && (e.from_min < 0 || e.to_min > min || (e.day == day && e.from_min >= min)))).take(n).map(|e| (e.clone(), color(s, e))).collect())
}

/// Wydarzenia zaczynające się w ciągu `ahead` minut, każde tylko raz: (wydarzenie, kolor, za ile minut)
pub fn due(day: i64, min: i32, ahead: i32) -> Vec<(Event, String, i32)> {
    with(|s| {
        let left = |e: &Event| (e.day - day) as i32 * 1440 + e.from_min - min;
        let v: Vec<_> = s
            .events
            .iter()
            .filter(|e| e.from_min >= 0 && (day..=day + 1).contains(&e.day) && (0..=ahead).contains(&left(e)))
            .filter(|e| !s.reminded.iter().any(|r| (r.0, r.1, &r.2) == (e.day, e.from_min, &e.title)))
            .map(|e| (e.clone(), color(s, e), left(e)))
            .collect();
        s.reminded.retain(|r| r.0 >= day);
        s.reminded.extend(v.iter().map(|(e, ..)| (e.day, e.from_min, e.title.clone())));
        v
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polish_accounts_still_load() {
        let a: Accounts = toml::from_str("[[konto]]\nid = 'k1'\nrodzaj = 'plik'\nnazwa = 'Dom'\nkolor = '#112233'\nserwer = 's'\nuzytkownik = 'u'\nplik = 'a.ics'").unwrap();
        assert_eq!((a.konto[0].rodzaj, a.konto[0].plik.as_str(), a.konto[0].uzytkownik.as_str()), (Kind::Plik, "a.ics", "u"));
        let t = toml::to_string(&a).unwrap();
        assert!(t.contains("[[account]]") && t.contains("kind = \"file\"") && t.contains("user = \"u\""), "{t}");
        assert_eq!(toml::from_str::<Accounts>(&t).unwrap().konto, a.konto);
    }


    #[test]
    fn cache_round_trip_is_encrypted() {
        let e = vec![Event { account: "a".into(), day: 5, from_min: -1, last: 6, to_min: 0, title: "Żółty\tdzień\n!".into() }];
        let st = vec![Status { account: "a".into(), ok: false, text: "błąd".into() }];
        let locked = crypt(encode(&e, &st).as_bytes(), true).unwrap();
        assert!(!String::from_utf8_lossy(&locked).contains("dzie"));
        let (e2, st2) = decode(&String::from_utf8(crypt(&locked, false).unwrap()).unwrap());
        assert_eq!((e2[0].title.as_str(), e2[0].last, st2), ("Żółty dzień !", 6, st));
        assert_eq!(decode("E\tx\nśmieci\nE\ta\tb\tc\td\te\tf").0, []);
    }
}

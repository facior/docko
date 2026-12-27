//! Connected calendars. The dock only reads a ready list of events; a separate short-lived process downloads it (fetch.rs).
//! Passwords and secret links are kept in Windows Credential Manager, and the event list is encrypted with the user's account.
use crate::widgets::folder;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::{Credentials::*, Cryptography::*};

const EVERY: Duration = Duration::from_secs(5 * 60);
pub const COLORS: [&str; 7] = ["#4ca0ff", "#ff8f6b", "#7ccf8f", "#f58fb8", "#a78bfa", "#dcb98a", "#4fc4c4"];

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Icloud,
    Google,
    Outlook,
    Caldav,
    Link,
    #[serde(alias = "plik")]
    File,
    /// calculated by the program
    Holidays,
    /// events kept only on this computer
    Local,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Account {
    pub id: String,
    #[serde(alias = "rodzaj")]
    pub kind: Kind,
    #[serde(alias = "nazwa")]
    pub name: String,
    #[serde(alias = "kolor")]
    pub color: String,
    #[serde(default)]
    #[serde(alias = "serwer")]
    pub server: String,
    #[serde(default)]
    #[serde(alias = "uzytkownik")]
    pub user: String,
    #[serde(default)]
    #[serde(alias = "plik")]
    pub file: String,
    /// holidays: also the days that are not free from work
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all: bool,
}

#[derive(Default, Deserialize, Serialize)]
struct Accounts {
    #[serde(default)]
    #[serde(alias = "konto")]
    account: Vec<Account>,
    /// holidays were already added on their own; after removing them they don't come back
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    holidays_added: bool,
    /// the calendar chosen for the last new event
    #[serde(default, skip_serializing_if = "String::is_empty")]
    last_target: String,
    /// (new account, calendar it takes the place of once its events are here)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    replaces: Vec<(String, String)>,
}

/// One file on the server or on this computer: an event or a whole series
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Resource {
    pub account: String,
    pub url: String,
    /// version on the server; empty = unknown
    pub etag: String,
    pub text: String,
}

/// A calendar on an account that accepts new events
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Target {
    pub account: String,
    pub name: String,
    pub url: String,
}

/// Everything needed to change events
#[derive(Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Editable {
    pub targets: Vec<Target>,
    pub resources: Vec<Resource>,
}

/// A change waiting to be sent; an empty text deletes
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Change {
    pub to: Resource,
    /// not on the server yet
    pub new: bool,
}

/// Days counted from 1970-01-01, minutes from midnight; `from_min` = -1 means an all-day event
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Event {
    pub account: String,
    pub day: i64,
    pub from_min: i32,
    /// the last day, inclusive
    pub last: i64,
    pub to_min: i32,
    pub title: String,
    /// minutes before the start set in the event itself
    pub before: Option<i32>,
    /// address of the resource; empty = read only
    pub resource: String,
    /// which occurrence of the series it is
    pub key: String,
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
    replaces: Vec<(String, String)>,
    holidays_added: bool,
    last_target: String,
}

thread_local!(static STATE: RefCell<State> = RefCell::new(State::default()));

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if !s.loaded {
            s.loaded = true;
            let a = stored().unwrap_or_default();
            (s.accounts, s.holidays_added, s.last_target, s.replaces) = (a.account, a.holidays_added, a.last_target, a.replaces);
            s.reload();
        }
        f(&mut s)
    })
}

fn dir() -> PathBuf {
    folder("calendars")
}

/// None = the file is there, but can't be read
fn stored() -> Option<Accounts> {
    match std::fs::read_to_string(dir().join("accounts.toml")) {
        Ok(t) => toml::from_str(&t).ok(),
        Err(e) => (e.kind() == std::io::ErrorKind::NotFound).then(Accounts::default),
    }
}

pub fn accounts_on_disk() -> Vec<Account> {
    stored().unwrap_or_default().account
}

fn write(name: &str, data: &[u8]) -> Result<(), String> {
    let (path, tmp) = (dir().join(name), dir().join(format!("{name}.tmp")));
    std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(&tmp, data)).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| e.to_string())
}

fn save_accounts(s: &State) -> Result<(), String> {
    write("accounts.toml", toml::to_string(&Accounts { account: s.accounts.clone(), holidays_added: s.holidays_added, last_target: s.last_target.clone(), replaces: s.replaces.clone() }).map_err(|e| e.to_string())?.as_bytes())
}

/// Encryption with the Windows account key: a copy of the file is useless on another computer
pub fn crypt(data: &[u8], lock: bool) -> Option<Vec<u8>> {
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
        let before = e.before.map(|b| b.to_string()).unwrap_or_default();
        t += &format!("E\t{}\t{}\t{}\t{}\t{}\t{}\t{before}\t{}\t{}\n", e.account, e.day, e.from_min, e.last, e.to_min, clean(&e.title), e.resource.replace(char::is_control, ""), e.key);
    }
    t
}

fn decode(t: &str) -> (Vec<Event>, Vec<Status>) {
    let (mut events, mut status) = (vec![], vec![]);
    for l in t.lines() {
        match l.split('\t').collect::<Vec<_>>()[..] {
            ["S", a, ok, text] => status.push(Status { account: a.into(), ok: ok == "1", text: text.into() }),
            ["E", a, d, f, l, t, title, ref rest @ ..] => {
                if let (Ok(day), Ok(from_min), Ok(last), Ok(to_min)) = (d.parse(), f.parse(), l.parse(), t.parse()) {
                    events.push(Event { account: a.into(), day, from_min, last, to_min, title: title.into(), before: rest.first().and_then(|b| b.parse().ok()), resource: rest.get(1).unwrap_or(&"").to_string(), key: rest.get(2).unwrap_or(&"").to_string() });
                }
            }
            _ => {}
        }
    }
    (events, status)
}

pub fn read_cache() -> (Vec<Event>, Vec<Status>) {
    std::fs::read(dir().join("events.dat")).ok().and_then(|d| crypt(&d, false)).and_then(|d| String::from_utf8(d).ok()).map(|t| decode(&t)).unwrap_or_default()
}

pub fn write_cache(events: &[Event], status: &[Status]) -> Result<(), String> {
    write("events.dat", &crypt(encode(events, status).as_bytes(), true).ok_or("Nie udało się zaszyfrować wydarzeń")?)
}

fn read_secret_file<T: for<'a> Deserialize<'a> + Default>(name: &str) -> T {
    std::fs::read(dir().join(name)).ok().and_then(|d| crypt(&d, false)).and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
}

fn write_secret_file<T: Serialize>(name: &str, v: &T) -> Result<(), String> {
    write(name, &crypt(&serde_json::to_vec(v).map_err(|e| e.to_string())?, true).ok_or("Nie udało się zaszyfrować wydarzeń")?)
}

pub fn editable() -> Editable {
    read_secret_file("editable.dat")
}

pub fn write_editable(e: &Editable) -> Result<(), String> {
    write_secret_file("editable.dat", e)
}

/// Events kept only on this computer
pub fn local() -> Vec<Resource> {
    read_secret_file("local.dat")
}

/// Changes waiting to be sent, oldest first: (file name, change)
pub fn changes() -> Vec<(String, Change)> {
    let mut v: Vec<String> = std::fs::read_dir(dir().join("changes")).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".dat")).collect()).unwrap_or_default();
    v.sort();
    v.into_iter().map(|n| format!("changes/{n}")).map(|p| { let c: Change = read_secret_file(&p); (p, c) }).filter(|(_, c)| !c.to.url.is_empty()).collect()
}

/// The server took the change. When the user has changed the event again meanwhile, the newer text is still to be sent.
pub fn sent(name: &str, c: &Change) {
    let now: Change = read_secret_file(name);
    if now == *c || now.to.url.is_empty() {
        let _ = std::fs::remove_file(dir().join(name));
    } else {
        let _ = write_secret_file(name, &Change { to: Resource { etag: String::new(), ..now.to }, new: false });
    }
}

pub const LOCAL: &str = "local";

/// Where a new event can go: (address, name). LOCAL is the calendar on this computer.
pub fn targets() -> Vec<(String, String)> {
    with(|s| {
        let named = |id: &str| s.accounts.iter().find(|a| a.id == id).map(|a| a.name.clone());
        let mut v: Vec<_> = editable().targets.into_iter().filter_map(|t| Some((t.url, format!("{}: {}", named(&t.account)?, t.name)))).collect();
        v.push((LOCAL.into(), named(LOCAL).unwrap_or("Docko".into())));
        // Google only gives a link for reading, so its page takes over
        v.extend(s.accounts.iter().filter(|a| a.kind == Kind::Google).map(|a| (format!("{GOOGLE}{}", a.id), a.name.clone())));
        // the last choice comes first
        if let Some(i) = v.iter().position(|t| t.0 == s.last_target) {
            let t = v.remove(i);
            v.insert(0, t);
        }
        v
    })
}

/// marks a target that opens the Google Calendar page
pub const GOOGLE: &str = "google:";

/// Is there an account where events can be saved online
pub fn online() -> bool {
    with(|s| s.accounts.iter().any(|a| matches!(a.kind, Kind::Icloud | Kind::Caldav)))
}

/// A new account may bring the events of links connected earlier. Such links leave the list once the account works.
fn replace_links(s: &mut State, new: &str) {
    let old: Vec<_> = s.accounts.iter().filter(|a| a.kind == Kind::Link).map(|a| (new.to_string(), a.id.clone())).collect();
    s.replaces.extend(old);
    // new events go to the account from now on
    if s.last_target == LOCAL {
        s.last_target.clear();
    }
}

/// Does the account have every event of the link
fn covers(events: &[Event], account: &str, link: &str) -> bool {
    let of = |id: &str| events.iter().filter(|e| e.account == id).map(|e| (e.day, e.from_min, e.last, e.to_min, e.title.clone())).collect::<std::collections::HashSet<_>>();
    let (all, part) = (of(account), of(link));
    !part.is_empty() && part.is_subset(&all)
}

/// Removes the links doubled by an account that already works
pub fn settle() {
    let done: Vec<String> = with(|s| {
        if s.replaces.is_empty() || s.child.is_some() {
            return vec![];
        }
        let known: Vec<_> = std::mem::take(&mut s.replaces).into_iter().filter(|(new, old)| [new, old].iter().all(|id| s.accounts.iter().any(|a| a.id == **id))).collect();
        let (check, wait): (Vec<_>, Vec<_>) = known.into_iter().partition(|(new, _)| s.status.iter().any(|x| x.account == *new && x.ok));
        s.replaces = wait;
        let done = check.into_iter().filter(|(new, old)| covers(&s.events, new, old)).map(|p| p.1).collect();
        let _ = save_accounts(s);
        done
    });
    done.iter().for_each(|id| remove(id));
}

pub fn remember_target(url: &str) {
    with(|s| {
        s.last_target = url.into();
        let _ = save_accounts(s);
    });
}

/// The current text of an event that can be changed, also before it reaches the server
pub fn resource(url: &str) -> Option<Resource> {
    let waiting = changes().into_iter().map(|c| c.1.to).find(|r| r.url == url);
    waiting.or_else(|| local().into_iter().chain(editable().resources).find(|r| r.url == url)).filter(|r| !r.text.is_empty())
}

/// A new event; `target` comes from `targets`
pub fn add(target: &str, id: &str, text: String) -> Result<(), String> {
    if target == LOCAL {
        with(|s| {
            if !s.accounts.iter().any(|a| a.id == LOCAL) {
                let color = COLORS.iter().find(|c| !s.accounts.iter().any(|a| a.color == **c)).unwrap_or(&COLORS[0]).to_string();
                s.accounts.push(Account { id: LOCAL.into(), kind: Kind::Local, name: "Docko".into(), color, server: String::new(), user: String::new(), file: String::new(), all: false });
            }
            save_accounts(s)
        })?;
        return put(Resource { account: LOCAL.into(), url: format!("{LOCAL}:{id}"), etag: String::new(), text }, true);
    }
    let t = editable().targets.into_iter().find(|t| t.url == target).ok_or("Nie ma już tego kalendarza")?;
    put(Resource { account: t.account, url: format!("{}/{id}.ics", target.trim_end_matches('/')), etag: String::new(), text }, true)
}

/// Saves a changed event; an empty text deletes it. The screen shows it at once, the server gets it in a moment.
pub fn put(r: Resource, new: bool) -> Result<(), String> {
    if r.account == LOCAL {
        let mut v = local();
        v.retain(|o| o.url != r.url);
        if !r.text.is_empty() {
            v.push(r);
        }
        write_secret_file("local.dat", &v)?;
    } else {
        let old = changes().into_iter().find(|c| c.1.to.url == r.url);
        match old {
            // the server may have got the earlier change just now
            Some((name, c)) => write_secret_file(&name, &Change { to: Resource { etag: c.to.etag, ..r }, new: false })?,
            None => {
                std::fs::create_dir_all(dir().join("changes")).map_err(|e| e.to_string())?;
                let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis();
                write_secret_file(&format!("changes/{now:x}.dat"), &Change { to: r, new })?
            }
        }
    }
    with(|s| s.reload());
    sync_now();
    Ok(())
}

/// Polish holidays appear on their own when Docko is in Polish, once
pub fn first_holidays() {
    with(|s| {
        // an unreadable file must not be replaced
        if s.holidays_added || !crate::lang::polish() || stored().is_none() {
            return;
        }
        s.holidays_added = true;
        let new = !s.accounts.iter().any(|a| a.kind == Kind::Holidays);
        if new {
            s.accounts.push(Account { id: "holidays".into(), kind: Kind::Holidays, name: "Święta".into(), color: "#34a853".into(), server: String::new(), user: String::new(), file: String::new(), all: true });
        }
        if save_accounts(s).is_ok() && new {
            if s.child.is_some() { s.again = true } else { s.start(true) }
        }
    });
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

/// Adds a calendar and downloads it right away. `secret` is a password or a secret link.
pub fn connect(mut a: Account, secret: &str) -> Result<(), String> {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis();
    // several calendars can be added at the same moment
    a.id = with(|s| (now..).map(|n| format!("{n:x}")).find(|id| !s.accounts.iter().any(|a| a.id == *id)).unwrap_or_default());
    if a.color.is_empty() {
        a.color = with(|s| COLORS.iter().find(|c| !s.accounts.iter().any(|a| a.color == **c)).unwrap_or(&COLORS[0]).to_string());
    }
    if !secret.is_empty() {
        save_secret(&a.id, &a.user, secret)?;
    }
    let id = a.id.clone();
    let r = with(|s| {
        // chosen by hand, so there is nothing more to add
        s.holidays_added |= a.kind == Kind::Holidays;
        if a.kind == Kind::Icloud {
            replace_links(s, &a.id);
        }
        s.accounts.push(a);
        s.version += 1;
        save_accounts(s)
    });
    if r.is_err() {
        remove(&id);
        return r;
    }
    sync_now();
    r
}

/// Whether the same calendar is already connected
pub fn has(a: &Account, new: &str) -> bool {
    with(|s| s.accounts.clone()).iter().any(|o| match a.kind {
        Kind::Holidays => o.kind == a.kind,
        Kind::Icloud => o.kind == a.kind && o.user.eq_ignore_ascii_case(&a.user),
        _ => secret(&o.id).is_some_and(|s| s == new),
    })
}

/// Deletes the saved password or link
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
        let _ = save_accounts(s);
        if id == LOCAL {
            let _ = std::fs::remove_file(dir().join("local.dat"));
        }
        for (name, _) in changes().iter().filter(|c| c.1.to.account == id) {
            let _ = std::fs::remove_file(dir().join(name));
        }
        let mut e = editable();
        e.targets.retain(|t| t.account != id);
        e.resources.retain(|r| r.account != id);
        let _ = write_editable(&e);
        // also from the file on disk
        let _ = write_cache(&s.events, &s.status);
        s.stamp = cache_stamp();
        // a download in progress still knew this account
        s.again |= s.child.is_some();
    });
}

pub fn next_color(id: &str) {
    with(|s| {
        if let Some(a) = s.accounts.iter_mut().find(|a| a.id == id) {
            let i = COLORS.iter().position(|c| *c == a.color).map_or(0, |i| (i + 1) % COLORS.len());
            a.color = COLORS[i].into();
        }
        s.version += 1;
        let _ = save_accounts(s);
    });
}

fn cache_stamp() -> Option<SystemTime> {
    std::fs::metadata(dir().join("events.dat")).and_then(|m| m.modified()).ok()
}

impl State {
    fn reload(&mut self) {
        self.stamp = cache_stamp();
        (self.events, self.status) = read_cache();
        // what the user has just changed doesn't wait for the server
        let mut show: Vec<Resource> = changes().into_iter().map(|c| c.1.to).collect();
        if self.accounts.iter().any(|a| a.id == LOCAL) {
            self.events.retain(|e| e.account != LOCAL);
            show.extend(local());
        }
        if !show.is_empty() {
            self.events.retain(|e| e.resource.is_empty() || !show.iter().any(|r| r.url == e.resource));
            self.events.extend(crate::fetch::expand_now(&show));
        }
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

/// Every second: collects the result of a download, and starts the next one every 5 minutes.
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

/// (account, status text, whether it is an error)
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
    s.accounts.iter().find(|a| a.id == e.account).map_or(COLORS[0].into(), |a| a.color.clone())
}

/// Up to three different dot colors below a day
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

/// Current and upcoming ones
pub fn upcoming(day: i64, min: i32, n: usize) -> Vec<(Event, String)> {
    with(|s| s.events.iter().filter(|e| e.last > day || (e.last == day && (e.from_min < 0 || e.to_min > min || (e.day == day && e.from_min >= min)))).take(n).map(|e| (e.clone(), color(s, e))).collect())
}

/// Events to remind about now, each one only once: (event, color, minutes left). An event's own reminder goes before `ahead`.
pub fn due(day: i64, min: i32, ahead: i32) -> Vec<(Event, String, i32)> {
    let now = day * 1440 + min as i64;
    with(|s| {
        let left = |e: &Event| e.day * 1440 + e.from_min.max(0) as i64 - now;
        let v: Vec<_> = s
            .events
            .iter()
            .filter(|e| match (e.from_min >= 0, e.before) {
                (true, b) => (0..=b.unwrap_or(ahead) as i64).contains(&left(e)),
                // all day: only with its own reminder, until the end of that day
                (false, Some(b)) => (-1439..=b as i64).contains(&left(e)),
                _ => false,
            })
            .filter(|e| !s.reminded.iter().any(|r| (r.0, r.1, &r.2) == (e.day, e.from_min, &e.title)))
            .map(|e| (e.clone(), color(s, e), left(e) as i32))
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
        assert_eq!((a.account[0].kind, a.account[0].file.as_str(), a.account[0].user.as_str()), (Kind::File, "a.ics", "u"));
        let t = toml::to_string(&a).unwrap();
        assert!(t.contains("[[account]]") && t.contains("kind = \"file\"") && t.contains("user = \"u\""), "{t}");
        assert_eq!(toml::from_str::<Accounts>(&t).unwrap().account, a.account);
    }


    #[test]
    fn account_covers_a_link() {
        let e = |account: &str, day, title: &str| Event { account: account.into(), day, title: title.into(), ..Default::default() };
        let mut v = vec![e("konto", 1, "A"), e("konto", 2, "B"), e("link", 1, "A")];
        assert!(covers(&v, "konto", "link") && !covers(&v, "link", "konto"));
        // an empty link says nothing, and an event of its own keeps the link
        assert!(!covers(&v, "konto", "inny"));
        v.push(e("link", 3, "C"));
        assert!(!covers(&v, "konto", "link"));
    }

    #[test]
    fn cache_round_trip_is_encrypted() {
        let e = vec![Event { account: "a".into(), day: 5, from_min: -1, last: 6, to_min: 0, title: "Żółty\tdzień\n!".into(), before: Some(-540), resource: "https://x/a.ics".into(), key: "20261214".into() }];
        let st = vec![Status { account: "a".into(), ok: false, text: "błąd".into() }];
        let locked = crypt(encode(&e, &st).as_bytes(), true).unwrap();
        assert!(!String::from_utf8_lossy(&locked).contains("dzie"));
        let (e2, st2) = decode(&String::from_utf8(crypt(&locked, false).unwrap()).unwrap());
        assert_eq!((e2[0].title.as_str(), e2[0].last, st2), ("Żółty dzień !", 6, st));
        assert_eq!((e2[0].before, &e2[0].resource, &e2[0].key), (e[0].before, &e[0].resource, &e[0].key));
        // a file from an older version
        assert_eq!(decode("E\ta\t1\t2\t3\t4\tx").0, [Event { account: "a".into(), day: 1, from_min: 2, last: 3, to_min: 4, title: "x".into(), ..Default::default() }]);
        assert_eq!(decode("E\tx\nśmieci\nE\ta\tb\tc\td\te\tf").0, []);
    }
}

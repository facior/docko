//! Downloading calendars: .ics links (Google, Outlook, any other), CalDAV (iCloud, Nextcloud and others) and files.
//! Runs in a separate process, so the parser and networking don't stay in the dock's memory.
use crate::events::{self, Account, Event, Kind, Status};
use crate::ics;
use chrono::{DateTime, Datelike, Duration, NaiveDate, Timelike, Utc};
use chrono_tz::Tz;
use roxmltree::{Document, Node};
use std::ffi::c_void;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

const ICLOUD: &str = "https://caldav.icloud.com/";
const REJECTED: &str = "Serwer odrzucił login lub hasło";
const LIMIT: usize = 30 << 20;

#[derive(Clone, Debug, PartialEq)]
struct Url {
    https: bool,
    host: String,
    port: u16,
    path: String,
}

impl Url {
    /// Accepts https:// and webcal://; plain http only on this computer (tests, your own server)
    fn parse(s: &str) -> Result<Self, String> {
        let s = s.trim();
        let (scheme, rest) = s.split_once("://").unwrap_or(("https", s));
        let https = match scheme.to_lowercase().as_str() {
            "https" | "webcal" | "webcals" => true,
            "http" => false,
            _ => return Err("Adres musi zaczynać się od https:// albo webcal://".into()),
        };
        let cut = rest.find(['/', '?']).unwrap_or(rest.len());
        let (host, path) = rest.split_at(cut);
        let (name, port) = match host.rsplit_once(':') {
            Some((h, p)) => (h, p.parse().map_err(|_| "Zły adres serwera")?),
            None => (host, if https { 443 } else { 80 }),
        };
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-') {
            return Err("Zły adres serwera".into());
        }
        if !https && !["127.0.0.1", "localhost"].contains(&name) {
            return Err("Ten adres nie jest szyfrowany. Użyj https://".into());
        }
        let path = path.split('#').next().unwrap_or("").replace(' ', "%20");
        Ok(Self { https, host: name.to_lowercase(), port, path: if path.starts_with('/') { path } else { format!("/{path}") } })
    }

    fn join(&self, h: &str) -> Result<Self, String> {
        let h = h.trim();
        if h.contains("://") {
            return Self::parse(h);
        }
        let path = if h.starts_with('/') { h.to_string() } else { format!("{}/{h}", self.path.rsplit_once('/').map_or("", |p| p.0)) };
        Ok(Self { path: path.replace(' ', "%20"), ..self.clone() })
    }

    /// The password may only be sent to the same server; iCloud has many of them in one domain
    fn trusts(&self, o: &Self) -> bool {
        (self.https, &self.host, self.port) == (o.https, &o.host, o.port) || (o.https && self.host.ends_with(".icloud.com") && o.host.ends_with(".icloud.com"))
    }
}

/// Checks only the address, without connecting
pub fn check(address: &str) -> Result<(), String> {
    Url::parse(address).map(|_| ())
}

fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3)
        .flat_map(|c| {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            (0..4).map(move |i| if i > c.len() { '=' } else { A[(n >> (18 - 6 * i) & 63) as usize] as char })
        })
        .collect()
}

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { let _ = WinHttpCloseHandle(self.0); }
    }
}

struct Reply<T = String> {
    status: u16,
    body: T,
    url: Url,
}

fn once(method: &str, u: &Url, headers: &str, body: &[u8]) -> Result<(u16, Option<String>, Vec<u8>), String> {
    let offline = |_| "Brak połączenia. Sprawdź internet i adres".to_string();
    let open = |h: *mut c_void| if h.is_null() { Err("Brak połączenia z serwerem".to_string()) } else { Ok(Handle(h)) };
    unsafe {
        let s = open(WinHttpOpen(w!("Docko/0.1"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        let _ = WinHttpSetTimeouts(s.0, 15_000, 15_000, 30_000, 30_000);
        let c = open(WinHttpConnect(s.0, &HSTRING::from(&u.host), u.port, 0))?;
        let r = open(WinHttpOpenRequest(c.0, &HSTRING::from(method), &HSTRING::from(&u.path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), if u.https { WINHTTP_FLAG_SECURE } else { Default::default() }))?;
        // no cookies, no automatic sign-in or redirects: the code below decides where the password goes
        let off = (WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION).to_le_bytes();
        WinHttpSetOption(Some(r.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&off)).map_err(|e| e.message())?;
        // gzip only: Windows can't unpack the "deflate" of some servers
        let _ = WinHttpSetOption(Some(r.0), WINHTTP_OPTION_DECOMPRESSION, Some(&1u32.to_le_bytes()));
        let h: Vec<u16> = headers.encode_utf16().collect();
        WinHttpSendRequest(r.0, (!h.is_empty()).then_some(&h[..]), (!body.is_empty()).then_some(body.as_ptr() as _), body.len() as u32, body.len() as u32, 0).map_err(offline)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).map_err(offline)?;
        let header = |what: u32| {
            let mut buf = [0u16; 4096];
            let mut len = size_of_val(&buf) as u32;
            WinHttpQueryHeaders(r.0, what, PCWSTR::null(), Some(buf.as_mut_ptr() as _), &mut len, std::ptr::null_mut()).ok()?;
            Some(String::from_utf16_lossy(&buf[..len as usize / 2]))
        };
        let status = header(WINHTTP_QUERY_STATUS_CODE).and_then(|s| s.parse().ok()).unwrap_or(0);
        let location = header(WINHTTP_QUERY_LOCATION);
        let (mut out, mut buf) = (vec![], vec![0u8; 64 << 10]);
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n).map_err(|_| "Połączenie zostało przerwane")?;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n as usize]);
            if out.len() > LIMIT {
                return Err("Plik jest za duży".into());
            }
        }
        Ok((status, location, out))
    }
}

/// `login`: (an address we trust, the Authorization header)
fn send(method: &str, url: Url, login: Option<(&Url, &str)>, headers: &str, body: &str) -> Result<Reply, String> {
    raw(method, url, login, headers, body).map(|r| Reply { status: r.status, body: String::from_utf8_lossy(&r.body).into_owned(), url: r.url })
}

fn raw(method: &str, url: Url, login: Option<(&Url, &str)>, headers: &str, body: &str) -> Result<Reply<Vec<u8>>, String> {
    let mut url = url;
    for _ in 0..6 {
        let mut h = headers.to_string();
        if let Some((base, auth)) = login {
            if !base.trusts(&url) {
                return Err("Obce przekierowanie, nie wysłano tam hasła".into());
            }
            h += &format!("Authorization: {auth}\r\n");
        }
        let (status, location, body) = once(method, &url, &h, body.as_bytes())?;
        if let (301 | 302 | 303 | 307 | 308, Some(l)) = (status, location) {
            url = url.join(&l)?;
            continue;
        }
        return match status {
            401 | 403 if login.is_some() => Err(REJECTED.into()),
            _ => Ok(Reply { status, body, url }),
        };
    }
    Err("Za dużo przekierowań".into())
}

/// A plain page download, without signing in
pub fn get(address: &str) -> Result<String, String> {
    let r = send("GET", Url::parse(address)?, None, "", "")?;
    if r.status == 200 { Ok(r.body) } else { Err(format!("kod {}", r.status)) }
}

/// A file as is, e.g. a new version of the program
pub fn bytes(address: &str) -> Result<Vec<u8>, String> {
    let r = raw("GET", Url::parse(address)?, None, "", "")?;
    if r.status == 200 { Ok(r.body) } else { Err(format!("kod {}", r.status)) }
}

fn link(address: &str) -> Result<String, String> {
    let r = send("GET", Url::parse(address)?, None, "Accept: text/calendar, */*\r\n", "")?;
    match r.status {
        200 if r.body.contains("BEGIN:VCALENDAR") => Ok(r.body),
        200 => Err("To zwykła strona, nie link do kalendarza".into()),
        404 | 410 => Err("Pod tym adresem nie ma kalendarza (kod 404)".into()),
        c => Err(format!("Serwer nie oddał kalendarza (kod {c})")),
    }
}

fn child<'a>(n: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    n.descendants().find(|c| c.tag_name().name() == name)
}

fn href_in(body: &str, prop: &str) -> Option<String> {
    let doc = Document::parse(body).ok()?;
    let p = child(doc.root(), prop)?;
    Some(child(p, "href")?.text()?.trim().to_string())
}

fn caldav(server: &str, user: &str, password: &str, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<Vec<String>, String> {
    let base = Url::parse(server)?;
    let auth = format!("Basic {}", base64(format!("{user}:{password}").as_bytes()));
    let login = Some((&base, auth.as_str()));
    let ask = |method: &str, url: Url, depth: u8, body: String| send(method, url, login, &format!("Content-Type: application/xml; charset=utf-8\r\nDepth: {depth}\r\n"), &format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>{body}"));
    let find = |prop: &str| format!(r#"<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><{prop}/></d:prop></d:propfind>"#);

    let principal = |url: Url| -> Result<Option<Url>, String> {
        let r = ask("PROPFIND", url, 0, find("d:current-user-principal"))?;
        href_in(&r.body, "current-user-principal").map(|h| r.url.join(&h)).transpose()
    };
    let me = match principal(base.clone())? {
        Some(p) => p,
        None => principal(base.join("/.well-known/caldav")?)?.ok_or("Nie znaleziono kalendarzy na tym serwerze")?,
    };
    let r = ask("PROPFIND", me, 0, find("c:calendar-home-set"))?;
    let home = r.url.join(&href_in(&r.body, "calendar-home-set").ok_or("Na tym koncie nie ma kalendarzy")?)?;

    let r = ask("PROPFIND", home, 1, r#"<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:resourcetype/><c:supported-calendar-component-set/></d:prop></d:propfind>"#.into())?;
    let doc = Document::parse(&r.body).map_err(|_| format!("Niezrozumiała odpowiedź serwera (kod {})", r.status))?;
    let mut calendars = vec![];
    for n in doc.descendants().filter(|n| n.tag_name().name() == "response") {
        if !child(n, "resourcetype").is_some_and(|t| child(t, "calendar").is_some()) {
            continue;
        }
        let mut comps = n.descendants().filter(|n| n.tag_name().name() == "comp").peekable();
        if comps.peek().is_some() && !comps.any(|c| c.attribute("name") == Some("VEVENT")) {
            continue;
        }
        if let Some(h) = child(n, "href").and_then(|h| h.text()) {
            calendars.push(r.url.join(h)?);
        }
    }
    if calendars.is_empty() {
        return Err("Konto nie ma kalendarzy z wydarzeniami".into());
    }
    let f = "%Y%m%dT%H%M%SZ";
    let query = format!(
        r#"<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><c:calendar-data/></d:prop><c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"><c:time-range start="{}" end="{}"/></c:comp-filter></c:comp-filter></c:filter></c:calendar-query>"#,
        from.format(f),
        to.format(f)
    );
    let mut out = vec![];
    for c in calendars {
        let r = ask("REPORT", c, 1, query.clone())?;
        if r.status != 207 {
            return Err(format!("Serwer nie oddał wydarzeń (kod {})", r.status));
        }
        let doc = Document::parse(&r.body).map_err(|_| "Niezrozumiała odpowiedź serwera")?;
        // each resource separately: a series and its exceptions are kept in one file
        out.extend(doc.descendants().filter(|n| n.tag_name().name() == "calendar-data").filter_map(|n| n.text().map(String::from)));
    }
    Ok(out)
}

fn day(d: NaiveDate) -> i64 {
    d.num_days_from_ce() as i64 - 719_163
}

fn events_in(id: &str, texts: &[String], tz: Tz, from: DateTime<Tz>, to: DateTime<Tz>) -> Vec<Event> {
    let mut out = vec![];
    for t in texts {
        let list = ics::parse(t, tz);
        for o in ics::expand(&list, tz, from, to) {
            let all_day = o.event.start.is_day();
            // an end at midnight belongs to the previous day
            let last = day((o.end - Duration::seconds(1)).date_naive()).max(day(o.start.date_naive()));
            let min = |t: DateTime<Tz>| (t.hour() * 60 + t.minute()) as i32;
            let title = if o.event.title.is_empty() { "(bez nazwy)" } else { &o.event.title };
            let ends_midnight = min(o.end) == 0 && o.end > o.start;
            out.push(Event { account: id.into(), day: day(o.start.date_naive()), from_min: if all_day { -1 } else { min(o.start) }, last, to_min: if ends_midnight { 1440 } else { min(o.end) }, title: title.into() });
        }
    }
    out.truncate(20_000);
    out
}

fn fetch(a: &Account, tz: Tz, from: DateTime<Tz>, to: DateTime<Tz>) -> Result<Vec<Event>, String> {
    let secret = || events::secret(&a.id).ok_or("Brak zapisanego hasła. Podepnij jeszcze raz".to_string());
    let texts = match a.kind {
        Kind::Google | Kind::Outlook | Kind::Link => vec![link(&secret()?)?],
        Kind::Icloud => caldav(ICLOUD, &a.user, &secret()?, from.to_utc(), to.to_utc())?,
        Kind::Caldav => caldav(&a.server, &a.user, &secret()?, from.to_utc(), to.to_utc())?,
        Kind::File => {
            let b = std::fs::read(&a.file).map_err(|_| "Nie znaleziono pliku")?;
            let t = String::from_utf8_lossy(&b).into_owned();
            if !t.contains("BEGIN:VCALENDAR") {
                return Err("To nie jest plik kalendarza .ics".into());
            }
            vec![t]
        }
    };
    Ok(events_in(&a.id, &texts, tz, from, to))
}

/// The whole run of the `--kalendarze` process. A rejected password is retried only on request, so the server doesn't lock the account.
pub fn run(asked: bool) {
    let tz = iana_time_zone::get_timezone().ok().and_then(|t| t.parse().ok()).unwrap_or(Tz::Europe__Warsaw);
    let now = Utc::now().with_timezone(&tz);
    let (from, to) = (now - Duration::days(190), now + Duration::days(400));
    let (old, before) = events::read_cache();
    let locked = |a: &Account| !asked && before.iter().any(|s| s.account == a.id && s.text == REJECTED);
    let accounts = events::accounts_on_disk();
    let results: Vec<_> = std::thread::scope(|s| {
        let v: Vec<_> = accounts.iter().map(|a| { let skip = locked(a); s.spawn(move || if skip { Err(REJECTED.into()) } else { fetch(a, tz, from, to) }) }).collect();
        v.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("Błąd odczytu kalendarza".into()))).collect()
    });
    let (mut all, mut status) = (vec![], vec![]);
    for (a, r) in accounts.iter().zip(results) {
        match r {
            Ok(v) => {
                status.push(Status { account: a.id.clone(), ok: true, text: format!("Wydarzenia: {} · {}", v.len(), now.format("%H:%M")) });
                all.extend(v);
            }
            Err(e) => {
                status.push(Status { account: a.id.clone(), ok: false, text: e });
                // without internet the previous events stay
                all.extend(old.iter().filter(|e| e.account == a.id).cloned());
            }
        }
    }
    let _ = events::write_cache(&all, &status);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    const ICS: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Obiad <&> ż\r\nDTSTART;TZID=\"Central European Standard Time\":20261224T170000\r\nDTEND;TZID=\"Central European Standard Time\":20261224T190000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Święta\r\nDTSTART;VALUE=DATE:20261225\r\nDTEND;VALUE=DATE:20261227\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    fn server() -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let mut r = BufReader::new(s);
                let (mut first, mut auth, mut len) = (String::new(), false, 0);
                let _ = r.read_line(&mut first);
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                        break;
                    }
                    let low = line.to_lowercase();
                    auth |= line.trim().ends_with("Basic dGVzdDp0YWpuZQ=="); // test:tajne
                    if let Some(n) = low.strip_prefix("content-length:") {
                        len = n.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; len];
                let _ = r.read_exact(&mut body);
                let body = String::from_utf8_lossy(&body).into_owned();
                let mut p = first.split_whitespace();
                let (m, path) = (p.next().unwrap_or(""), p.next().unwrap_or(""));
                let xml = ICS.replace('&', "&amp;").replace('<', "&lt;");
                let (code, extra, out) = match (m, path) {
                    ("GET", "/a.ics") => (200, "", ICS.to_string()),
                    ("GET", "/stary.ics") => (302, "Location: /a.ics\r\n", String::new()),
                    ("GET", "/strona") => (200, "", "<html>".into()),
                    ("PROPFIND", "/obcy/") => (302, "Location: https://example.com/\r\n", String::new()),
                    ("GET", _) => (404, "", String::new()),
                    _ if !auth => (401, "", String::new()),
                    ("PROPFIND", "/dav/") => (404, "", String::new()),
                    ("PROPFIND", "/.well-known/caldav") => (301, "Location: /root/\r\n", String::new()),
                    ("PROPFIND", "/root/") => (207, "", "<r><current-user-principal><href>/u/</href></current-user-principal></r>".into()),
                    ("PROPFIND", "/u/") => (207, "", "<r><calendar-home-set><href>/home/</href></calendar-home-set></r>".into()),
                    ("PROPFIND", _) => (207, "", "<m><response><href>/home/</href><resourcetype><collection/></resourcetype></response><response><href>/home/dom/</href><resourcetype><calendar/></resourcetype><comp name=\"VEVENT\"/></response><response><href>/home/zad/</href><resourcetype><calendar/></resourcetype><comp name=\"VTODO\"/></response></m>".into()),
                    ("REPORT", "/home/dom/") if body.contains("time-range") => (207, "", format!("<m><response><calendar-data>{xml}</calendar-data></response></m>")),
                    _ => (500, "", String::new()),
                };
                let _ = write!(r.get_mut(), "HTTP/1.1 {code} X\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len());
            }
        });
        base
    }

    fn range() -> (DateTime<Tz>, DateTime<Tz>) {
        let f = |s: &str| ics::parse_when("", s, Tz::Europe__Warsaw).unwrap().instant(Tz::Europe__Warsaw);
        (f("20261201"), f("20270101"))
    }

    #[test]
    fn link_and_caldav() {
        let base = server();
        assert!(link(&format!("{base}/stary.ics")).unwrap().contains("Obiad"));
        assert!(link(&format!("{base}/strona")).unwrap_err().contains("zwykła strona"));
        assert!(link(&format!("{base}/brak")).unwrap_err().contains("404"));
        let (from, to) = range();
        let get = |p: &str, pass: &str| caldav(&format!("{base}{p}"), "test", pass, from.to_utc(), to.to_utc());
        assert!(get("/root/", "zle").unwrap_err().contains("odrzucił"));
        assert!(get("/obcy/", "tajne").unwrap_err().contains("nie wysłano tam hasła"));
        for start in ["/root/", "/dav/"] {
            let v = events_in("k", &get(start, "tajne").unwrap(), Tz::Europe__Warsaw, from, to);
            let short: Vec<_> = v.iter().map(|e| (e.title.as_str(), e.last - e.day, e.from_min, e.to_min)).collect();
            assert_eq!(short, [("Obiad <&> ż", 0, 1020, 1140), ("Święta", 1, -1, 1440)]);
            assert_eq!(v[0].day, crate::widgets::days(2026, 12, 24));
        }
    }

    #[test]
    fn addresses() {
        let u = Url::parse("webcal://p01.icloud.com/x y?a=1#b").unwrap();
        assert_eq!((u.https, u.port, u.path.as_str()), (true, 443, "/x%20y?a=1"));
        assert_eq!(Url::parse("chmura.pl/dav/a").unwrap().join("b/").unwrap().path, "/dav/b/");
        for bad in ["http://example.com/a", "file:///c:/a", "https://", "https://a@b/c", "ftp://x"] {
            assert!(Url::parse(bad).is_err(), "{bad}");
        }
        let t = |a: &str, b: &str| Url::parse(a).unwrap().trusts(&Url::parse(b).unwrap());
        assert!(t(ICLOUD, "https://p42-caldav.icloud.com/1") && t("https://a.pl/x", "https://a.pl/y"));
        assert!(!t(ICLOUD, "https://evilicloud.com/") && !t("https://a.pl", "https://b.a.pl") && !t("https://a.pl", "https://a.pl:444"));
        assert_eq!((base64(b"test:tajne").as_str(), base64(b"ab").as_str(), base64(b"abc").as_str()), ("dGVzdDp0YWpuZQ==", "YWI=", "YWJj"));
    }
}

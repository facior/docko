//! Reading iCalendar files and expanding recurring events.

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use std::collections::HashSet;

/// A date from an .ics file: a whole day or a time in a specific zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Day(NaiveDate),
    At(NaiveDateTime, Tz),
}

/// Wall time -> instant; an hour skipped by a clock change moves by one hour.
pub fn resolve(n: NaiveDateTime, tz: Tz) -> DateTime<Tz> {
    tz.from_local_datetime(&n)
        .earliest()
        .or_else(|| tz.from_local_datetime(&(n + Duration::hours(1))).earliest())
        .unwrap_or_else(|| tz.from_utc_datetime(&n))
}

impl When {
    pub fn naive(&self) -> NaiveDateTime {
        match self {
            When::Day(d) => d.and_time(NaiveTime::MIN),
            When::At(n, _) => *n,
        }
    }
    pub fn is_day(&self) -> bool {
        matches!(self, When::Day(_))
    }
    pub fn instant(&self, local: Tz) -> DateTime<Tz> {
        match self {
            When::Day(_) => resolve(self.naive(), local),
            When::At(n, tz) => resolve(*n, *tz).with_timezone(&local),
        }
    }
    pub fn local_naive(&self, local: Tz) -> NaiveDateTime {
        self.instant(local).naive_local()
    }
    fn with_naive(&self, n: NaiveDateTime) -> When {
        match self {
            When::Day(_) => When::Day(n.date()),
            When::At(_, tz) => When::At(n, *tz),
        }
    }
}

#[derive(Clone, Debug)]
pub struct VEvent {
    /// the whole block
    pub raw: String,
    pub uid: String,
    pub title: String,
    pub location: String,
    /// the first reminder relative to the start, e.g. "-PT15M"
    pub trigger: String,
    pub start: When,
    pub end: When,
    pub rrule: Option<String>,
    pub rdates: Vec<When>,
    pub exdates: Vec<When>,
    pub recurrence_id: Option<When>,
    pub cancelled: bool,
}

pub fn unfold(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n").replace("\n ", "").replace("\n\t", "")
}

/// "NAME;PARAMETERS:value", respecting quotes in the parameters
pub fn split_prop(line: &str) -> Option<(&str, &str, &str)> {
    let mut quoted = false;
    let colon = line.char_indices().find_map(|(i, c)| {
        if c == '"' {
            quoted = !quoted;
        }
        (c == ':' && !quoted).then_some(i)
    })?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let (name, params) = head.split_once(';').unwrap_or((head, ""));
    Some((name, params, value))
}

pub fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match (c, c == '\\') {
            (_, true) => match it.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(x) => out.push(x),
                None => {}
            },
            _ => out.push(c),
        }
    }
    out
}

/// Outlook writes time zones with Windows names instead of IANA names
const WINDOWS_ZONES: [(&str, &str); 42] = [
    ("Central European Standard Time", "Europe/Warsaw"), ("Central Europe Standard Time", "Europe/Budapest"), ("W. Europe Standard Time", "Europe/Berlin"), ("Romance Standard Time", "Europe/Paris"),
    ("GMT Standard Time", "Europe/London"), ("Greenwich Standard Time", "Atlantic/Reykjavik"), ("UTC", "Etc/UTC"), ("E. Europe Standard Time", "Europe/Chisinau"),
    ("FLE Standard Time", "Europe/Kiev"), ("GTB Standard Time", "Europe/Bucharest"), ("Turkey Standard Time", "Europe/Istanbul"), ("Russian Standard Time", "Europe/Moscow"),
    ("Belarus Standard Time", "Europe/Minsk"), ("Kaliningrad Standard Time", "Europe/Kaliningrad"), ("Israel Standard Time", "Asia/Jerusalem"), ("Egypt Standard Time", "Africa/Cairo"),
    ("South Africa Standard Time", "Africa/Johannesburg"), ("Arab Standard Time", "Asia/Riyadh"), ("Arabian Standard Time", "Asia/Dubai"), ("Iran Standard Time", "Asia/Tehran"),
    ("Georgian Standard Time", "Asia/Tbilisi"), ("West Asia Standard Time", "Asia/Tashkent"), ("India Standard Time", "Asia/Kolkata"), ("SE Asia Standard Time", "Asia/Bangkok"),
    ("China Standard Time", "Asia/Shanghai"), ("Singapore Standard Time", "Asia/Singapore"), ("Taipei Standard Time", "Asia/Taipei"), ("Tokyo Standard Time", "Asia/Tokyo"),
    ("Korea Standard Time", "Asia/Seoul"), ("AUS Eastern Standard Time", "Australia/Sydney"), ("W. Australia Standard Time", "Australia/Perth"), ("New Zealand Standard Time", "Pacific/Auckland"),
    ("Eastern Standard Time", "America/New_York"), ("Central Standard Time", "America/Chicago"), ("Mountain Standard Time", "America/Denver"), ("US Mountain Standard Time", "America/Phoenix"),
    ("Pacific Standard Time", "America/Los_Angeles"), ("Alaskan Standard Time", "America/Anchorage"), ("Hawaiian Standard Time", "Pacific/Honolulu"), ("Atlantic Standard Time", "America/Halifax"),
    ("E. South America Standard Time", "America/Sao_Paulo"), ("Argentina Standard Time", "America/Buenos_Aires"),
];

fn zone(name: &str) -> Option<Tz> {
    name.parse().ok().or_else(|| WINDOWS_ZONES.iter().find(|z| z.0 == name)?.1.parse().ok())
}

pub fn parse_when(params: &str, value: &str, local: Tz) -> Option<When> {
    let v = value.trim();
    let date = NaiveDate::parse_from_str(v.get(..8)?, "%Y%m%d").ok()?;
    let Some(time) = v.get(8..).filter(|t| t.starts_with('T')) else {
        return Some(When::Day(date));
    };
    let n = date.and_time(NaiveTime::parse_from_str(time.get(1..7)?, "%H%M%S").ok()?);
    if v.ends_with('Z') {
        return Some(When::At(n, Tz::UTC));
    }
    let tz = params
        .split(';')
        .find_map(|p| p.strip_prefix("TZID="))
        .and_then(|t| zone(t.trim_matches('"')))
        .unwrap_or(local);
    Some(When::At(n, tz))
}

/// "-P1DT15H" -> seconds
pub fn parse_duration(v: &str) -> Option<i64> {
    let v = v.trim();
    let (sign, body) = match v.strip_prefix('-') {
        Some(b) => (-1, b),
        None => (1, v.trim_start_matches('+')),
    };
    let mut total = 0i64;
    let mut num = String::new();
    for c in body.strip_prefix('P')?.chars() {
        let unit = match c {
            '0'..='9' => {
                num.push(c);
                continue;
            }
            'T' => continue,
            'W' => 604_800,
            'D' => 86_400,
            'H' => 3_600,
            'M' => 60,
            'S' => 1,
            _ => return None,
        };
        total = total.checked_add(num.parse::<i64>().ok()?.checked_mul(unit)?)?;
        num.clear();
    }
    Some(sign * total)
}

/// VEVENT blocks from unfolded text, each one ending with "END:VEVENT\n".
pub fn vevent_blocks(text: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(b) = text[from..].find("BEGIN:VEVENT\n") {
        let b = from + b;
        let Some(e) = text[b..].find("END:VEVENT") else { break };
        let mut e = b + e + "END:VEVENT".len();
        if text[e..].starts_with('\n') {
            e += 1;
        }
        out.push(&text[b..e]);
        from = e;
    }
    out
}

impl VEvent {
    pub fn freq(&self) -> String {
        self.rrule.as_deref().and_then(|r| rule_part(r, "FREQ")).unwrap_or_default().to_string()
    }
}

pub fn rule_part<'a>(rule: &'a str, name: &str) -> Option<&'a str> {
    rule.split(';').find_map(|p| p.split_once('=').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v))
}

/// Event properties and separately the VALARM sections, which have their own descriptions and dates
pub fn split_alarms(block: &str) -> (Vec<&str>, Vec<Vec<&str>>) {
    let (mut props, mut alarms, mut inside) = (vec![], vec![], None::<Vec<&str>>);
    for l in block.lines() {
        match (l, &mut inside) {
            ("BEGIN:VALARM", _) => inside = Some(vec![]),
            ("END:VALARM", Some(_)) => alarms.push(inside.take().unwrap()),
            (_, Some(a)) => a.push(l),
            _ => props.push(l),
        }
    }
    (props, alarms)
}

/// "-PT15M" of an alarm that counts from the start of the event
fn trigger(alarm: &[&str]) -> Option<String> {
    if alarm.contains(&"ACTION:NONE") {
        return None;
    }
    let (_, params, value) = alarm.iter().filter_map(|l| split_prop(l)).find(|p| p.0 == "TRIGGER")?;
    (!params.contains("RELATED=END") && parse_duration(value).is_some()).then(|| value.trim().to_string())
}

fn parse_event(block: &str, local: Tz) -> Option<VEvent> {
    let (props, alarms) = split_alarms(block);
    let mut e = VEvent {
        raw: block.to_string(),
        location: String::new(),
        trigger: alarms.iter().find_map(|a| trigger(a)).unwrap_or_default(),
        uid: String::new(),
        title: String::new(),
        start: When::Day(NaiveDate::MIN),
        end: When::Day(NaiveDate::MIN),
        rrule: None,
        rdates: vec![],
        exdates: vec![],
        recurrence_id: None,
        cancelled: false,
    };
    let (mut start, mut end, mut duration) = (None, None, None);
    for (name, params, value) in props.into_iter().filter_map(split_prop) {
        let list = || value.split(',').filter_map(|v| parse_when(params, v, local)).collect::<Vec<_>>();
        match name {
            "SUMMARY" => e.title = unescape(value).trim().to_string(),
            "LOCATION" => e.location = unescape(value).trim().to_string(),
            "DTSTART" => start = parse_when(params, value, local),
            "DTEND" => end = parse_when(params, value, local),
            "DURATION" => duration = parse_duration(value),
            "RRULE" => e.rrule = Some(value.trim().to_string()),
            "RDATE" => e.rdates.extend(list()),
            "EXDATE" => e.exdates.extend(list()),
            "RECURRENCE-ID" => e.recurrence_id = parse_when(params, value, local),
            "UID" => e.uid = value.trim().to_string(),
            "STATUS" => e.cancelled = value.trim() == "CANCELLED",
            _ => {}
        }
    }
    e.start = start?;
    e.end = match (end, duration) {
        (Some(x), _) => x,
        (None, Some(s)) => e.start.with_naive(e.start.naive() + Duration::seconds(s)),
        (None, None) if e.start.is_day() => e.start.with_naive(e.start.naive() + Duration::days(1)),
        _ => e.start,
    };
    if e.recurrence_id.is_some() {
        e.rrule = None;
    }
    Some(e)
}

/// All events from .ics text (including cancelled occurrences of a series).
pub fn parse(text: &str, local: Tz) -> Vec<VEvent> {
    vevent_blocks(&unfold(text)).into_iter().filter_map(|b| parse_event(b, local)).collect()
}

/// A single occurrence of an event.
#[derive(Clone, Debug)]
pub struct Occurrence<'a> {
    pub event: &'a VEvent,
    /// which occurrence of the series it is
    pub key: When,
    pub start: DateTime<Tz>,
    pub end: DateTime<Tz>,
}

type Dt = DateTime<rrule::Tz>;
fn rr(n: NaiveDateTime) -> Dt {
    rrule::Tz::UTC.from_utc_datetime(&n)
}

/// Dates of a series are computed in the wall time of the event's zone, so clock changes don't move the hours.
fn rule_dates(e: &VEvent, rule: &str, local: Tz, from: DateTime<Tz>, to: DateTime<Tz>) -> Option<Vec<NaiveDateTime>> {
    let tz = match e.start {
        When::Day(_) => local,
        When::At(_, tz) => tz,
    };
    let rule: Vec<String> = rule
        .split(';')
        .filter(|p| !p.is_empty())
        .map(|p| match p.strip_prefix("UNTIL=") {
            Some(u) => {
                let n = match parse_when("", u, tz) {
                    Some(When::Day(d)) => d.and_hms_opt(23, 59, 59).unwrap(),
                    Some(w) => w.instant(tz).naive_local(),
                    None => return p.to_string(),
                };
                format!("UNTIL={}", n.format("%Y%m%dT%H%M%SZ"))
            }
            None => p.to_string(),
        })
        .collect();
    let text = format!("DTSTART:{}\nRRULE:{}", e.start.naive().format("%Y%m%dT%H%M%SZ"), rule.join(";"));
    let set: rrule::RRuleSet = text.parse().ok()?;
    let margin = Duration::days(2);
    let after = rr(from.with_timezone(&tz).naive_local() - margin);
    let before = rr(to.with_timezone(&tz).naive_local() + margin);
    Some(set.after(after).before(before).all(5000).dates.iter().map(|d| d.naive_utc()).collect())
}

/// Occurrences that overlap the range [from, to).
pub fn expand<'a>(events: &'a [VEvent], local: Tz, from: DateTime<Tz>, to: DateTime<Tz>) -> Vec<Occurrence<'a>> {
    let overridden: HashSet<(&str, DateTime<Utc>)> = events
        .iter()
        .filter_map(|e| Some((e.uid.as_str(), e.recurrence_id?.instant(local).to_utc())))
        .collect();
    let mut out = vec![];
    for e in events.iter().filter(|e| !e.cancelled) {
        let length = e.end.instant(local) - e.start.instant(local);
        let days = e.end.naive() - e.start.naive();
        let mut add = |w: When, key: When| {
            let start = w.instant(local);
            // all-day events are counted in days, because a day with a clock change has 23 or 25 h
            let end = if w.is_day() { w.with_naive(w.naive() + days).instant(local) } else { start + length };
            let end = end.max(start);
            if end.max(start + Duration::seconds(1)) > from && start < to {
                out.push(Occurrence { event: e, key, start, end });
            }
        };
        if let Some(key) = e.recurrence_id {
            add(e.start, key);
            continue;
        }
        let mut dates = match &e.rrule {
            Some(r) => rule_dates(e, r, local, from - (length.max(Duration::zero())), to)
                .map(|v| v.into_iter().map(|n| e.start.with_naive(n)).collect())
                .unwrap_or_else(|| vec![e.start]),
            None => vec![e.start],
        };
        for r in &e.rdates {
            if !dates.contains(r) {
                dates.push(*r);
            }
        }
        let excluded: HashSet<_> = e.exdates.iter().map(|x| x.instant(local).to_utc()).collect();
        for w in dates {
            let t = w.instant(local).to_utc();
            if !excluded.contains(&t) && !overridden.contains(&(e.uid.as_str(), t)) {
                add(w, w);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const TZ: Tz = Tz::Europe__Warsaw;

    fn at(y: i32, m: u32, d: u32) -> DateTime<Tz> {
        resolve(NaiveDate::from_ymd_opt(y, m, d).unwrap().and_time(NaiveTime::MIN), TZ)
    }
    fn ev(body: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\n{}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n", body.replace('\n', "\r\n"))
    }
    fn starts(text: &str, from: DateTime<Tz>, to: DateTime<Tz>) -> Vec<String> {
        let e = parse(text, TZ);
        let mut v: Vec<_> = expand(&e, TZ, from, to).iter().map(|o| o.start.format("%m-%d %H:%M").to_string()).collect();
        v.sort();
        v
    }

    #[test]
    fn folding_and_escapes() {
        let t = ev("UID:a\nSUMMARY:Obiad\\, dłu\n gi\nLOCATION:A\\nB\nDTSTART:20261224T170000Z\nDURATION:PT90M\nBEGIN:VALARM\nACTION:DISPLAY\nTRIGGER:-P1DT15H\nEND:VALARM");
        let e = &parse(&t, TZ)[0];
        assert_eq!(e.title, "Obiad, długi");
        assert_eq!(e.start.instant(TZ).format("%H:%M").to_string(), "18:00");
        assert_eq!(e.end.instant(TZ).format("%H:%M").to_string(), "19:30");
    }

    #[test]
    fn weekly_keeps_wall_time_over_dst() {
        let t = ev("UID:a\nDTSTART;TZID=Europe/Warsaw:20261019T090000\nDTEND;TZID=Europe/Warsaw:20261019T100000\nRRULE:FREQ=WEEKLY;UNTIL=20261102T080000Z");
        assert_eq!(starts(&t, at(2026, 10, 1), at(2026, 12, 1)), ["10-19 09:00", "10-26 09:00", "11-02 09:00"]);
    }

    #[test]
    fn exdate_override_and_cancelled() {
        let t = ev("UID:a\nDTSTART;TZID=Europe/Warsaw:20261201T090000\nDTEND;TZID=Europe/Warsaw:20261201T100000\nRRULE:FREQ=DAILY;COUNT=4\nEXDATE:20261202T080000Z")
            + &ev("UID:a\nRECURRENCE-ID;TZID=Europe/Warsaw:20261203T090000\nDTSTART;TZID=Europe/Warsaw:20261203T150000\nDTEND;TZID=Europe/Warsaw:20261203T160000")
            + &ev("UID:a\nRECURRENCE-ID;TZID=Europe/Warsaw:20261204T090000\nDTSTART;TZID=Europe/Warsaw:20261204T090000\nSTATUS:CANCELLED");
        assert_eq!(starts(&t, at(2026, 12, 1), at(2027, 1, 1)), ["12-01 09:00", "12-03 15:00"]);
    }

    #[test]
    fn complex_rules() {
        let t = ev("UID:a\nDTSTART;VALUE=DATE:20260130\nRRULE:FREQ=MONTHLY;BYDAY=-1FR");
        assert_eq!(starts(&t, at(2026, 11, 1), at(2027, 1, 1)), ["11-27 00:00", "12-25 00:00"]);
        let t = ev("UID:a\nDTSTART;VALUE=DATE:19900229\nRRULE:FREQ=YEARLY");
        assert!(starts(&t, at(2026, 1, 1), at(2027, 1, 1)).len() <= 1);
        let t = ev("UID:a\nDTSTART;VALUE=DATE:19900507\nRRULE:FREQ=YEARLY");
        assert_eq!(starts(&t, at(2026, 1, 1), at(2027, 1, 1)), ["05-07 00:00"]);
    }

    #[test]
    fn all_day_and_multi_day_ranges() {
        let t = ev("UID:a\nDTSTART;VALUE=DATE:20261025\nDTEND;VALUE=DATE:20261026");
        let e = parse(&t, TZ);
        assert_eq!(expand(&e, TZ, at(2026, 10, 25), at(2026, 10, 26)).len(), 1);
        assert_eq!(expand(&e, TZ, at(2026, 10, 26), at(2026, 10, 27)).len(), 0, "25-godzinna doba nie wchodzi na następny dzień");
        let t = ev("UID:a\nDTSTART;VALUE=DATE:20261220\nDTEND;VALUE=DATE:20261224\nRRULE:FREQ=YEARLY");
        let e = parse(&t, TZ);
        assert_eq!(expand(&e, TZ, at(2026, 12, 23), at(2026, 12, 24)).len(), 1);
    }

    #[test]
    fn broken_input_does_not_panic() {
        for t in ["", "BEGIN:VEVENT\n", "BEGIN:VEVENT\nDTSTART:ąąąą\nEND:VEVENT", "BEGIN:VEVENT\nDTSTART:20261301\nEND:VEVENT"] {
            assert!(parse(t, TZ).is_empty());
        }
        assert_eq!(starts(&ev("DTSTART:20261201T100000\nRRULE:FREQ=BZDURA"), at(2026, 12, 1), at(2027, 1, 1)), ["12-01 10:00"]);
    }

    #[test]
    fn outlook_zone_names() {
        assert!(WINDOWS_ZONES.iter().all(|z| zone(z.0).is_some()));
        let t = ev("UID:a\nDTSTART;TZID=GMT Standard Time:20261201T090000");
        assert_eq!(starts(&t, at(2026, 12, 1), at(2026, 12, 2)), ["12-01 10:00"]);
    }
}

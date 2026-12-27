//! Creating and changing events in iCalendar text. Fields that we don't understand stay as they were.

use crate::ics::{self, rule_part, split_alarms, split_prop, unfold, vevent_blocks, When};
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use chrono_tz::Tz;

#[derive(Clone, Debug, PartialEq)]
pub struct EventForm {
    pub title: String,
    pub location: String,
    pub all_day: bool,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    /// "HH:MM"
    pub start_time: String,
    pub end_time: String,
    /// "", DAILY, WEEKLY, MONTHLY, YEARLY
    pub freq: String,
    /// TRIGGER, "" = none
    pub alarm: String,
}

impl EventForm {
    /// (start, end) in local time; the end of all-day events is exclusive
    pub fn span(&self) -> Result<(NaiveDateTime, NaiveDateTime), String> {
        let time = |s: &str| NaiveTime::parse_from_str(s, "%H:%M").map_err(|_| "Podaj godzinę, na przykład 17:30".to_string());
        if self.title.trim().is_empty() {
            return Err("Wpisz tytuł wydarzenia".into());
        }
        if !matches!(self.freq.as_str(), "" | "DAILY" | "WEEKLY" | "MONTHLY" | "YEARLY") || (!self.alarm.is_empty() && ics::parse_duration(&self.alarm).is_none()) {
            return Err("Nieprawidłowe powtarzanie lub przypomnienie".into());
        }
        let (s, e) = if self.all_day {
            (self.start_date.and_time(NaiveTime::MIN), self.end_date.and_time(NaiveTime::MIN) + Duration::days(1))
        } else {
            (self.start_date.and_time(time(&self.start_time)?), self.end_date.and_time(time(&self.end_time)?))
        };
        if e < s || (self.all_day && e == s) {
            return Err("Koniec wydarzenia jest przed początkiem".into());
        }
        Ok((s, e))
    }
}

const NOT_FOUND: &str = "Nie znaleziono tego wydarzenia. Odśwież kalendarz";
const WARSAW_ZONE: &str = "BEGIN:VTIMEZONE\nTZID:Europe/Warsaw\nBEGIN:DAYLIGHT\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nTZNAME:CEST\nDTSTART:19810329T020000\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\nEND:DAYLIGHT\nBEGIN:STANDARD\nTZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nTZNAME:CET\nDTSTART:19961027T030000\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\nEND:STANDARD\nEND:VTIMEZONE\n";

fn escape(s: &str) -> String {
    s.trim().replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace("\r\n", "\\n").replace('\n', "\\n")
}

fn utc(t: DateTime<Utc>) -> String {
    t.format("%Y%m%dT%H%M%SZ").to_string()
}

/// A date property. The zone is saved, so that a series doesn't move when the clocks change.
fn date_prop(name: &str, n: NaiveDateTime, all_day: bool, local: Tz) -> String {
    if all_day {
        format!("{name};VALUE=DATE:{}", n.format("%Y%m%d"))
    } else if local == Tz::UTC {
        format!("{name}:{}", utc(ics::resolve(n, local).to_utc()))
    } else {
        format!("{name};TZID={}:{}", local.name(), n.format("%Y%m%dT%H%M%S"))
    }
}

pub fn new_id() -> String {
    let g = unsafe { windows::Win32::System::Com::CoCreateGuid() }.unwrap_or_default();
    format!("{g:?}").to_uppercase()
}

fn alarm_block(trigger: &str) -> String {
    if trigger.is_empty() {
        return String::new();
    }
    let id = new_id();
    format!("BEGIN:VALARM\nACTION:DISPLAY\nDESCRIPTION:Przypomnienie\nTRIGGER:{trigger}\nUID:{id}\nX-WR-ALARMUID:{id}\nEND:VALARM\n")
}

/// Folds lines to 75 bytes and ends them with CRLF.
fn finish(text: &str) -> String {
    let mut text = text.to_string();
    if text.contains("TZID=Europe/Warsaw") && !text.contains("\nTZID:Europe/Warsaw\n") {
        if let Some(i) = text.find("BEGIN:VEVENT\n") {
            text.insert_str(i, WARSAW_ZONE);
        }
    }
    let mut out = String::new();
    for line in text.lines().filter(|l| !l.is_empty()) {
        let mut width = 0;
        for c in line.chars() {
            if width + c.len_utf8() > 74 {
                out.push_str("\r\n ");
                width = 1;
            }
            out.push(c);
            width += c.len_utf8();
        }
        out.push_str("\r\n");
    }
    out
}

pub fn create(f: &EventForm, uid: &str, local: Tz) -> Result<String, String> {
    let (s, e) = f.span()?;
    let mut t = format!(
        "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//Docko//EN\nCALSCALE:GREGORIAN\nBEGIN:VEVENT\nUID:{uid}\nDTSTAMP:{}\n{}\n{}\nSUMMARY:{}\n",
        utc(Utc::now()),
        date_prop("DTSTART", s, f.all_day, local),
        date_prop("DTEND", e, f.all_day, local),
        escape(&f.title)
    );
    if !f.location.trim().is_empty() {
        t += &format!("LOCATION:{}\n", escape(&f.location));
    }
    if !f.freq.is_empty() {
        t += &format!("RRULE:FREQ={}\n", f.freq);
    }
    t += &alarm_block(&f.alarm);
    t += "END:VEVENT\nEND:VCALENDAR\n";
    Ok(finish(&t))
}

fn same(a: &When, b: &When, local: Tz) -> bool {
    a.instant(local) == b.instant(local)
}

fn find<'a>(events: &'a [ics::VEvent], key: &When, local: Tz) -> Result<&'a ics::VEvent, String> {
    events
        .iter()
        .find(|e| e.recurrence_id.is_some_and(|r| same(&r, key, local)))
        .or_else(|| events.iter().find(|e| e.recurrence_id.is_none()))
        .ok_or_else(|| NOT_FOUND.into())
}

/// Moves the weekdays in RRULE together with the start of the series.
fn shift_rule(rule: &str, days: i64) -> Result<String, String> {
    if days == 0 {
        return Ok(rule.into());
    }
    let refuse = || Err("Tej serii nie da się tu przenieść na inny dzień".to_string());
    if ["BYMONTHDAY", "BYMONTH", "BYSETPOS", "BYYEARDAY", "BYWEEKNO"].iter().any(|k| rule_part(rule, k).is_some()) {
        return refuse();
    }
    let Some(by) = rule_part(rule, "BYDAY") else { return Ok(rule.into()) };
    const CODES: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
    let moved: Option<Vec<_>> = by.split(',').map(|d| CODES.iter().position(|c| *c == d).map(|i| CODES[(i as i64 + days).rem_euclid(7) as usize])).collect();
    match moved {
        Some(m) if rule_part(rule, "FREQ") == Some("WEEKLY") => Ok(rule.replace(&format!("BYDAY={by}"), &format!("BYDAY={}", m.join(",")))),
        _ => refuse(),
    }
}

/// Changes an event. `key` points to an occurrence; in a series the change applies to the whole series,
/// and in an occurrence changed separately only to that one.
pub fn update(text: &str, key: &When, f: &EventForm, local: Tz) -> Result<String, String> {
    let (new_start, new_end) = f.span()?;
    let text = unfold(text);
    let events = ics::parse(&text, local);
    let ev = find(&events, key, local)?;
    let is_override = ev.recurrence_id.is_some();
    let old_day = ev.start.is_day();
    let (old_start, old_end) = (ev.start.local_naive(local), ev.end.local_naive(local));
    // what the user saw: in a series the clicked occurrence, not its start
    let shown = if is_override { old_start } else { key.local_naive(local) };
    let moved = new_start - shown;
    let time_changed = moved != Duration::zero() || new_end - new_start != old_end - old_start || f.all_day != old_day;
    let (start, end) = (old_start + moved, old_start + moved + (new_end - new_start));
    let freq_changed = !is_override && f.freq != ev.freq();

    let shift = |name: &str, w: &When| date_prop(name, w.local_naive(local) + moved, f.all_day, local);
    let (props, alarms) = split_alarms(&ev.raw);
    let mut lines: Vec<String> = vec![];
    let mut sequence = 0u32;
    for l in props.iter().filter(|l| **l != "END:VEVENT") {
        let name = split_prop(l).map_or("", |p| p.0);
        match name {
            "SUMMARY" | "LOCATION" | "DTSTAMP" | "LAST-MODIFIED" => {}
            "SEQUENCE" => sequence = split_prop(l).and_then(|p| p.2.trim().parse().ok()).unwrap_or(0),
            "DTSTART" | "DTEND" | "DURATION" if time_changed => {}
            "RRULE" | "EXDATE" | "RDATE" if freq_changed => {}
            "EXDATE" | "RDATE" if time_changed => {
                let (_, params, value) = split_prop(l).unwrap();
                lines.extend(value.split(',').filter_map(|v| ics::parse_when(params, v, local)).map(|w| shift(name, &w)));
            }
            "RRULE" if time_changed => {
                let rule = split_prop(l).unwrap().2;
                lines.push(format!("RRULE:{}", shift_rule(rule, (start.date() - old_start.date()).num_days())?));
            }
            _ => lines.push(l.to_string()),
        }
    }
    if time_changed {
        lines.push(date_prop("DTSTART", start, f.all_day, local));
        lines.push(date_prop("DTEND", end, f.all_day, local));
    }
    lines.push(format!("SUMMARY:{}", escape(&f.title)));
    if !f.location.trim().is_empty() {
        lines.push(format!("LOCATION:{}", escape(&f.location)));
    }
    if freq_changed && !f.freq.is_empty() {
        lines.push(format!("RRULE:FREQ={}", f.freq));
    }
    let now = utc(Utc::now());
    lines.extend([format!("DTSTAMP:{now}"), format!("LAST-MODIFIED:{now}"), format!("SEQUENCE:{}", sequence + 1)]);
    let mut block = lines.join("\n") + "\n";
    // when the choice is the same, all reminders stay, also several set on an iPhone
    if f.alarm == ev.trigger && f.all_day == old_day {
        for a in alarms {
            block += &format!("BEGIN:VALARM\n{}\nEND:VALARM\n", a.join("\n"));
        }
    } else {
        block += &alarm_block(&f.alarm);
    }
    block += "END:VEVENT\n";

    let mut out = text.replacen(&ev.raw, &block, 1);
    if !is_override && (time_changed || freq_changed) {
        // occurrences changed separately must point to the new dates of the series
        for o in events.iter().filter(|o| o.recurrence_id.is_some()) {
            let new = if freq_changed {
                String::new()
            } else {
                let id = shift("RECURRENCE-ID", &o.recurrence_id.unwrap());
                o.raw.lines().map(|l| if split_prop(l).is_some_and(|p| p.0 == "RECURRENCE-ID") { id.clone() } else { l.into() }).collect::<Vec<_>>().join("\n") + "\n"
            };
            out = out.replacen(&o.raw, &new, 1);
        }
    }
    Ok(finish(&out))
}

/// Deletes one occurrence of a series.
pub fn delete_occurrence(text: &str, key: &When, local: Tz) -> Result<String, String> {
    let text = unfold(text);
    let events = ics::parse(&text, local);
    let master = events.iter().find(|e| e.recurrence_id.is_none()).ok_or(NOT_FOUND)?;
    let ex = match master.start {
        When::Day(_) => date_prop("EXDATE", key.naive(), true, local),
        When::At(_, tz) => {
            let t = key.instant(tz);
            if tz == Tz::UTC { format!("EXDATE:{}", utc(t.to_utc())) } else { format!("EXDATE;TZID={}:{}", tz.name(), t.format("%Y%m%dT%H%M%S")) }
        }
    };
    let body = master.raw.trim_end().strip_suffix("END:VEVENT").ok_or(NOT_FOUND)?;
    let mut out = text.replacen(&master.raw, &format!("{body}{ex}\nEND:VEVENT\n"), 1);
    for o in events.iter().filter(|e| e.recurrence_id.is_some_and(|r| same(&r, key, local))) {
        out = out.replacen(&o.raw, "", 1);
    }
    debug_assert!(!vevent_blocks(&out).is_empty());
    Ok(finish(&out))
}

#[cfg(test)]
mod tests {
    use super::*;
    const TZ: Tz = Tz::Europe__Warsaw;

    fn d(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }
    fn form(title: &str, day: NaiveDate, from: &str, to: &str) -> EventForm {
        EventForm { title: title.into(), location: String::new(), all_day: false, start_date: day, end_date: day, start_time: from.into(), end_time: to.into(), freq: String::new(), alarm: String::new() }
    }
    fn dates(text: &str) -> Vec<String> {
        let e = ics::parse(text, TZ);
        let r = |m, day| ics::resolve(d(m, day).and_time(NaiveTime::MIN), TZ);
        let mut v: Vec<_> = ics::expand(&e, TZ, r(10, 1), r(12, 31)).iter().map(|o| format!("{} {}", o.start.format("%m-%d %H:%M"), o.event.title)).collect();
        v.sort();
        v
    }
    fn key(m: u32, day: u32, h: u32) -> When {
        When::At(d(m, day).and_hms_opt(h, 0, 0).unwrap(), TZ)
    }

    #[test]
    fn create_round_trip() {
        let mut f = form("Kawa; ciasto, \\ żółć bardzo długi tytuł który na pewno wymaga zawinięcia linii w pliku", d(12, 1), "09:00", "10:00");
        f.alarm = "-PT15M".into();
        let t = create(&f, "U1", TZ).unwrap();
        assert!(t.lines().all(|l| l.len() <= 75));
        assert!(t.contains("BEGIN:VTIMEZONE"));
        let e = &ics::parse(&t, TZ)[0];
        assert_eq!((e.title.as_str(), e.trigger.as_str()), (f.title.as_str(), "-PT15M"));
        assert_eq!(e.start, key(12, 1, 9));
        // other zones keep their hour in a series too
        assert!(create(&f, "U", Tz::America__New_York).unwrap().contains("DTSTART;TZID=America/New_York:20261201T090000"));
    }

    #[test]
    fn validation() {
        assert!(create(&form(" ", d(12, 1), "09:00", "10:00"), "U", TZ).is_err());
        assert!(create(&form("a", d(12, 1), "11:00", "10:00"), "U", TZ).is_err());
        let mut f = form("a", d(12, 1), "", "");
        f.freq = "DAILY\nX:1".into();
        assert!(create(&f, "U", TZ).is_err());
    }

    const SERIES: &str = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:s\nDTSTART;TZID=Europe/Warsaw:20261130T090000\nDTEND;TZID=Europe/Warsaw:20261130T100000\nRRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=4\nEXDATE;TZID=Europe/Warsaw:20261207T090000\nSUMMARY:Seria\nX-INNE:zostaje\nSEQUENCE:2\nBEGIN:VALARM\nACTION:DISPLAY\nTRIGGER:-PT5M\nEND:VALARM\nBEGIN:VALARM\nACTION:DISPLAY\nTRIGGER:-P1D\nEND:VALARM\nEND:VEVENT\nBEGIN:VEVENT\nUID:s\nRECURRENCE-ID;TZID=Europe/Warsaw:20261214T090000\nDTSTART;TZID=Europe/Warsaw:20261214T120000\nDTEND;TZID=Europe/Warsaw:20261214T130000\nSUMMARY:Inne\nEND:VEVENT\nEND:VCALENDAR\n";

    #[test]
    fn rename_series_leaves_everything_else() {
        let mut f = form("Nowa", d(12, 21), "09:00", "10:00");
        f.freq = "WEEKLY".into();
        f.alarm = "-PT5M".into();
        let t = update(SERIES, &key(12, 21, 9), &f, TZ).unwrap();
        assert_eq!(dates(&t), ["11-30 09:00 Nowa", "12-14 12:00 Inne", "12-21 09:00 Nowa"]);
        assert!(t.contains("X-INNE:zostaje") && t.contains("SEQUENCE:3") && t.contains("TRIGGER:-P1D"));
    }

    #[test]
    fn move_series_moves_exceptions_and_weekday() {
        let mut f = form("Seria", d(12, 22), "10:00", "11:00");
        f.freq = "WEEKLY".into();
        f.alarm = "-PT5M".into();
        let t = update(SERIES, &key(12, 21, 9), &f, TZ).unwrap();
        assert_eq!(dates(&t), ["12-01 10:00 Seria", "12-14 12:00 Inne", "12-22 10:00 Seria"]);
    }

    #[test]
    fn edit_and_delete_single_occurrence() {
        let t = update(SERIES, &key(12, 14, 9), &form("Tylko to", d(12, 15), "08:00", "09:00"), TZ).unwrap();
        assert_eq!(dates(&t), ["11-30 09:00 Seria", "12-15 08:00 Tylko to", "12-21 09:00 Seria"]);
        let t = delete_occurrence(&t, &key(12, 14, 9), TZ).unwrap();
        assert_eq!(dates(&t), ["11-30 09:00 Seria", "12-21 09:00 Seria"]);
        let t = delete_occurrence(&t, &key(12, 21, 9), TZ).unwrap();
        assert_eq!(dates(&t), ["11-30 09:00 Seria"]);
    }

    #[test]
    fn delete_from_utc_series() {
        let s = "BEGIN:VEVENT\nUID:u\nDTSTART:20261201T080000Z\nDTEND:20261201T090000Z\nRRULE:FREQ=DAILY;COUNT=3\nSUMMARY:U\nEND:VEVENT\n";
        let t = delete_occurrence(s, &When::At(d(12, 2).and_hms_opt(8, 0, 0).unwrap(), Tz::UTC), TZ).unwrap();
        assert_eq!(dates(&t), ["12-01 09:00 U", "12-03 09:00 U"]);
    }

    #[test]
    fn switch_to_all_day_and_refuse_monthly_move() {
        let s = create(&form("a", d(12, 1), "09:00", "10:00"), "U", TZ).unwrap();
        let mut f = form("a", d(12, 1), "", "");
        f.all_day = true;
        f.end_date = d(12, 2);
        let t = update(&s, &key(12, 1, 9), &f, TZ).unwrap();
        assert!(t.contains("DTSTART;VALUE=DATE:20261201") && t.contains("DTEND;VALUE=DATE:20261203"));
        assert!(shift_rule("FREQ=MONTHLY;BYDAY=1MO", 1).is_err());
    }
}

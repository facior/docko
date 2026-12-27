//! The window for adding and changing an event, opened from the calendar on the desktop.
use crate::config::{self, color};
use crate::draw::Canvas;
use crate::edit::{self, EventForm};
use crate::events::{self, Resource};
use crate::ics::{self, When};
use crate::lang::{self, tr};
use crate::update::encode;
use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use std::cell::RefCell;
use windows::core::{w, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const W: f32 = 430.0;
const H: f32 = 476.0;
const ROW: f32 = 44.0;
const TOP: f32 = 16.0;
/// start of the column with values, and its width
const X: f32 = 138.0;
const VW: f32 = W - X - 20.0;
const TEXT: u32 = 0xffebeef5;
const DIM: u32 = 0xffa4a9b6;
const FIELD: u32 = 0xff343842;
const HOT: u32 = 0xff424754;

const TITLE: usize = 0;
const DAY: usize = 1;
const TIME: usize = 2;
const LAST_DAY: usize = 3;
const LAST_TIME: usize = 4;
const PLACE: usize = 5;
/// (row, left edge, width) of every text field
const FIELDS: [(f32, f32, f32); 6] = [(0.0, X, VW), (1.0, X, 158.0), (1.0, X + 166.0, VW - 166.0), (2.0, X, 158.0), (2.0, X + 166.0, VW - 166.0), (7.0, X, VW)];
const LABELS: [&str; 8] = ["Tytuł", "Początek", "Koniec", "Cały dzień", "Powtarzanie", "Przypomnienie", "Kalendarz", "Miejsce"];

const REPEAT: [(&str, &str); 5] = [("Nie powtarza się", ""), ("Codziennie", "DAILY"), ("Co tydzień", "WEEKLY"), ("Co miesiąc", "MONTHLY"), ("Co rok", "YEARLY")];
const ALARMS: [(&str, &str); 7] = [
    ("Jak w ustawieniach", ""), ("W chwili rozpoczęcia", "PT0S"), ("5 minut wcześniej", "-PT5M"), ("15 minut wcześniej", "-PT15M"),
    ("30 minut wcześniej", "-PT30M"), ("Godzinę wcześniej", "-PT1H"), ("Dzień wcześniej", "-P1D"),
];
const DAY_ALARMS: [(&str, &str); 3] = [("Bez przypomnienia", ""), ("Tego dnia o 9:00", "PT9H"), ("Dzień wcześniej o 9:00", "-PT15H")];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    AllDay,
    Repeat,
    Alarm,
    Target,
    Delete,
    Cancel,
    Save,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stop {
    Field(usize),
    Act(Act),
}

/// The event being changed
struct Old {
    resource: Resource,
    key: When,
    series: bool,
}

struct Editor {
    hwnd: HWND,
    canvas: Canvas,
    scale: f32,
    accent: u32,
    font: HFONT,
    fields: Vec<HWND>,
    all_day: bool,
    freq: String,
    alarm: String,
    /// (address, name) and which one is chosen
    targets: Vec<(String, String)>,
    target: usize,
    old: Option<Old>,
    /// the last correct start: when it moves, the end moves too
    start: NaiveDateTime,
    note: String,
    focus: Option<Act>,
    hot: Option<Act>,
}

thread_local!(static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) });

fn with<R>(f: impl FnOnce(&mut Editor) -> R) -> Option<R> {
    EDITOR.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.as_mut().map(f)))
}

fn show_day(d: NaiveDate) -> String {
    d.format(if lang::polish() { "%d.%m.%Y" } else { "%Y-%m-%d" }).to_string()
}

fn read_day(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    ["%d.%m.%Y", "%Y-%m-%d", "%d-%m-%Y", "%d/%m/%Y"].iter().find_map(|f| NaiveDate::parse_from_str(s, f).ok()).filter(|d| (1970..2200).contains(&chrono::Datelike::year(d)))
}

/// "17:30", "17.30", "1730" or "17"
fn read_time(s: &str) -> Option<NaiveTime> {
    let s = s.trim().replace('.', ":");
    let (h, m) = match s.split_once(':') {
        Some(p) => p,
        None if s.len() > 2 && s.is_ascii() => s.split_at(s.len() - 2),
        None => (s.as_str(), "0"),
    };
    NaiveTime::from_hms_opt(h.parse().ok()?, m.parse().ok()?, 0)
}

/// The Google Calendar page with the event filled in; the user saves it there
fn google(f: &EventForm, zone: &str) -> Result<String, String> {
    let (from, to) = f.span()?;
    let form = if f.all_day { "%Y%m%d" } else { "%Y%m%dT%H%M%S" };
    let mut u = format!("https://calendar.google.com/calendar/render?action=TEMPLATE&text={}&dates={}/{}&ctz={}", encode(f.title.trim()), from.format(form), to.format(form), encode(zone));
    if !f.location.trim().is_empty() {
        u += &format!("&location={}", encode(f.location.trim()));
    }
    if !f.freq.is_empty() {
        u += &format!("&recur=RRULE:FREQ={}", f.freq);
    }
    Ok(u)
}

/// What the form shows for an existing event
fn load(r: &Resource, key: &str) -> Option<(EventForm, Old)> {
    let tz = crate::fetch::local_zone();
    let key = ics::parse_when("", key, tz)?;
    let all = ics::parse(&r.text, tz);
    let own = all.iter().find(|e| e.recurrence_id.is_some_and(|i| i.instant(tz) == key.instant(tz)));
    let e = own.or_else(|| all.iter().find(|e| e.recurrence_id.is_none()))?;
    let (from, to) = (e.start.local_naive(tz), e.end.local_naive(tz));
    let start = if own.is_some() { from } else { key.local_naive(tz) };
    let all_day = e.start.is_day();
    let end = start + (to - from) - if all_day { Duration::days(1) } else { Duration::zero() };
    let end = end.max(start);
    let hour = |t: NaiveDateTime| t.format("%H:%M").to_string();
    let form = EventForm {
        title: e.title.clone(), location: e.location.clone(), all_day, start_date: start.date(), end_date: end.date(), start_time: hour(start), end_time: hour(end), freq: e.freq(), alarm: e.trigger.clone(),
    };
    let series = own.is_some() || e.rrule.is_some() || !e.rdates.is_empty();
    Some((form, Old { resource: r.clone(), key, series }))
}

impl Editor {
    fn alarms(&self) -> &'static [(&'static str, &'static str)] {
        if self.all_day { &DAY_ALARMS } else { &ALARMS }
    }

    fn alarm_name(&self) -> &'static str {
        let s = ics::parse_duration(&self.alarm);
        self.alarms().iter().find(|a| ics::parse_duration(a.1) == s).map_or("Bez zmian", |a| a.0)
    }

    fn acts(&self) -> Vec<(Act, (f32, f32, f32, f32))> {
        let row = |i: usize| (X, TOP + i as f32 * ROW, VW, 34.0);
        let y = H - 54.0;
        let mut v = vec![(Act::AllDay, (X, TOP + 3.0 * ROW, VW, 34.0)), (Act::Repeat, row(4)), (Act::Alarm, row(5))];
        // only an event from this computer can move to another calendar
        if self.old.is_none() || self.local() {
            v.push((Act::Target, row(6)));
        }
        if self.old.is_some() {
            v.push((Act::Delete, (20.0, y, 100.0, 38.0)));
        }
        v.extend([(Act::Cancel, (W - 236.0, y, 104.0, 38.0)), (Act::Save, (W - 124.0, y, 104.0, 38.0))]);
        v
    }

    /// Does the event stay on this computer only
    fn local(&self) -> bool {
        self.old.as_ref().is_some_and(|o| o.resource.account == events::LOCAL)
    }

    /// Everything the Tab key goes through
    fn stops(&self) -> Vec<Stop> {
        let mut v: Vec<_> = (TITLE..=LAST_TIME).filter(|i| !self.all_day || ![TIME, LAST_TIME].contains(i)).map(Stop::Field).collect();
        for (a, _) in self.acts() {
            v.push(Stop::Act(a));
            if a == Act::Target || (a == Act::Alarm && self.old.is_some() && !self.local()) {
                v.push(Stop::Field(PLACE));
            }
        }
        v
    }

    fn hit(&self, lp: LPARAM) -> Option<Act> {
        let (x, y) = (lp.0 as i16 as f32 / self.scale, (lp.0 >> 16) as i16 as f32 / self.scale);
        self.acts().into_iter().find(|(_, r)| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3).map(|a| a.0)
    }

    fn field(&self, i: usize) -> String {
        let mut b = [0u16; 1024];
        unsafe { GetWindowTextW(self.fields[i], &mut b) };
        crate::apps::wide(&b)
    }

    fn write(&self, i: usize, t: &str) {
        unsafe { let _ = SetWindowTextW(self.fields[i], &HSTRING::from(t)); }
    }

    fn moment(&self, day: usize, time: usize) -> Option<NaiveDateTime> {
        Some(read_day(&self.field(day))?.and_time(if self.all_day { NaiveTime::MIN } else { read_time(&self.field(time))? }))
    }

    /// After the start changes the event keeps its length
    fn follow(&mut self) {
        let Some(now) = self.moment(DAY, TIME) else { return };
        if now != self.start {
            if let Some(end) = self.moment(LAST_DAY, LAST_TIME) {
                let end = end + (now - self.start);
                self.write(LAST_DAY, &show_day(end.date()));
                if !self.all_day {
                    self.write(LAST_TIME, &end.format("%H:%M").to_string());
                }
            }
            self.start = now;
        }
    }

    fn form(&mut self) -> Result<EventForm, String> {
        self.follow();
        let day = |t: String| read_day(&t).ok_or(format!("Podaj dzień, na przykład {}", show_day(self.start.date())));
        let time = |t: String| if self.all_day { Ok(String::new()) } else { read_time(&t).map(|t| t.format("%H:%M").to_string()).ok_or("Podaj godzinę, na przykład 17:30".to_string()) };
        let f = EventForm {
            title: self.field(TITLE), location: self.field(PLACE), all_day: self.all_day, start_date: day(self.field(DAY))?, end_date: day(self.field(LAST_DAY))?,
            start_time: time(self.field(TIME))?, end_time: time(self.field(LAST_TIME))?, freq: self.freq.clone(), alarm: self.alarm.clone(),
        };
        f.span().map(|_| f)
    }

    fn all_day(&mut self, on: bool) {
        self.all_day = on;
        self.alarm.clear();
        for i in [TIME, LAST_TIME] {
            unsafe { let _ = ShowWindow(self.fields[i], if on { SW_HIDE } else { SW_SHOWNA }); }
        }
        if !on && self.field(TIME).trim().is_empty() {
            self.write(TIME, "09:00");
            self.write(LAST_TIME, "10:00");
        }
        self.start = self.moment(DAY, TIME).unwrap_or(self.start);
    }

    /// Ok(address) = a page to open
    fn save(&mut self) -> Result<Option<String>, String> {
        let f = self.form()?;
        let tz = crate::fetch::local_zone();
        if let Some(o) = &self.old {
            let text = edit::update(&o.resource.text, &o.key, &f, tz)?;
            let target = &self.targets[self.target].0;
            if self.local() && target != events::LOCAL {
                events::add(target, &edit::new_id(), text)?;
                events::remember_target(target);
                return events::put(Resource { text: String::new(), ..o.resource.clone() }, false).map(|_| None);
            }
            return events::put(Resource { text, ..o.resource.clone() }, false).map(|_| None);
        }
        let target = self.targets[self.target].0.clone();
        let page = if target.starts_with(events::GOOGLE) {
            Some(google(&f, tz.name())?)
        } else {
            let id = edit::new_id();
            events::add(&target, &id, edit::create(&f, &id, tz)?)?;
            None
        };
        events::remember_target(&target);
        Ok(page)
    }

    fn paint(&self) {
        let (c, s) = (&self.canvas, self.scale);
        let fill = |x: f32, y: f32, w: f32, h: f32, r: f32, col: u32| c.fill(x * s, y * s, w * s, h * s, r * s, col);
        let label = |t: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, col: u32| c.label(t, x * s, y * s, w * s, h * s, size * s, bold, col);
        c.fill(-2.0, -2.0, W * s + 4.0, H * s + 4.0, 0.0, 0xff17191e);
        for (i, t) in LABELS.iter().enumerate() {
            label(tr(t), 20.0, TOP + i as f32 * ROW, X - 26.0, 34.0, 13.0, true, TEXT);
        }
        let focused = unsafe { GetFocus() };
        for (i, (row, x, w)) in FIELDS.iter().enumerate() {
            if self.all_day && [TIME, LAST_TIME].contains(&i) {
                continue;
            }
            fill(*x, TOP + row * ROW, *w, 34.0, 8.0, FIELD);
            if self.fields.get(i) == Some(&focused) {
                c.outline(x * s, (TOP + row * ROW) * s, w * s, 34.0 * s, 8.0 * s, self.accent, 1.5 * s);
            }
        }
        if let Some(o) = self.old.as_ref().filter(|_| !self.local()) {
            let name = events::overview().into_iter().find(|a| a.0.id == o.resource.account).map(|a| a.0.name).unwrap_or_default();
            label(&name, X + 12.0, TOP + 6.0 * ROW, VW - 24.0, 34.0, 13.0, false, DIM);
        }
        for (a, (x, y, w, h)) in self.acts() {
            let hot = self.hot == Some(a);
            let mut round = 8.0;
            match a {
                Act::AllDay => {
                    let x = x + w - 42.0;
                    fill(x, y + 5.5, 42.0, 23.0, 11.5, if self.all_day { self.accent } else if hot { HOT } else { FIELD });
                    fill(x + if self.all_day { 22.0 } else { 3.0 }, y + 8.5, 17.0, 17.0, 8.5, 0xffffffff);
                }
                Act::Repeat | Act::Alarm | Act::Target => {
                    fill(x, y, w, h, 8.0, if hot { HOT } else { FIELD });
                    let t = match a {
                        Act::Repeat => tr(REPEAT.iter().find(|r| r.1 == self.freq).map_or("Bez zmian", |r| r.0)),
                        Act::Alarm => tr(self.alarm_name()),
                        _ => &self.targets[self.target].1,
                    };
                    label(t, x + 12.0, y, w - 44.0, h, 13.0, false, TEXT);
                    c.glyph("\u{E70D}", (x + w - 32.0) * s, y * s, 24.0 * s, h * s, 10.0 * s, DIM);
                }
                _ => {
                    round = h / 2.0;
                    let (t, back) = match a {
                        Act::Save => ("Zapisz", self.accent),
                        Act::Delete => ("Usuń", 0xffb93a3a),
                        _ => ("Anuluj", FIELD),
                    };
                    fill(x, y, w, h, round, back);
                    if hot {
                        fill(x, y, w, h, round, 0x28ffffff);
                    }
                    c.text(tr(t), x * s, y * s, w * s, h * s, 13.0 * s, true, if a == Act::Save { config::ink(self.accent) } else { TEXT }, true);
                }
            }
            if self.focus == Some(a) {
                c.outline((x - 3.0) * s, (y - 3.0) * s, (w + 6.0) * s, (h + 6.0) * s, (round + 3.0) * s, TEXT, 1.5 * s);
            }
        }
        let (t, col) = if !self.note.is_empty() {
            (lang::message(&self.note), 0xffff7878)
        } else if self.old.is_none() && self.targets[self.target].0.starts_with(events::GOOGLE) {
            (tr("Zapis dokończysz na stronie Google w przeglądarce.").into(), DIM)
        } else if self.old.as_ref().is_some_and(|o| o.series) {
            (tr("Zmiana obejmie wszystkie powtórzenia.").into(), DIM)
        } else if (self.old.is_none() || self.local()) && self.targets[self.target].0 == events::LOCAL {
            (tr("Docko zapisuje tylko na tym komputerze.").into(), DIM)
        } else {
            (String::new(), DIM)
        };
        label(&t, 20.0, TOP + 8.0 * ROW + 6.0, W - 40.0, 22.0, 12.5, false, col);
        unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
    }
}

/// A new event on the given day, by default at the next full hour
pub fn add(day: NaiveDate) {
    let now = chrono::Local::now().naive_local();
    let hour = |h: u32| format!("{h:02}:00");
    // late in the evening there is no full hour left on that day
    let h = if now.hour() < 22 { now.hour() + 1 } else { 9 };
    let f = EventForm { title: String::new(), location: String::new(), all_day: false, start_date: day, end_date: day, start_time: hour(h), end_time: hour(h + 1), freq: String::new(), alarm: String::new() };
    show(f, None);
}

/// Calendars to choose from; an event from this computer starts at its own and can move to an account
fn targets(old: Option<&Old>) -> Vec<(String, String)> {
    let mut v = events::targets();
    if old.is_some() {
        v.retain(|t| !t.0.starts_with(events::GOOGLE));
        v.sort_by_key(|t| t.0 != events::LOCAL);
    }
    v
}

/// Opens an event from the list
pub fn change(url: &str, key: &str) {
    if let Some((f, old)) = events::resource(url).and_then(|r| load(&r, key)) {
        show(f, Some(old));
    }
}

fn show(f: EventForm, old: Option<Old>) {
    if let Some(h) = with(|p| p.hwnd) {
        unsafe { let _ = SetForegroundWindow(h); }
        return;
    }
    let Some((accent, scale, test)) = crate::with(|d| (color(&d.cfg.accent, 255), d.scale, d.test)) else { return };
    unsafe {
        let style = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let a = crate::work_area();
        let scale = scale.min((a.bottom - a.top) as f32 / (H + 60.0));
        let (w, h) = ((W * scale) as i32, (H * scale) as i32);
        let mut r = RECT { left: 0, top: 0, right: w, bottom: h };
        let _ = AdjustWindowRectEx(&mut r, style, false, WINDOW_EX_STYLE(0));
        let (ww, wh) = (r.right - r.left, r.bottom - r.top);
        let y = if test { -9000 } else { (a.top + a.bottom - wh) / 2 };
        let name = if old.is_some() { "Zmień wydarzenie" } else { "Nowe wydarzenie" };
        let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("DockWydarzenie"), &lang::wide(name), style, (a.left + a.right - ww) / 2, y, ww, wh, None, None, None, None) else { return };
        let dark = BOOL::from(true);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let caption = COLORREF(0x001e1917);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &caption as *const _ as _, 4);
        let font = CreateFontW((-13.5 * scale) as i32, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
        let texts = [f.title.clone(), show_day(f.start_date), f.start_time.clone(), show_day(f.end_date), f.end_time.clone(), f.location.clone()];
        let mut fields = vec![];
        for (i, (row, x, w)) in FIELDS.iter().enumerate() {
            let show = if f.all_day && [TIME, LAST_TIME].contains(&i) { WINDOW_STYLE(0) } else { WS_VISIBLE };
            let Ok(e) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), &HSTRING::from(&texts[i]), WS_CHILD | show | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                ((x + 12.0) * scale) as i32, ((TOP + row * ROW + 8.0) * scale) as i32, ((w - 24.0) * scale) as i32, (20.0 * scale) as i32, Some(hwnd), None, None, None) else { let _ = DestroyWindow(hwnd); return };
            SendMessageW(e, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            SendMessageW(e, EM_SETLIMITTEXT, Some(WPARAM(if [TITLE, PLACE].contains(&i) { 150 } else { 10 })), None);
            fields.push(e);
        }
        let start = f.start_date.and_time(if f.all_day { NaiveTime::MIN } else { read_time(&f.start_time).unwrap_or_default() });
        let title = fields[TITLE];
        EDITOR.with(|p| {
            *p.borrow_mut() = Some(Editor {
                hwnd, canvas: Canvas::new(w, h), scale, accent, font, fields, all_day: f.all_day, freq: f.freq, alarm: f.alarm, targets: targets(old.as_ref()), target: 0, old, start, note: String::new(), focus: None, hot: None,
            })
        });
        with(|p| p.paint());
        let _ = ShowWindow(hwnd, if test { SW_SHOWNOACTIVATE } else { SW_SHOW });
        if !test {
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(title));
        }
    }
}

/// A list below a button; returns the chosen row
fn choose(hwnd: HWND, act: Act, rows: &[(String, bool)]) -> Option<usize> {
    let (x, y) = with(|p| p.acts().iter().find(|a| a.0 == act).map(|a| (a.1 .0 * p.scale, (a.1 .1 + a.1 .3) * p.scale)))??;
    unsafe {
        let m = CreatePopupMenu().ok()?;
        for (i, (t, on)) in rows.iter().enumerate() {
            let _ = AppendMenuW(m, if *on { MF_STRING | MF_CHECKED } else { MF_STRING }, i + 1, &HSTRING::from(t.replace('&', "&&")));
        }
        let mut p = POINT { x: x as i32, y: y as i32 };
        let _ = ClientToScreen(hwnd, &mut p);
        let r = TrackPopupMenu(m, TPM_RETURNCMD, p.x, p.y, None, hwnd, None).0;
        let _ = DestroyMenu(m);
        (r > 0).then(|| r as usize - 1)
    }
}

fn delete(hwnd: HWND) -> Result<bool, String> {
    let Some(Some((r, key, series, title))) = with(|p| p.old.as_ref().map(|o| (o.resource.clone(), o.key, o.series, p.field(TITLE)))) else { return Ok(false) };
    let ask = |t: &str, buttons| unsafe { MessageBoxW(Some(hwnd), &lang::wide(t), w!("Docko"), buttons | MB_ICONQUESTION | MB_DEFBUTTON2) };
    let text = if series {
        match ask("To wydarzenie się powtarza. Usunąć tylko ten jeden termin?\n\nTak: tylko ten termin. Nie: wszystkie powtórzenia.", MB_YESNOCANCEL) {
            IDYES => edit::delete_occurrence(&r.text, &key, crate::fetch::local_zone())?,
            IDNO => String::new(),
            _ => return Ok(false),
        }
    } else if ask(&format!("Usunąć wydarzenie „{title}”?"), MB_YESNO) == IDYES {
        String::new()
    } else {
        return Ok(false);
    };
    events::put(Resource { text, ..r }, false).map(|_| true)
}

fn close(hwnd: HWND) {
    unsafe { let _ = DestroyWindow(hwnd); }
    crate::with(|d| d.extras(false));
}

fn run(hwnd: HWND, act: Act) {
    with(|p| p.note.clear());
    match act {
        Act::AllDay => { with(|p| p.all_day(!p.all_day)); }
        Act::Repeat => {
            let Some(rows) = with(|p| REPEAT.map(|r| (tr(r.0).to_string(), r.1 == p.freq)).to_vec()) else { return };
            if let Some(i) = choose(hwnd, act, &rows) {
                with(|p| p.freq = REPEAT[i].1.into());
            }
        }
        Act::Alarm => {
            let Some((list, now)) = with(|p| (p.alarms(), p.alarm_name())) else { return };
            let rows: Vec<_> = list.iter().map(|a| (tr(a.0).to_string(), a.0 == now)).collect();
            if let Some(i) = choose(hwnd, act, &rows) {
                with(|p| p.alarm = list[i].1.into());
            }
        }
        Act::Target => {
            let Some(mut rows) = with(|p| p.targets.iter().enumerate().map(|(i, t)| (t.1.clone(), i == p.target)).collect::<Vec<_>>()) else { return };
            let n = rows.len();
            if !events::online() {
                rows.push((tr("Podepnij konto iCloud…").into(), false));
            }
            match choose(hwnd, act, &rows) {
                Some(i) if i == n => {
                    close(hwnd);
                    return crate::panel::open_calendars();
                }
                Some(i) => { with(|p| p.target = i); }
                None => {}
            }
        }
        Act::Cancel => return close(hwnd),
        Act::Save => match with(|p| p.save()) {
            Some(Ok(page)) => {
                close(hwnd);
                if let Some(u) = page {
                    crate::open(&u);
                }
                return;
            }
            Some(Err(e)) => { with(|p| p.note = e); }
            None => return,
        },
        Act::Delete => match delete(hwnd) {
            Ok(true) => return close(hwnd),
            Ok(false) => {}
            Err(e) => { with(|p| p.note = e); }
        },
    }
    with(|p| p.paint());
}

/// Keys in the whole window, also in its text fields
pub fn key(m: &MSG) -> bool {
    if m.message != WM_KEYDOWN {
        return false;
    }
    let Some(Some((hwnd, field, focus))) = with(|p| {
        let field = p.fields.iter().position(|f| *f == m.hwnd);
        (field.is_some() || m.hwnd == p.hwnd).then_some((p.hwnd, field, p.focus))
    }) else { return false };
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
    match VIRTUAL_KEY(m.wParam.0 as u16) {
        VK_ESCAPE => run(hwnd, Act::Cancel),
        VK_TAB => {
            let next = with(|p| {
                let v = p.stops();
                let now = field.map(Stop::Field).or(focus.map(Stop::Act)).and_then(|s| v.iter().position(|x| *x == s));
                let n = v.len();
                let next = v[match now { Some(i) if down(VK_SHIFT) => (i + n - 1) % n, Some(i) => (i + 1) % n, None => 0 }];
                p.focus = if let Stop::Act(a) = next { Some(a) } else { None };
                if let Stop::Field(i) = next { p.fields[i] } else { p.hwnd }
            });
            if let Some(h) = next {
                unsafe {
                    let _ = SetFocus(Some(h));
                    if h != hwnd {
                        SendMessageW(h, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                    }
                }
                with(|p| p.paint());
            }
        }
        VK_RETURN | VK_SPACE if field.is_none() => if let Some(a) = focus { run(hwnd, a) },
        VK_RETURN => run(hwnd, Act::Save),
        _ => return false,
    }
    true
}

pub fn register(module: HINSTANCE) {
    unsafe {
        let c = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: w!("DockWydarzenie"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), hIcon: LoadIconW(Some(module), PCWSTR(1 as _)).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&c);
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            with(|p| p.canvas.blit(dc));
            let _ = EndPaint(hwnd, &ps);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            with(|p| {
                let h = p.hit(lp);
                if h != p.hot {
                    p.hot = h;
                    p.paint();
                }
            });
        }
        WM_MOUSELEAVE => {
            with(|p| if p.hot.take().is_some() { p.paint() });
        }
        WM_LBUTTONUP => {
            if let Some(Some(a)) = with(|p| p.hit(lp)) {
                run(hwnd, a);
            }
        }
        WM_COMMAND => {
            match (wp.0 >> 16) as u32 {
                EN_SETFOCUS => { with(|p| { p.focus = None; p.paint() }); }
                EN_KILLFOCUS => { with(|p| { if p.fields.iter().position(|f| f.0 as isize == lp.0).is_some_and(|i| [DAY, TIME].contains(&i)) { p.follow() } p.paint() }); }
                _ => {}
            }
        }
        WM_CTLCOLOREDIT => {
            let dc = HDC(wp.0 as _);
            SetTextColor(dc, COLORREF(0x00f5eeeb));
            SetBkColor(dc, COLORREF(0x00423834));
            SetDCBrushColor(dc, COLORREF(0x00423834));
            return LRESULT(GetStockObject(DC_BRUSH).0 as isize);
        }
        WM_NCDESTROY => {
            let old = EDITOR.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.take()));
            if let Some(p) = old {
                let _ = DeleteObject(p.font.into());
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_hours() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 28);
        assert_eq!([" 28.12.2026", "2026-12-28", "28/12/2026", "28-12-2026"].map(read_day), [d; 4]);
        assert_eq!((read_day("30.02.2026"), read_day("28.12.26"), read_day("")), (None, None, None));
        let t = |h, m| NaiveTime::from_hms_opt(h, m, 0);
        assert_eq!(["17:30", "17.30", "1730", "9", "930", "24:00", "", "x", "ąę"].map(read_time), [t(17, 30), t(17, 30), t(17, 30), t(9, 0), t(9, 30), None, None, None, None]);
    }

    fn form() -> EventForm {
        let d = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        EventForm { title: "Kawa & ciasto".into(), location: "Dom".into(), all_day: false, start_date: d, end_date: d, start_time: "17:00".into(), end_time: "18:30".into(), freq: "WEEKLY".into(), alarm: "-PT15M".into() }
    }

    #[test]
    fn google_page() {
        let mut f = form();
        assert_eq!(google(&f, "Europe/Warsaw").unwrap(), "https://calendar.google.com/calendar/render?action=TEMPLATE&text=Kawa+%26+ciasto&dates=20261228T170000/20261228T183000&ctz=Europe%2FWarsaw&location=Dom&recur=RRULE:FREQ=WEEKLY");
        (f.all_day, f.location, f.freq) = (true, String::new(), String::new());
        assert!(google(&f, "UTC").unwrap().contains("&dates=20261228/20261229&"));
        f.title = " ".into();
        assert!(google(&f, "UTC").is_err());
    }

    #[test]
    fn saved_event_comes_back() {
        let tz = crate::fetch::local_zone();
        let r = |f: &EventForm| Resource { text: edit::create(f, "U", tz).unwrap(), ..Default::default() };
        let (f, old) = load(&r(&form()), "20270104T160000Z").unwrap();
        // the clicked occurrence, not the beginning of the series
        let days = f.start_date - form().start_date;
        assert!(old.series && days.num_days() == 7 || tz != chrono_tz::Tz::Europe__Warsaw);
        assert_eq!((f.title, f.location, f.freq, f.alarm), ("Kawa & ciasto".into(), "Dom".into(), "WEEKLY".to_string(), "-PT15M".to_string()));
        let mut d = form();
        (d.all_day, d.freq, d.end_date) = (true, String::new(), d.start_date + Duration::days(2));
        let (f, old) = load(&r(&d), "20261228").unwrap();
        assert_eq!((f.all_day, f.start_date, f.end_date, old.series), (true, d.start_date, d.end_date, false));
    }
}

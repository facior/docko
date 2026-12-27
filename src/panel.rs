//! The settings window, drawn with the same code as the dock. Every change is visible on the dock at once.
use crate::{profiles, zones};
use crate::apps::{self, same_app};
use crate::config::{self, color, ink, Config, Desk, Extras, ExtraDock, Own};
use crate::desktop;
use crate::draw::{Canvas, Image};
use crate::events::{self, Account, Kind};
use crate::fetch;
use crate::lang::{self, tr};
use crate::login;
use crate::setup;
use crate::gallery::{self, Shared};
use crate::themes::{self, Theme};
use crate::widgets::{self, Shown, Widget};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

const W: f32 = 1000.0;
const H: f32 = 640.0;
const SIDE: f32 = 200.0;
const X: f32 = SIDE + 16.0;
const CW: f32 = W - X - 16.0;
/// dock preview
const PREVIEW: (f32, f32, f32, f32) = (X, 16.0, CW, 190.0);
const TITLE: f32 = 214.0;
const TOP: f32 = 240.0;
const COL: f32 = (CW - 12.0) / 2.0;
const X2: f32 = X + COL + 12.0;
const ROWS: f32 = 382.0;
const LINE: f32 = 40.0;
const ROW: f32 = 44.0;
/// a row on the Elements tab
const PART: f32 = 39.0;
const VIEW: f32 = 7.0 * ROW;

const BG: u32 = 0xff17191e;
const SIDEBAR: u32 = 0xff1c1f25;
const CARD: u32 = 0xff1f2228;
const BORDER: u32 = 0xff30343d;
const FIELD: u32 = 0xff343842;
const HOT: u32 = 0xff424754;
const TEXT: u32 = 0xffebeef5;
const DIM: u32 = 0xffa4a9b6;
const RED: u32 = 0xffff7878;

type Get = fn(&Config) -> f32;
type Set = fn(&mut Config, f32);
/// (name, from, to, step, unit, read, write); the first two are in the left card, the rest in the right one
const SLIDERS: [(&str, f32, f32, f32, &str, Get, Set); 8] = [
    ("Krycie tła", 0.0, 100.0, 1.0, "%", |c| c.opacity as f32, |c, v| c.opacity = v as u32),
    ("Zaokrąglenie", 0.0, 100.0, 1.0, "px", |c| c.corner_radius, |c, v| c.corner_radius = v),
    ("Rozmiar ikon", 16.0, 128.0, 2.0, "px", |c| c.icon_size, |c, v| c.icon_size = v),
    ("Odstęp ikon", 0.0, 64.0, 1.0, "px", |c| c.spacing, |c, v| c.spacing = v),
    ("Margines", 0.0, 64.0, 1.0, "px", |c| c.padding, |c, v| c.padding = v),
    ("Od dołu ekranu", 0.0, 100.0, 1.0, "px", |c| c.edge_distance as f32, |c, v| c.edge_distance = v as i32),
    ("Powiększenie", 100.0, 200.0, 5.0, "%", |c| (c.magnification * 100.0).round(), |c, v| c.magnification = v / 100.0),
    ("Rozmiar tekstu", 80.0, 130.0, 5.0, "%", |c| c.style.text_size as f32, |c, v| c.style.text_size = v as u32),
];
const COLORS: [(&str, fn(&mut Config) -> &mut String, [&str; 6]); 6] = [
    ("Akcent", |c| &mut c.accent, ["#4ca0ff", "#a78bfa", "#f58fb8", "#7ccf8f", "#4fc4c4", "#dcb98a"]),
    ("Tło", |c| &mut c.background, ["#1e2026", "#000000", "#14213d", "#2d1b36", "#1d2b24", "#f2f3f5"]),
    ("Obwódka", |c| &mut c.border, ["#4a4e5a", "#000000", "#ffffff", "#4ca0ff", "#a78bfa", "#dcb98a"]),
    ("Tekst", |c| &mut c.text, ["#ebeef5", "#ffffff", "#14161a", "#ffd9a0", "#b8d8ff", "#c8f0d0"]),
    // the first one turns the color off
    ("Drugi kolor", |c| &mut c.style.background_2, ["", "#2d1b36", "#14213d", "#1d2b24", "#4c62e6", "#000000"]),
    ("Kolor znaku", |c| &mut c.style.mark_color, ["", "#ffffff", "#a78bfa", "#f58fb8", "#7ccf8f", "#dcb98a"]),
];
/// The "More options" page: choices next to each other
type Pills = (&'static str, fn(&mut Config) -> &mut String, &'static [(&'static str, &'static str)]);
const PILLS: [Pills; 4] = [
    ("Kierunek", |c| &mut c.style.gradient, &[("W dół", ""), ("W bok", "across")]),
    ("Ruch", |c| &mut c.style.speed, &[("Zwykły", ""), ("Wolny", "slow"), ("Szybki", "fast"), ("Brak", "off")]),
    ("Znak programu", |c| &mut c.style.mark, &[("Kreska", ""), ("Kropka", "dot"), ("Pasek", "bar"), ("Brak", "none")]),
    ("Data", |c| &mut c.style.date_format, &[("Krótka", ""), ("Pełna", "full"), ("Liczby", "numbers"), ("ISO", "iso")]),
];
const SWITCHES: [(&str, &str, fn(&mut Config) -> &mut bool); 6] = [
    ("Rozmycie za dockiem", "Widać je przy przezroczystym tle", |c| &mut c.style.blur),
    ("Cień", "Widać go, gdy dock ma odstęp od krawędzi", |c| &mut c.style.shadow),
    ("Kolory z tapety", "Zmieniają się razem z tapetą, Twoje zostają w pliku", |c| &mut c.extras.wallpaper_colors),
    ("Podskok ikony", "Gdy uruchamiasz program", |c| &mut c.style.bounce),
    ("Sekundy", "Zegar na docku odświeża się co sekundę", |c| &mut c.style.seconds),
    ("Zegar 12-godzinny", "Z dopiskiem AM albo PM", |c| &mut c.style.hours_12),
];
/// Rows of that page: a switch, pills or something else (None), in the left and the right card
enum Line {
    Switch(usize),
    Pills(usize),
    Color(usize),
    Slider(usize),
    Font,
    Image,
}
const LINES: [&[Line]; 2] = [
    &[Line::Color(4), Line::Pills(0), Line::Image, Line::Switch(0), Line::Switch(1), Line::Switch(2), Line::Pills(1), Line::Switch(3)],
    &[Line::Font, Line::Slider(7), Line::Switch(4), Line::Switch(5), Line::Pills(3), Line::Pills(2), Line::Color(5)],
];
/// Mouse actions of an icon: (name, which one)
const MOUSE: [(&str, fn(&mut Own) -> &mut String); 4] = [("Lewy przycisk", |o| &mut o.click), ("Środkowy przycisk", |o| &mut o.middle), ("Prawy przycisk", |o| &mut o.right), ("Kółko", |o| &mut o.wheel)];
/// a row of the widget editor
const EROW: f32 = 38.0;
/// Ready-made shapes; they leave colors and apps alone.
struct Style {
    name: &'static str,
    note: &'static str,
    /// icons, spacing, padding, rounding, magnification
    size: [f32; 5],
    bottom: i32,
    alpha: u32,
    /// top bar with a clock and widgets, wave of icons on the dock
    mac: bool,
}
const STYLES: [Style; 4] = [
    Style { name: "Wyspa", note: "Nad dolną krawędzią", size: [40.0, 12.0, 10.0, 18.0, 1.25], bottom: 8, alpha: 84, mac: false },
    Style { name: "Przy krawędzi", note: "Niski, bez odstępu", size: [32.0, 10.0, 6.0, 0.0, 1.0], bottom: 0, alpha: 96, mac: false },
    Style { name: "Szkło", note: "Duży i przezroczysty", size: [48.0, 14.0, 14.0, 28.0, 1.4], bottom: 14, alpha: 35, mac: false },
    Style { name: "macOS", note: "Pasek u góry, dock na dole", size: [48.0, 8.0, 8.0, 20.0, 1.5], bottom: 6, alpha: 55, mac: true },
];
fn styled(c: &Config, s: &Style) -> Config {
    let [icon_size, spacing, padding, corner_radius, magnification] = s.size;
    // the clock returns to the dock only when the top bar disappears
    let clock = !s.mac && (c.clock || c.top_bar);
    Config { icon_size, spacing, padding, corner_radius, magnification, edge_distance: s.bottom, opacity: s.alpha, top_bar: s.mac, widgets_on_top_bar: s.mac, wave: s.mac, clock, ..c.clone() }
}
const PLACES: [(&str, &str); 3] = [("Lewo", "left"), ("Środek", "center"), ("Prawo", "right")];
const FLAGS: [(&str, &str, fn(&mut Config) -> &mut bool); 10] = [
    ("Chowaj pasek Windows", "Wraca po zamknięciu docka", |c| &mut c.hide_taskbar),
    ("Zwijaj dock przy oknie na cały pulpit", "Wraca po najechaniu myszą na dół ekranu", |c| &mut c.auto_hide),
    ("Pokazuj otwarte programy", "Także te, które nie są przypięte", |c| &mut c.open_windows),
    ("Ikona Docko", "Otwiera ustawienia; prawy przycisk pokazuje menu", |c| &mut c.docko_icon),
    ("Ikona Windows", "Zablokuj, uśpij, zamknij, uruchom ponownie; prawy przycisk otwiera menu Start", |c| &mut c.windows_icon),
    ("Górny pasek", "Jak w macOS: nazwa programu, wyszukiwanie, szybkie ustawienia i zegar", |c| &mut c.top_bar),
    ("Widżety na górnym pasku", "Zamiast na docku; działa, gdy górny pasek jest włączony", |c| &mut c.widgets_on_top_bar),
    ("Fala ikon", "Pod kursorem rosną też sąsiednie ikony", |c| &mut c.wave),
    ("Zegar", "Godzina po prawej stronie docka", |c| &mut c.clock),
    ("Data", "Dzień tygodnia i data pod zegarem", |c| &mut c.date),
];
const TABS: [(&str, &str); 11] = [("Wygląd", "\u{E790}"), ("Elementy", "\u{E71D}"), ("Widżety", "\u{F246}"), ("Kalendarze", "\u{E787}"), ("Programy", "\u{ECAA}"), ("Szablony", "\u{E8B9}"), ("Dodatki", "\u{ECCD}"), ("Narzędzia", "\u{EC7A}"), ("Profile", "\u{E748}"), ("Automatyka", "\u{E945}"), ("Ustawienia", "\u{E713}")];
const T_LOOK: usize = 0;
const T_PARTS: usize = 1;
const T_WIDGETS: usize = 2;
const T_CAL: usize = 3;
const T_APPS: usize = 4;
const T_THEMES: usize = 5;
const T_EXTRA: usize = 6;
const T_TOOLS: usize = 7;
const T_PROFILES: usize = 8;
const T_AUTO: usize = 9;
/// welcome screen; it is not in the list of tabs
const T_HELLO: usize = TABS.len();
const CHECKED: u32 = WM_APP + 1;
/// Patch notes
const T_NEWS: usize = T_HELLO + 1;
/// Suggesting an idea on GitHub
const T_IDEA: usize = T_NEWS + 1;
/// Styles from others, opened from the Themes tab
const T_GALLERY: usize = T_IDEA + 1;
/// More options of the look, opened from the Look tab
const T_STYLE: usize = T_GALLERY + 1;
/// One icon: its name, picture and mouse actions; opened from the Apps tab or the icon's menu
const T_ICON: usize = T_STYLE + 1;
/// the gallery finished loading
const LOADED: u32 = WM_APP + 2;
/// a style tile; two rows of three fit on the tab
const TILE: (f32, f32) = ((CW - 24.0) / 3.0, 188.0);
const TILES: usize = 6;
const NEWS: f32 = 26.0;
const NEWS_ROWS: usize = 14;
/// height of the field with the idea's description
const IDEA_H: f32 = 206.0;
/// The Tools tab: (icon, name, description); the first KEYS have a hotkey
const TOOLS: [(&str, &str, &str); 7] = [
    ("\u{E721}", "Szukajka programów", "Wpisz początek nazwy i naciśnij Enter"),
    ("\u{EF3C}", "Próbnik kolorów", "Kliknij punkt na ekranie, a kod koloru trafi do schowka"),
    ("\u{E8D2}", "Tekst z ekranu", "Zaznacz fragment, a tekst trafi do schowka. Czyta go Windows, bez internetu"),
    ("\u{E718}", "Okno zawsze na wierzchu", "Przypina aktywne okno, a drugi raz odpina"),
    ("\u{E77F}", "Historia schowka", "Ostatnio skopiowane teksty i obrazy. Tylko w pamięci, bez haseł z menedżerów"),
    ("\u{EC32}", "Nie usypiaj", "Komputer nie zasypia, a ekran nie gaśnie, dopóki to włączone"),
    ("\u{F0E2}", "Strefy okien", "Przeciągnij okno z klawiszem Shift, a wskoczy w wybraną część ekranu"),
];
const TOOL: f32 = 46.0;
/// The Automation tab: six switches on the left, two on the right
const AUTO: [(&str, &str, fn(&mut Extras) -> &mut bool); 7] = [
    ("Jasny i ciemny motyw", "Kolory docka zmieniają się razem z Windows", |e| &mut e.follow_windows_theme),
    ("Liczniki na ikonach", "Liczba z tytułu okna albo kropka, gdy program woła", |e| &mut e.badges),
    ("Minutnik", "Ikona na docku; kółko myszy zmienia minuty", |e| &mut e.timer),
    ("Układ okien", "Ikona otwiera i rozstawia zapamiętane programy", |e| &mut e.window_layout),
    ("Układ okien razem z profilem", "Zmiana profilu rozstawia jego okna", |e| &mut e.layout_with_profile),
    ("Profil w czasie gry", "Gry ze Steam, Epic, Xbox, GOG i pełnoekranowe", |e| &mut e.auto_games),
    ("Profil o wybranej porze", "Na przykład praca od 8:00 do 16:00", |e| &mut e.auto_hours),
];
/// (row in the right card, name) of the choice lists; the first one is in the left card
const CHOICES: [(f32, &str); 3] = [(5.0, "Dodatkowy monitor"), (1.0, "Włącz profil"), (3.0, "Włącz profil")];
/// quick choices on the welcome screen
const HELLO: [&str; 4] = ["Bez paska Windows", "Historia schowka", "Motyw jak w Windows", "Start z Windows"];
/// what else search shows
const FINDS: [&str; 3] = ["Obliczenia", "Pliki", "Polecenia"];
/// The Extras tab: seven switches in the left card, the rest in the right one. None = start with Windows, stored in the system.
type Switch = Option<fn(&mut Extras) -> &mut bool>;
const EXTRAS: [(&str, &str, Switch); 13] = [
    ("Uruchamiaj razem z Windows", "Docko startuje po zalogowaniu", None),
    ("Podgląd okien", "Miniatury po najechaniu na ikonę", Some(|e| &mut e.window_previews)),
    ("Przeciąganie ikon", "Zmienia kolejność i przypina programy", Some(|e| &mut e.drag_and_drop)),
    ("Lista plików folderu", "Klik w folder na docku rozwija pliki", Some(|e| &mut e.folder_list)),
    ("Skrót Ctrl+Alt+D", "Wysuwa zwinięty dock", Some(|e| &mut e.hotkey)),
    ("Przypomnienia", "Przed wydarzeniem z podpiętych kalendarzy", Some(|e| &mut e.reminders)),
    ("Dock na każdym monitorze", "Każdy dodatkowy zajmuje osobno pamięć", Some(|e| &mut e.second_monitor)),
    ("Ikony obok zegara", "Przycisk pokazuje na chwilę pasek Windows", Some(|e| &mut e.tray_button)),
    ("Kosz", "Prawy przycisk myszy opróżnia", Some(|e| &mut e.recycle_bin)),
    ("Muzyka", "Tytuł, pauza i następny utwór", Some(|e| &mut e.music)),
    ("Głośność", "Kółko zmienia, klik wycisza", Some(|e| &mut e.volume)),
    ("Najbliższe wydarzenie", "Z podpiętych kalendarzy", Some(|e| &mut e.event)),
    ("Pogoda", "Wpisane miasto trafia do Open-Meteo.com", Some(|e| &mut e.weather)),
];
const EDGES: [(&str, &str); 3] = [("Dół", "bottom"), ("Lewa", "left"), ("Prawa", "right")];
/// A kind of calendar: what to enter and where to find it
struct Source {
    kind: Kind,
    name: &'static str,
    /// fields after the name
    fields: &'static [&'static str],
    help: [&'static str; 3],
    page: &'static str,
}
/// place of the holidays in SOURCES
const HOLIDAYS: usize = 6;
const SOURCES: [Source; 7] = [
    Source { kind: Kind::Icloud, name: "iCloud", fields: &["Apple ID", "Hasło"], page: "https://account.apple.com/account/manage", help: ["Potrzebne jest hasło do aplikacji, nie zwykłe hasło Apple ID.", "Na stronie Apple: Logowanie i ochrona, potem", "Hasła do aplikacji."] },
    Source { kind: Kind::Google, name: "Google", fields: &["Link"], page: "https://calendar.google.com/calendar/u/0/r/settings", help: ["W ustawieniach Kalendarza Google wybierz swój kalendarz,", "potem Integrowanie kalendarza i skopiuj", "Tajny adres w formacie iCal."] },
    Source { kind: Kind::Outlook, name: "Outlook", fields: &["Link"], page: "https://outlook.live.com/calendar/0/options/calendar/SharedCalendars", help: ["W ustawieniach Outlooka: Kalendarz, Udostępnione kalendarze,", "Opublikuj kalendarz. Skopiuj link ICS.", "Każdy, kto zna ten link, widzi kalendarz."] },
    Source { kind: Kind::Caldav, name: "Nextcloud", fields: &["Serwer", "Login", "Hasło"], page: "", help: ["Dowolny serwer CalDAV: Nextcloud, Fastmail, Synology i inne.", "Najlepiej utwórz na nim osobne hasło do aplikacji.", ""] },
    Source { kind: Kind::Link, name: "Inny link", fields: &["Link"], page: "", help: ["Link do pliku .ics, zaczyna się od https:// albo webcal://", "Na przykład plan zajęć, mecze albo święta.", ""] },
    Source { kind: Kind::File, name: "Plik", fields: &[], page: "", help: ["Kalendarz .ics: zostaje na swoim miejscu, a Docko", "odczytuje go od nowa co 5 minut, tylko do podglądu.", "Zapisane logowanie iCloud .xml: podpina całe konto."] },
    Source { kind: Kind::Holidays, name: "Święta", fields: &[], page: "", help: ["Święta w Polsce. Działają bez internetu.", "Usuniesz je na liście obok, jak każdy kalendarz.", ""] },
];
/// fields of the widget editor
const FIELDS: [(&str, i32); 5] = [("Nazwa", 40), ("Tekst", 80), ("Podpis", 80), ("Dalej", 240), ("Odnośnik", 300)];
const LANGS: [(&str, &str); 2] = [("English", "en"), ("Polski", "pl")];
const ACTIONS: [(&str, &str, &str, Act); 5] = [
    ("Aktualizacje", "Raz dziennie sprawdza i pyta przed instalacją", "", Act::Daily),
    ("Kopia ustawień", "Wygląd, programy, widżety i profile w jednym pliku, bez kalendarzy", "Wczytaj", Act::Restore),
    ("Domyślny wygląd", "Przywraca kolory, rozmiary i elementy. Programy i widżety zostają", "Przywróć", Act::Reset),
    ("Pliki użytkownika", "Folder z ustawieniami, widżetami i szablonami albo sam dock.toml do edycji", "Otwórz plik", Act::File),
    ("Wyłącz Docko", "Pasek Windows wróci na miejsce", "Zakończ", Act::Quit),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Tab(usize),
    Style(usize),
    Slider(usize),
    Swatch(usize, usize),
    Color(usize),
    Place(usize),
    Flag(usize),
    Up(usize),
    Down(usize),
    Remove(usize),
    Pin(usize),
    Add,
    Reset,
    File,
    Quit,
    WidgetAdd(usize),
    WidgetEdit(usize),
    WidgetDelete(usize),
    /// 0 = dock, 1 = desktop
    Where(usize),
    Smaller(usize),
    Bigger(usize),
    WidgetNew,
    WidgetFolder,
    Glyph(usize),
    Var(usize),
    Bar(usize),
    Save,
    Cancel,
    ThemeSave,
    ThemeApply(usize),
    ThemeShare(usize),
    ThemeDelete(usize),
    ThemeShareAll,
    ThemeImport,
    Gallery,
    GalleryApply(usize),
    GalleryKeep(usize),
    GalleryAgain,
    /// undo the style
    Undo,
    Backup,
    DataFolder,
    Restore,
    CalKind(usize),
    /// the switch of the holidays
    CalSwitch,
    CalConnect,
    CalPage,
    CalColor(usize),
    CalRemove(usize),
    CalSync,
    CalShow,
    Extra(usize),
    City,
    Side(usize),
    Lang(usize),
    Tool(usize),
    /// tool hotkey
    Key(usize),
    /// zone layout
    Layout(usize),
    Find(usize),
    ProfileSave,
    ProfileUse(usize),
    ProfileDelete(usize),
    AddFolder,
    /// an app selected for a group
    Choose(usize),
    Group,
    Auto(usize),
    /// the next option from a list
    Choice(usize),
    /// 0, 1 = start earlier, later; 2, 3 = end
    Time(usize),
    Daily,
    News,
    /// version and update status at the bottom of the menu
    Version,
    Site,
    Idea,
    IdeaSend,
    Hello(usize),
    Offer(usize),
    Done,
    /// another page of the same tab
    Page(usize),
    Switch(usize),
    Pill(usize, usize),
    Font,
    FontOff,
    Image,
    ImageOff,
    /// changes one icon
    Own(usize),
    /// what else can be added to the dock
    Other,
    IconPick,
    IconOff,
    Mouse(usize),
    RunFile,
    RunFolder,
    OwnSave,
    OwnCancel,
    OtherLang,
    DockNew,
    DockEdge(usize, usize),
    DockRemove(usize),
    Chart(usize),
    Thinner,
    Wider,
    Tint(usize),
}

/// Editor: a new widget or a change to an existing one (id)
struct Edit {
    id: Option<String>,
    icon: String,
    bar: String,
    size: u32,
    color: String,
    chart: String,
}

#[derive(Clone, Copy)]
struct Control {
    act: Act,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

struct Panel {
    hwnd: HWND,
    cfg: Config,
    tab: usize,
    scale: f32,
    canvas: Canvas,
    /// wallpaper cropped for the preview
    wall: Canvas,
    /// which drawing of the dock is in the preview
    seen: Option<u32>,
    /// the tool waiting for a new hotkey
    capture: Option<usize>,
    controls: Vec<Control>,
    hot: Option<Act>,
    /// the element chosen with the keyboard
    focus: Option<Act>,
    drag: Option<usize>,
    /// scroll position of the lists: pinned, open
    scroll: [f32; 2],
    news: Vec<(bool, String)>,
    /// update status and whether a new version is waiting
    state: (String, bool),
    /// everything on the dock, from the left
    order: Vec<String>,
    /// the icon being changed and whether it is a new button
    own: Option<(Own, bool)>,
    /// open apps that can be pinned
    open: Vec<String>,
    icons: HashMap<String, Option<Image>>,
    names: HashMap<String, String>,
    note: String,
    /// the message is about success, not an error
    good: bool,
    widgets: Vec<(String, Widget)>,
    themes: Vec<(PathBuf, Theme)>,
    gallery: Vec<Shared>,
    /// the gallery is loading
    loading: bool,
    profiles: Vec<String>,
    /// selected pinned apps
    picked: Vec<String>,
    /// apps suggested on the welcome screen
    offer: Vec<String>,
    edit: Option<Edit>,
    /// the Widgets tab shows the desktop instead of the dock
    on_desk: bool,
    /// the kind chosen on the Calendars tab (index in SOURCES)
    source: usize,
    /// holidays with the days that are not free from work
    all_days: bool,
    autostart: bool,
    /// the calendar state that is drawn
    cal_seen: u32,
    /// system text fields of the current view
    fields: Vec<HWND>,
    /// the field that receives inserted data
    last_field: usize,
    font: HFONT,
}

thread_local!(static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) });

fn with<R>(f: impl FnOnce(&mut Panel) -> R) -> Option<R> {
    PANEL.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.as_mut().map(f)))
}

impl Panel {
    fn layout(&mut self) {
        let mut v = vec![];
        let mut add = |act, x, y, w, h| v.push(Control { act, x, y, w, h });
        for i in 0..if self.tab == T_HELLO { 0 } else { TABS.len() } {
            add(Act::Tab(i), 12.0, 60.0 + i as f32 * 38.0, SIDE - 24.0, 36.0);
        }
        if self.tab != T_HELLO {
            add(Act::Version, 12.0, 484.0, SIDE - 24.0, 42.0);
            for (i, a) in [Act::News, Act::Idea, Act::Site].into_iter().enumerate() {
                add(a, 12.0, 529.0 + i as f32 * 34.0, SIDE - 24.0, 32.0);
            }
        }
        match self.tab {
            T_LOOK => {
                let w = (CW - 36.0) / 4.0;
                for i in 0..4 {
                    add(Act::Style(i), X + i as f32 * (w + 12.0), TOP, w, 108.0);
                }
                for i in 0..4 {
                    let y = ROWS + i as f32 * LINE;
                    for j in 0..6 {
                        add(Act::Swatch(i, j), X + COL - 224.0 + j as f32 * 30.0, y + 6.0, 28.0, 28.0);
                    }
                    add(Act::Color(i), X + COL - 224.0 + 180.0, y + 6.0, 28.0, 28.0);
                }
                for i in 0..2 {
                    add(Act::Slider(i), X + 130.0, ROWS + (4 + i) as f32 * LINE, COL - 200.0, LINE);
                }
                for i in 0..3 {
                    add(Act::Place(i), X2 + COL - 236.0 + i as f32 * 76.0, ROWS + 5.0, 72.0, 30.0);
                }
                for i in 2..7 {
                    add(Act::Slider(i), X2 + 130.0, ROWS + (i - 1) as f32 * LINE, COL - 200.0, LINE);
                }
            }
            T_PARTS => (0..FLAGS.len()).for_each(|i| add(Act::Flag(i), X, TOP + i as f32 * PART, CW, PART)),
            T_WIDGETS if self.edit.is_some() => {
                for i in 0..5 {
                    add(Act::Bar(i), X + 84.0 + i as f32 * 57.0, TOP + 5.0 * EROW + 5.0, 54.0, 28.0);
                    add(Act::Chart(i), X2 + COL - 296.0 + i as f32 * 58.0, TOP + 240.0, 56.0, 26.0);
                }
                for i in 0..widgets::VARS.len() {
                    add(Act::Var(i), X + (i % 6) as f32 * 63.5, TOP + 256.0 + (i / 6) as f32 * 33.0, 60.5, 28.0);
                }
                add(Act::Thinner, X2 + COL - 124.0, TOP + 274.0, 32.0, 26.0);
                add(Act::Wider, X2 + COL - 42.0, TOP + 274.0, 32.0, 26.0);
                for i in 0..7 {
                    add(Act::Tint(i), X2 + COL - 220.0 + i as f32 * 30.0, TOP + 307.0, 28.0, 28.0);
                }
                for i in 0..widgets::ICONS.len() {
                    add(Act::Glyph(i), X2 + 8.0 + (i % 8) as f32 * 46.0, TOP + 134.0 + (i / 8) as f32 * 46.0, 40.0, 40.0);
                }
                add(Act::Save, X, TOP + VIEW + 26.0, 183.0, 38.0);
                add(Act::Cancel, X + 195.0, TOP + VIEW + 26.0, 183.0, 38.0);
            }
            T_WIDGETS => {
                let free = self.free_widgets();
                let used = self.used();
                let n = [used.len(), free.len()];
                for i in 0..2 {
                    add(Act::Where(i), X + COL - 206.0 + i as f32 * 104.0, TITLE - 3.0, 102.0, 26.0);
                }
                for k in 0..2 {
                    self.scroll[k] = self.scroll[k].clamp(0.0, (n[k] as f32 * ROW - VIEW).max(0.0));
                }
                for (i, id) in used.iter().enumerate() {
                    if let Some(y) = row_y(i, self.scroll[0]) {
                        if let Some(j) = self.widgets.iter().position(|(w, _)| w == id).filter(|_| !id.starts_with('@')) {
                            add(Act::WidgetEdit(j), X + COL - 146.0, y + 6.0, 32.0, 32.0);
                        }
                        if self.on_desk {
                            add(Act::Smaller(i), X + COL - 112.0, y + 6.0, 32.0, 32.0);
                            add(Act::Bigger(i), X + COL - 78.0, y + 6.0, 32.0, 32.0);
                        }
                        if i > 0 && !self.on_desk {
                            add(Act::Up(i), X + COL - 112.0, y + 6.0, 32.0, 32.0);
                        }
                        if i + 1 < n[0] && !self.on_desk {
                            add(Act::Down(i), X + COL - 78.0, y + 6.0, 32.0, 32.0);
                        }
                        add(Act::Remove(i), X + COL - 44.0, y + 6.0, 32.0, 32.0);
                    }
                }
                for (i, j) in free.into_iter().enumerate() {
                    if let Some(y) = row_y(i, self.scroll[1]) {
                        if !self.widgets[j].0.starts_with('@') {
                            add(Act::WidgetEdit(j), X2 + COL - 158.0, y + 6.0, 32.0, 32.0);
                            add(Act::WidgetDelete(j), X2 + COL - 124.0, y + 6.0, 32.0, 32.0);
                        }
                        add(Act::WidgetAdd(j), X2 + COL - 86.0, y + 7.0, 74.0, 30.0);
                    }
                }
                add(Act::WidgetNew, X, TOP + VIEW + 14.0, COL, 38.0);
                add(Act::WidgetFolder, X2, TOP + VIEW + 14.0, COL, 38.0);
            }
            T_EXTRA => {
                for i in 0..EXTRAS.len() {
                    add(Act::Extra(i), if i < 7 { X } else { X2 }, TOP + (i % 7) as f32 * ROW, COL, ROW);
                }
                add(Act::City, X2 + COL - 86.0, TOP + 6.0 * ROW + 7.0, 74.0, 30.0);
                for i in 0..3 {
                    add(Act::Side(i), X + COL - 236.0 + i as f32 * 76.0, TOP + VIEW + 20.0, 72.0, 30.0);
                }
            }
            T_TOOLS => {
                // the hotkey goes before the row, because it lies on top of it
                for i in 0..TOOLS.len() {
                    if i < config::KEYS {
                        add(Act::Key(i), X + CW - 222.0, TOP + i as f32 * TOOL + 9.0, 146.0, 30.0);
                    } else if i == 6 {
                        for j in 0..zones::LAYOUTS.len() {
                            add(Act::Layout(j), X + CW - 296.0 + j as f32 * 44.0, TOP + i as f32 * TOOL + 9.0, 42.0, 30.0);
                        }
                    }
                    add(Act::Tool(i), X, TOP + i as f32 * TOOL, CW, TOOL);
                }
                for i in 0..FINDS.len() {
                    add(Act::Find(i), X + 190.0 + i as f32 * 122.0, TOP + 7.0 * TOOL + 9.0, 116.0, 30.0);
                }
            }
            T_CAL => {
                let step = (COL + 6.0) / 4.0;
                for i in 0..SOURCES.len() {
                    add(Act::CalKind(i), X + (i % 4) as f32 * step, TOP + (i / 4) as f32 * 36.0, step - 6.0, 30.0);
                }
                if self.source == HOLIDAYS {
                    // under the name of the calendar
                    add(Act::CalSwitch, X, TOP + 76.0 + ROW, COL, ROW);
                }
                let page = !SOURCES[self.source].page.is_empty();
                add(Act::CalConnect, X, TOP + VIEW + 14.0, if page { 183.0 } else { COL }, 38.0);
                if page {
                    add(Act::CalPage, X + 195.0, TOP + VIEW + 14.0, 183.0, 38.0);
                }
                let n = events::overview().len();
                self.scroll[1] = self.scroll[1].clamp(0.0, (n as f32 * ROW - VIEW).max(0.0));
                for i in 0..n {
                    if let Some(y) = row_y(i, self.scroll[1]) {
                        add(Act::CalColor(i), X2 + 8.0, y + 6.0, 32.0, 32.0);
                        add(Act::CalRemove(i), X2 + COL - 44.0, y + 6.0, 32.0, 32.0);
                    }
                }
                let shown = self.cfg.desktop.iter().any(|d| d.widget == "@calendar");
                add(if shown { Act::CalSync } else { Act::CalShow }, X2, TOP + VIEW + 14.0, COL, 38.0);
            }
            T_STYLE => {
                for (k, x) in [(0, X), (1, X2)] {
                    for (i, l) in LINES[k].iter().enumerate() {
                        let y = TOP + i as f32 * ROW;
                        match l {
                            Line::Switch(n) => add(Act::Switch(*n), x, y, COL, ROW),
                            Line::Slider(n) => add(Act::Slider(*n), x + 130.0, y, COL - 200.0, ROW),
                            Line::Pills(n) => {
                                let len = PILLS[*n].2.len();
                                for j in 0..len {
                                    add(Act::Pill(*n, j), x + COL - 10.0 - (len - j) as f32 * 62.0, y + 8.0, 60.0, 28.0);
                                }
                            }
                            Line::Color(n) => {
                                for j in 0..6 {
                                    add(Act::Swatch(*n, j), x + COL - 224.0 + j as f32 * 30.0, y + 8.0, 28.0, 28.0);
                                }
                                add(Act::Color(*n), x + COL - 44.0, y + 8.0, 28.0, 28.0);
                            }
                            Line::Font => {
                                let own = !self.cfg.style.font.is_empty();
                                if own {
                                    add(Act::FontOff, x + COL - 44.0, y + 6.0, 32.0, 32.0);
                                }
                                add(Act::Font, x + COL - if own { 232.0 } else { 196.0 }, y + 7.0, 184.0, 30.0);
                            }
                            Line::Image => {
                                let own = !self.cfg.background_image.is_empty();
                                if own {
                                    add(Act::ImageOff, x + COL - 44.0, y + 6.0, 32.0, 32.0);
                                }
                                add(Act::Image, x + COL - if own { 232.0 } else { 196.0 }, y + 7.0, 184.0, 30.0);
                            }
                        }
                    }
                }
                add(Act::Page(T_LOOK), X2, TOP + 7.0 * ROW + 6.0, COL, 38.0);
            }
            T_ICON => {
                let Some((o, _)) = &self.own else { return self.controls = v };
                let button = o.item.starts_with(apps::BUTTON);
                if is_icon(&o.item) {
                    add(Act::IconPick, X + 84.0, TOP + ROW + 7.0, 150.0, 30.0);
                    if !o.icon.is_empty() {
                        add(Act::IconOff, X + 242.0, TOP + ROW + 7.0, 124.0, 30.0);
                    }
                }
                if button {
                    add(Act::RunFile, X, TOP + 270.0, 183.0, 32.0);
                    add(Act::RunFolder, X + 195.0, TOP + 270.0, 183.0, 32.0);
                }
                for i in 0..MOUSE.len() {
                    add(Act::Mouse(i), X2 + COL - 216.0, TOP + i as f32 * ROW + 7.0, 204.0, 30.0);
                }
                add(Act::OwnSave, X, TOP + VIEW + 26.0, 183.0, 38.0);
                add(Act::OwnCancel, X + 195.0, TOP + VIEW + 26.0, 183.0, 38.0);
            }
            T_PROFILES => {
                add(Act::ProfileSave, X + COL - 98.0, TOP + 12.0, 86.0, 32.0);
                let docks = self.cfg.extras.docks.len();
                if docks < 3 {
                    add(Act::DockNew, X + COL - 126.0, TOP + 205.0, 126.0, 26.0);
                }
                for i in 0..docks {
                    let y = TOP + 238.0 + i as f32 * LINE;
                    for j in 0..3 {
                        add(Act::DockEdge(i, j), X + COL - 214.0 + j as f32 * 57.0, y + 6.0, 54.0, 28.0);
                    }
                    add(Act::DockRemove(i), X + COL - 40.0, y + 4.0, 32.0, 32.0);
                }
                let n = self.profiles.len();
                self.scroll[1] = self.scroll[1].clamp(0.0, (n as f32 * ROW - VIEW).max(0.0));
                for i in 0..n {
                    // the current one can't be deleted, so a dock layout is never lost
                    if let Some(y) = row_y(i, self.scroll[1]).filter(|_| self.profiles[i] != self.cfg.profile) {
                        add(Act::ProfileUse(i), X2 + COL - 134.0, y + 7.0, 82.0, 30.0);
                        add(Act::ProfileDelete(i), X2 + COL - 44.0, y + 6.0, 32.0, 32.0);
                    }
                }
            }
            T_THEMES => {
                add(Act::ThemeSave, X + COL - 98.0, TOP + 12.0, 86.0, 32.0);
                add(Act::Gallery, X, TOP + VIEW - 78.0, COL, 38.0);
                add(Act::ThemeImport, X, TOP + VIEW - 32.0, COL, 38.0);
                add(Act::ThemeShareAll, X, TOP + VIEW + 14.0, COL, 38.0);
                let n = self.themes.len();
                self.scroll[1] = self.scroll[1].clamp(0.0, (n as f32 * ROW - VIEW).max(0.0));
                for i in 0..n {
                    if let Some(y) = row_y(i, self.scroll[1]) {
                        add(Act::ThemeApply(i), X2 + COL - 164.0, y + 7.0, 78.0, 30.0);
                        add(Act::ThemeShare(i), X2 + COL - 80.0, y + 6.0, 32.0, 32.0);
                        add(Act::ThemeDelete(i), X2 + COL - 44.0, y + 6.0, 32.0, 32.0);
                    }
                }
            }
            T_APPS => {
                let n = [self.order.len(), self.open.len()];
                for k in 0..2 {
                    self.scroll[k] = self.scroll[k].clamp(0.0, (n[k] as f32 * ROW - VIEW).max(0.0));
                }
                for i in 0..n[0] {
                    if let Some(y) = row_y(i, self.scroll[0]) {
                        if ![apps::LINE, apps::SPACE, apps::OPEN].iter().any(|k| self.order[i].starts_with(k)) {
                            add(Act::Own(i), X + COL - 146.0, y + 6.0, 32.0, 32.0);
                        }
                        if i > 0 {
                            add(Act::Up(i), X + COL - 112.0, y + 6.0, 32.0, 32.0);
                        }
                        if i + 1 < n[0] {
                            add(Act::Down(i), X + COL - 78.0, y + 6.0, 32.0, 32.0);
                        }
                        add(Act::Remove(i), X + COL - 44.0, y + 6.0, 32.0, 32.0);
                    }
                }
                add(Act::Add, X, TOP + VIEW + 14.0, 183.0, 38.0);
                add(Act::Other, X + 195.0, TOP + VIEW + 14.0, 183.0, 38.0);
                add(Act::Group, X2 + COL - 130.0, TOP + VIEW + 17.0, 130.0, 32.0);
                for i in 0..n[0] {
                    if let Some(y) = row_y(i, self.scroll[0]).filter(|_| groupable(&self.order[i])) {
                        add(Act::Choose(i), X, y, COL - 150.0, ROW);
                    }
                }
                for i in 0..n[1] {
                    if let Some(y) = row_y(i, self.scroll[1]) {
                        add(Act::Pin(i), X2 + COL - 98.0, y + 7.0, 86.0, 30.0);
                    }
                }
            }
            T_AUTO => {
                for i in 0..AUTO.len() {
                    let (x, row) = if i < 5 { (X, i as f32) } else { (X2, (i - 5) as f32 * 2.0) };
                    add(Act::Auto(i), x, TOP + row * ROW, COL, ROW);
                }
                for (i, (row, _)) in CHOICES.iter().enumerate() {
                    add(Act::Choice(i), if i == 0 { X } else { X2 } + COL - 184.0, TOP + row * ROW + 7.0, 172.0, 30.0);
                }
                for i in 0..4 {
                    add(Act::Time(i), X2 + COL - [254.0, 174.0, 122.0, 42.0][i], TOP + 4.0 * ROW + 7.0, 30.0, 30.0);
                }
            }
            T_GALLERY => {
                let undo = themes::can_undo(&self.cfg.profile);
                add(Act::GalleryAgain, X + CW - if undo { 262.0 } else { 126.0 }, TITLE - 3.0, 126.0, 26.0);
                let hidden = self.gallery.len().saturating_sub(TILES).div_ceil(3);
                self.scroll[0] = self.scroll[0].clamp(0.0, hidden as f32 * ROW);
                let first = (self.scroll[0] / ROW) as usize * 3;
                for i in first..self.gallery.len().min(first + TILES) {
                    let (x, y) = tile(i - first);
                    add(Act::GalleryApply(i), x + 10.0, y + TILE.1 - 40.0, TILE.0 - 58.0, 30.0);
                    add(Act::GalleryKeep(i), x + TILE.0 - 42.0, y + TILE.1 - 41.0, 32.0, 32.0);
                }
            }
            T_IDEA => add(Act::IdeaSend, X + CW - 214.0, TOP + 330.0, 200.0, 38.0),
            T_NEWS => {
                let n = self.news.len().saturating_sub(NEWS_ROWS);
                self.scroll[0] = self.scroll[0].clamp(0.0, n as f32 * ROW);
            }
            T_HELLO => {
                for i in 0..LANGS.len() {
                    add(Act::Lang(i), X + CW - 180.0 + i as f32 * 92.0, TITLE - 5.0, 88.0, 28.0);
                }
                let w = (CW - 36.0) / 4.0;
                for i in 0..4 {
                    add(Act::Style(i), X + i as f32 * (w + 12.0), TOP, w, 108.0);
                    add(Act::Hello(i), X + i as f32 * (w + 12.0), 554.0, w, 30.0);
                }
                let w = (CW - 24.0) / 3.0;
                for i in 0..self.offer.len() {
                    add(Act::Offer(i), X + (i % 3) as f32 * (w + 12.0), 382.0 + (i / 3) as f32 * 40.0, w, 34.0);
                }
                add(Act::Done, X + CW - 183.0, 593.0, 183.0, 38.0);
            }
            _ => {
                for i in 0..LANGS.len() {
                    add(Act::Lang(i), X + CW - 298.0 + i as f32 * 92.0, TOP + 14.0, 88.0, 30.0);
                }
                add(Act::OtherLang, X + CW - 114.0, TOP + 14.0, 100.0, 30.0);
                for (i, a) in ACTIONS.iter().enumerate() {
                    let y = TOP + (i + 1) as f32 * 58.0;
                    if a.3 == Act::Daily {
                        add(a.3, X + CW - 56.0, y + 17.5, 42.0, 23.0);
                    } else {
                        if a.3 == Act::Restore {
                            add(Act::Backup, X + CW - 226.0, y + 13.0, 102.0, 32.0);
                        }
                        if a.3 == Act::File {
                            add(Act::DataFolder, X + CW - 226.0, y + 13.0, 102.0, 32.0);
                        }
                        add(a.3, X + CW - 116.0, y + 13.0, 102.0, 32.0);
                    }
                }
            }
        }
        if self.tab == T_LOOK {
            add(Act::Page(T_STYLE), X + CW - if themes::can_undo(&self.cfg.profile) { 262.0 } else { 126.0 }, TITLE - 3.0, 126.0, 26.0);
        }
        if [T_LOOK, T_THEMES, T_GALLERY].contains(&self.tab) && themes::can_undo(&self.cfg.profile) {
            add(Act::Undo, X + CW - 126.0, TITLE - 3.0, 126.0, 26.0);
        }
        self.controls = v;
    }

    /// widgets that are not on the dock (indexes in self.widgets)
    fn free_widgets(&self) -> Vec<usize> {
        let used = self.used();
        // built-in ones, e.g. the calendar, only fit on the desktop
        (0..self.widgets.len()).filter(|i| !used.contains(&self.widgets[*i].0) && (self.on_desk || !self.widgets[*i].0.starts_with('@'))).collect()
    }

    fn used(&self) -> Vec<String> {
        if self.on_desk { self.cfg.desktop.iter().map(|d| d.widget.clone()).collect() } else { self.cfg.widgets.clone() }
    }

    fn load_catalog(&mut self) {
        self.widgets = desktop::builtin().into_iter().chain(widgets::all()).collect();
    }

    fn put(&mut self, id: String) {
        if self.on_desk {
            let (x, y) = desktop::place(&self.cfg, self.scale);
            self.cfg.desktop.push(Desk { widget: id, x, y, scale: 1.0 });
        } else {
            self.cfg.widgets.push(id);
        }
    }

    /// Loads the data a tab needs and sets up its fields.
    fn enter(&mut self) {
        match self.tab {
            T_APPS => self.list(),
            T_WIDGETS => self.load_catalog(),
            T_THEMES => self.themes = themes::list(),
            T_GALLERY => {
                self.gallery = gallery::read().unwrap_or_default().style;
                self.scroll[0] = 0.0;
                self.load_gallery(false);
            }
            T_PROFILES | T_AUTO => self.profiles = profiles::list(),
            T_NEWS => {
                self.news = crate::news::rows();
                self.scroll[0] = 0.0;
            }
            _ => {}
        }
        self.state = crate::update::state();
        self.picked.clear();
        if self.tab == T_APPS {
            self.set_fields(&[((X2 + 12.0, TOP + VIEW + 23.0, COL - 166.0), 30, "")]);
        } else if self.tab == T_THEMES || self.tab == T_PROFILES {
            self.set_fields(&[((X + 14.0, TOP + 19.0, COL - 124.0), 40, "")]);
        } else if self.tab == T_EXTRA {
            let city = self.cfg.extras.city.clone();
            self.set_fields(&[((X2 + 78.0, TOP + 6.0 * ROW + 13.0, COL - 180.0), 60, &city)]);
        } else if self.tab == T_IDEA {
            self.set_fields(&[((X + 24.0, TOP + 40.0, CW - 48.0), 100, ""), ((X + 24.0, TOP + 108.0, CW - 48.0), 1500, "")]);
        } else if let (T_ICON, Some((o, _))) = (self.tab, &self.own) {
            let (name, run, button) = (if o.name.is_empty() { apps::name(&o.item) } else { o.name.clone() }, o.run.join("\r\n"), o.item.starts_with(apps::BUTTON));
            let name = ((X + 92.0, TOP + 13.0, COL - 112.0), 60, name.as_str());
            if button {
                self.set_fields(&[name, ((X + 8.0, TOP + 126.0, COL - 16.0), 4000, &run)]);
            } else if is_icon(&o.item) {
                self.set_fields(&[name]);
            } else {
                self.set_fields(&[]);
            }
        } else if self.tab == T_CAL {
            self.calendar_fields("");
        } else {
            self.set_fields(&[]);
        }
    }

    fn set_fields(&mut self, v: &[((f32, f32, f32), i32, &str)]) {
        let s = self.scale;
        unsafe {
            for f in self.fields.drain(..) {
                let _ = DestroyWindow(f);
            }
            for ((x, y, w), limit, text) in v {
                // the idea's description has many lines
                let tall = [T_IDEA, T_ICON].contains(&self.tab) && self.fields.len() == 1;
                let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(if tall { ES_MULTILINE | ES_WANTRETURN | ES_AUTOVSCROLL } else { ES_AUTOHSCROLL } as u32);
                let h = if !tall { 20.0 } else if self.tab == T_ICON { 130.0 } else { IDEA_H - 16.0 };
                let Ok(f) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), &HSTRING::from(*text), style, (x * s) as i32, (y * s) as i32, (w * s) as i32, (h * s) as i32, Some(self.hwnd), None, None, None) else { continue };
                SendMessageW(f, WM_SETFONT, Some(WPARAM(self.font.0 as usize)), Some(LPARAM(1)));
                SendMessageW(f, 0x00C5 /* EM_LIMITTEXT */, Some(WPARAM(*limit as usize)), None);
                self.fields.push(f);
            }
            self.last_field = 0;
            let _ = SetFocus(Some(self.fields.first().copied().unwrap_or(self.hwnd)));
        }
    }

    /// Fields for connecting the chosen kind of calendar
    fn calendar_fields(&mut self, name: &str) {
        let f = SOURCES[self.source].fields;
        let v: Vec<_> = (0..=f.len()).map(|i| ((X + 92.0, TOP + 89.0 + i as f32 * ROW, COL - 112.0), if i == 0 { 40 } else { 1000 }, if i == 0 { name } else { "" })).collect();
        self.set_fields(&v);
        if let Some(i) = f.iter().position(|n| *n == "Hasło") {
            unsafe { SendMessageW(self.fields[i + 1], 0x00CC /* EM_SETPASSWORDCHAR */, Some(WPARAM(0x25cf)), None); }
        }
    }

    /// The account from what was entered, and its password or secret link
    fn account(&self) -> Result<(Account, String), String> {
        let s = &SOURCES[self.source];
        let get = |name: &str| s.fields.iter().position(|n| *n == name).map_or(String::new(), |i| self.field(i + 1).trim().to_string());
        if let Some(f) = s.fields.iter().find(|f| get(f).is_empty()) {
            return Err(format!("Uzupełnij pole {f}"));
        }
        let (name, link, server) = (self.field(0).trim().to_string(), get("Link"), get("Serwer"));
        for a in [&link, &server] {
            if !a.is_empty() {
                fetch::check(a)?;
            }
        }
        let a = Account { id: String::new(), kind: s.kind, name: if name.is_empty() { tr(s.name).into() } else { name }, color: String::new(), server: server, user: get("Apple ID") + &get("Login"), file: String::new(), all: self.all_days };
        if a.kind == Kind::Holidays && events::has(&a, "") {
            return Err("Święta są już na liście. Usuń je tam, żeby dodać inne".into());
        }
        Ok((a, link + &get("Hasło")))
    }

    fn connected(&mut self, r: Result<(), String>) {
        if r.is_ok() {
            self.calendar_fields("");
            self.scroll[1] = f32::MAX;
        }
        self.say(r.map(|_| "Podpięto, pobieram wydarzenia. Wynik zobaczysz na liście".into()));
    }

    fn field(&self, i: usize) -> String {
        let mut b = [0u16; 4096];
        self.fields.get(i).map(|f| unsafe { GetWindowTextW(*f, &mut b) });
        apps::wide(&b)
    }

    fn open_editor(&mut self, id: Option<String>, w: Widget) {
        let more = w.more.join(" | ");
        let texts = [&w.name, &w.text, &w.caption, &more, &w.link];
        let v: Vec<_> = (0..5).map(|i| ((X + 92.0, TOP + i as f32 * EROW + 10.0, COL - 112.0), FIELDS[i].1, texts[i].as_str())).collect();
        self.set_fields(&v);
        self.edit = Some(Edit { id, icon: w.icon, bar: w.bar, size: if w.size == 0 { 100 } else { w.size }, color: w.color, chart: w.chart });
    }

    /// The widget from what was entered in the editor
    fn draft(&self) -> Option<Widget> {
        let e = self.edit.as_ref()?;
        Some(Widget { name: self.field(0), text: self.field(1), caption: self.field(2), more: self.field(3).split('|').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(), link: self.field(4), icon: e.icon.clone(), bar: e.bar.clone(), size: e.size, color: e.color.clone(), chart: e.chart.clone() })
    }

    fn load_gallery(&mut self, again: bool) {
        let h = self.hwnd.0 as isize;
        self.loading |= !self.loading && gallery::start(again, move || unsafe { let _ = PostMessageW(Some(HWND(h as _)), LOADED, WPARAM(0), LPARAM(0)); });
    }

    /// A change of the whole style that can be undone
    fn restyle(&mut self, c: Config) {
        themes::remember(&self.cfg, &c);
        self.cfg = c;
        self.commit(true);
    }

    fn say(&mut self, r: Result<String, String>) {
        self.good = r.is_ok();
        self.note = r.unwrap_or_else(|e| e);
        self.paint();
    }

    fn list(&mut self) {
        let windows = apps::windows(&[]);
        let pins: Vec<_> = self.cfg.pinned.iter().map(|p| apps::pin(p)).collect();
        self.open.clear();
        for w in windows {
            if !pins.iter().any(|p| p.has(&w.app)) && !self.open.iter().any(|o| same_app(o, &w.app)) {
                self.open.push(w.app);
            }
        }
        self.order = crate::with(|d| d.order()).unwrap_or_default();
        // small versions of icons can be distorted, so we scale a larger one down
        let size = (28.0 * self.scale).max(48.0) as i32;
        for p in self.cfg.pinned.iter().chain(&self.open).chain(&self.order) {
            let own = self.cfg.own(p);
            let image = self.image(p);
            self.icons.entry(image.clone()).or_insert_with(|| if image.starts_with('@') { None } else { apps::picture(&image, size).map(Image::new) });
            let name = own.map(|o| o.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| apps::name(p));
            self.names.insert(p.clone(), name);
        }
    }

    /// Where the picture of a dock element comes from
    fn image(&self, key: &str) -> String {
        match self.cfg.own(key) {
            Some(o) if !o.icon.is_empty() => o.icon.clone(),
            Some(o) if key.starts_with(apps::BUTTON) => o.run.first().map(|r| apps::command(r).0).filter(|p| !p.contains("://") && !p.starts_with("keys:")).unwrap_or(key.into()),
            _ if key == "@docko" => std::env::current_exe().unwrap_or_default().to_string_lossy().into(),
            _ if key == "@bin" => apps::BIN.into(),
            _ => key.into(),
        }
    }

    /// Saves a new order of the dock
    fn reorder(&mut self, new: Vec<String>) {
        if let Some(v) = crate::with(|d| d.stored(&new)) {
            self.cfg.pinned = v;
        }
        self.pins_changed();
    }

    /// The icon with what was typed; an error when something can't be opened
    fn own_draft(&self) -> Result<Own, String> {
        let mut o = self.own.as_ref().ok_or_else(String::new)?.0.clone();
        if is_icon(&o.item) {
            let name = self.field(0).trim().to_string();
            o.name = if name == apps::name(&o.item) { String::new() } else { name };
        }
        if o.item.starts_with(apps::BUTTON) {
            o.run = self.field(1).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
            for r in &o.run {
                check_run(r)?;
            }
        }
        Ok(o)
    }

    fn paint(&mut self) {
        self.layout();
        self.seen = crate::with(|d| d.drawn.get());
        self.cal_seen = events::version();
        let (c, s) = (&self.canvas, self.scale);
        let accent = color(&self.cfg.accent, 255);
        let fill = |x: f32, y: f32, w: f32, h: f32, r: f32, col: u32| c.fill(x * s, y * s, w * s, h * s, r * s, col);
        let line = |x: f32, y: f32, w: f32, h: f32, r: f32, col: u32, t: f32| c.outline(x * s, y * s, w * s, h * s, r * s, col, t * s);
        // `raw` shows names from the user, `label` translates the program's texts
        let raw = |t: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, col: u32| c.label(t, x * s, y * s, w * s, h * s, size * s, bold, col);
        let label = |t: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, col: u32| c.label(tr(t), x * s, y * s, w * s, h * s, size * s, bold, col);
        let center = |t: &str, k: &Control, size: f32, bold: bool, col: u32| {
            c.text(tr(t), k.x * s, k.y * s, k.w * s, k.h * s, size * s, bold, col, true);
        };
        // a card with rows separated by a line
        let card = |x: f32, y: f32, w: f32, n: usize, h: f32| {
            fill(x, y, w, n as f32 * h, 12.0, CARD);
            line(x, y, w, n as f32 * h, 12.0, BORDER, 1.0);
            for i in 1..n {
                fill(x + 1.0, y + i as f32 * h, w - 2.0, 1.0, 0.0, BORDER);
            }
        };
        c.fill(-2.0, -2.0, W * s + 4.0, H * s + 4.0, 0.0, BG);
        fill(-1.0, -1.0, SIDE + 1.0, H + 2.0, 0.0, SIDEBAR);
        fill(SIDE, -1.0, 1.0, H + 2.0, 0.0, BORDER);
        for (i, h) in [10.0, 18.0, 14.0].into_iter().enumerate() {
            fill(22.0 + i as f32 * 8.0, 40.0 - h, 6.0, h, 2.0, if i == 1 { accent } else { DIM });
        }
        raw("Docko", 54.0, 14.0, 130.0, 34.0, 18.0, true, TEXT);
        if self.tab == T_HELLO {
            label("Witaj w Docko", 22.0, 74.0, SIDE - 30.0, 28.0, 17.0, true, TEXT);
            for (i, t) in ["Wybierz język, wygląd", "i programy. Zmiany widać", "od razu na podglądzie.", "", "Resztę ustawisz potem:", "kliknij ikonę Docko", "na docku."].into_iter().enumerate() {
                label(t, 22.0, 108.0 + i as f32 * 21.0, SIDE - 28.0, 21.0, 13.0, false, DIM);
            }
        }

        let (px, py, pw, ph) = PREVIEW;
        c.texture(&self.wall, px * s, py * s, pw * s, ph * s, 14.0 * s);
        crate::with(|d| d.draw_preview(c, px * s, py * s, pw * s, ph * s));
        line(px, py, pw, ph, 14.0, BORDER, 1.0);

        let title = |t: &str, x: f32, y: f32| label(t, x + 2.0, y, COL, 24.0, 12.5, true, DIM);
        // background of a text field; Windows draws the field itself
        let field = |i: usize, x: f32, y: f32, w: f32| {
            fill(x, y, w, 32.0, 8.0, FIELD);
            if self.fields.get(i).is_some_and(|f| unsafe { GetFocus() } == *f) {
                line(x, y, w, 32.0, 8.0, accent, 1.5);
            }
        };
        let panel = |x: f32, y: f32, h: f32, empty: Option<&str>| {
            fill(x, y, COL, h, 12.0, CARD);
            line(x, y, COL, h, 12.0, BORDER, 1.0);
            if let Some(t) = empty {
                c.text(tr(t), x * s, y * s, COL * s, h * s, 13.0 * s, false, DIM, true);
            }
        };
        let bar = |k: usize, x: f32, n: usize| {
            let content = n as f32 * ROW;
            if content > VIEW {
                fill(x + COL - 7.0, TOP + 6.0 + self.scroll[k] / content * (VIEW - 12.0), 4.0, (VIEW - 12.0) * VIEW / content, 2.0, HOT);
            }
        };
        let expand = |t: &str| crate::with(|d| d.sys.expand(t)).unwrap_or_default();
        match self.tab {
            T_LOOK => {
                title("Styl", X, TITLE);
                title("Kolory i szkło", X, ROWS - 27.0);
                title("Układ", X2, ROWS - 27.0);
                card(X, ROWS, COL, 6, LINE);
                card(X2, ROWS, COL, 6, LINE);
                for i in 0..4 {
                    label(COLORS[i].0, X + 12.0, ROWS + i as f32 * LINE, 120.0, LINE, 13.0, true, TEXT);
                }
                label("Położenie", X2 + 12.0, ROWS, 120.0, LINE, 13.0, true, TEXT);
            }
            T_STYLE => {
                title("Tło i ruch", X, TITLE);
                title("Tekst, zegar i znaki", X2, TITLE);
                for (k, x) in [(0, X), (1, X2)] {
                    card(x, TOP, COL, LINES[k].len(), ROW);
                    for (i, l) in LINES[k].iter().enumerate() {
                        let t = match l { Line::Pills(n) => PILLS[*n].0, Line::Color(n) => COLORS[*n].0, Line::Font => "Czcionka", Line::Image => "Własny obraz", _ => "" };
                        label(t, x + 12.0, TOP + i as f32 * ROW, 126.0, ROW, 13.0, true, TEXT);
                    }
                }
            }
            T_ICON => if let Some((o, _)) = &self.own {
                raw(&if o.name.is_empty() { apps::name(&o.item) } else { o.name.clone() }, X + 2.0, TITLE, COL, 24.0, 12.5, true, DIM);
                title("Działanie myszy", X2, TITLE);
                if is_icon(&o.item) {
                    card(X, TOP, COL, 2, ROW);
                    label("Nazwa", X + 12.0, TOP, 76.0, ROW, 13.0, true, TEXT);
                    label("Ikona", X + 12.0, TOP + ROW, 76.0, ROW, 13.0, true, TEXT);
                    field(0, X + 84.0, TOP + 6.0, COL - 96.0);
                } else {
                    label("Nazwę i wygląd zmienisz na karcie Widżety albo Elementy.", X + 2.0, TOP, COL, 24.0, 12.5, false, DIM);
                }
                if o.item.starts_with(apps::BUTTON) {
                    title("Co otwiera, każda rzecz w osobnej linii", X, TOP + 94.0);
                    fill(X, TOP + 118.0, COL, 146.0, 8.0, FIELD);
                    if self.fields.get(1).is_some_and(|f| unsafe { GetFocus() } == *f) {
                        line(X, TOP + 118.0, COL, 146.0, 8.0, accent, 1.5);
                    }
                    for (i, t) in ["Strona: https://example.com", "Program z parametrami: \"C:\\Program\\app.exe\" --nowe", "Skrót klawiszy: keys:Ctrl+Shift+S"].iter().enumerate() {
                        label(t, X2 + 2.0, TOP + 4.0 * ROW + 40.0 + i as f32 * 21.0, COL, 20.0, 12.5, false, DIM);
                    }
                    title("Co można wpisać", X2, TOP + 4.0 * ROW + 14.0);
                } else if is_icon(&o.item) {
                    label("Obraz PNG, JPG albo ICO. Zostaje na swoim miejscu na dysku.", X + 2.0, TOP + 2.0 * ROW + 8.0, COL, 20.0, 12.0, false, DIM);
                }
                card(X2, TOP, COL, MOUSE.len(), ROW);
                for (i, m) in MOUSE.iter().enumerate() {
                    label(m.0, X2 + 12.0, TOP + i as f32 * ROW, 150.0, ROW, 13.0, true, TEXT);
                }
            },
            T_PARTS => {
                title("Elementy docka", X, TITLE);
                card(X, TOP, CW, FLAGS.len(), PART);
            }
            T_WIDGETS if self.edit.is_some() => {
                title(if self.edit.as_ref().is_some_and(|e| e.id.is_some()) { "Zmień widżet" } else { "Nowy widżet" }, X, TITLE);
                card(X, TOP, COL, 6, EROW);
                for (i, f) in FIELDS.iter().enumerate() {
                    let y = TOP + i as f32 * EROW;
                    label(f.0, X + 12.0, y, 76.0, EROW, 13.0, true, TEXT);
                    field(i, X + 84.0, y + 3.0, COL - 96.0);
                }
                label("Pasek", X + 12.0, TOP + 5.0 * EROW, 76.0, EROW, 13.0, true, TEXT);
                title("Wstaw dane, które same się odświeżają", X, TOP + 6.0 * EROW + 3.0);
                card(X2, TOP + 236.0, COL, 3, 34.0);
                for (i, t) in ["Wykres", "Rozmiar", "Kolor"].iter().enumerate() {
                    label(t, X2 + 12.0, TOP + 236.0 + i as f32 * 34.0, 70.0, 34.0, 13.0, true, TEXT);
                }
                let size = self.edit.as_ref().map_or(100, |e| e.size);
                c.text(&format!("{size}%"), (X2 + COL - 92.0) * s, (TOP + 270.0) * s, 50.0 * s, 34.0 * s, 13.0 * s, true, TEXT, true);
                title("Tak będzie wyglądał", X2, TITLE);
                panel(X2, TOP, 92.0, None);
                if let Some(w) = self.draft() {
                    let mut w = Shown::new(w);
                    crate::with(|d| {
                        w.update(&d.sys);
                        w.measure(c, &d.sys, s);
                    });
                    let (bw, bh) = (w.w / s + 32.0, 60.0);
                    let x = X2 + (COL - bw) / 2.0;
                    fill(x, TOP + 16.0, bw, bh, self.cfg.corner_radius.min(30.0), color(&self.cfg.background, 255));
                    line(x, TOP + 16.0, bw, bh, self.cfg.corner_radius.min(30.0), color(&self.cfg.border, 200), 1.0);
                    w.draw(c, (x + 16.0) * s, (TOP + 16.0) * s, bh * s, s, &self.cfg);
                }
                title("Ikona", X2, TOP + 102.0);
                panel(X2, TOP + 126.0, 102.0, None);
                for (i, t) in ["Dalej: jeszcze dwie linie, oddzielone znakiem |", "Data: {days_until:12-24} (co roku) albo {days_until:2027-06-30}"].iter().enumerate() {
                    label(t, X2 + 2.0, TOP + 344.0 + i as f32 * 19.0, COL, 20.0, 12.0, false, DIM);
                }
            }
            T_WIDGETS => {
                title("W użyciu", X, TITLE);
                title("Dostępne", X2, TITLE);
                let (free, used) = (self.free_widgets(), self.used());
                panel(X, TOP, VIEW, used.is_empty().then_some("Dodaj coś z listy obok albo stwórz własny"));
                panel(X2, TOP, VIEW, free.is_empty().then_some("Wszystkie widżety są już w użyciu"));
                let row = |x: f32, y: f32, room: f32, w: Option<&Widget>, id: &str| {
                    if y > TOP + 1.0 {
                        fill(x + 1.0, y, COL - 2.0, 1.0, 0.0, BORDER);
                    }
                    let (name, sub) = w.map_or((id.to_string(), "brak pliku widżetu".into()), |w| (w.name.clone(), expand(format!("{}  {}", tr(&w.text), tr(&w.caption)).trim())));
                    if let Some(w) = w {
                        c.glyph(&w.glyph(), (x + 10.0) * s, y * s, 28.0 * s, ROW * s, 17.0 * s, accent);
                    }
                    label(&name, x + 46.0, y + 4.0, COL - 46.0 - room, 20.0, 13.0, true, TEXT);
                    label(&sub, x + 46.0, y + 22.0, COL - 46.0 - room, 18.0, 11.5, false, DIM);
                };
                for (i, id) in used.iter().enumerate() {
                    if let Some(y) = row_y(i, self.scroll[0]) {
                        row(X, y, 150.0, self.widgets.iter().find(|(w, _)| w == id).map(|w| &w.1), id);
                    }
                }
                for (i, j) in free.iter().enumerate() {
                    if let Some(y) = row_y(i, self.scroll[1]) {
                        row(X2, y, if self.widgets[*j].0.starts_with('@') { 92.0 } else { 162.0 }, Some(&self.widgets[*j].1), "");
                    }
                }
                bar(0, X, used.len());
                bar(1, X2, free.len());
            }
            T_EXTRA => {
                title("Zachowanie", X, TITLE);
                title("Na docku", X2, TITLE);
                card(X, TOP, COL, 7, ROW);
                card(X2, TOP, COL, 7, ROW);
                let y = TOP + 6.0 * ROW;
                label("Miasto", X2 + 14.0, y, 60.0, ROW, 13.0, true, TEXT);
                field(0, X2 + 70.0, y + 6.0, COL - 164.0);
                label("Krawędź ekranu", X + 2.0, TOP + VIEW + 20.0, 140.0, 30.0, 13.0, true, TEXT);
                for (i, t) in ["Przypomnienia są domyślnie 10 minut wcześniej;", "czas zmienisz w pliku ustawień: przypomnienie_min."].iter().enumerate() {
                    label(t, X2 + 2.0, TOP + VIEW + 14.0 + i as f32 * 19.0, COL, 20.0, 12.0, false, DIM);
                }
            }
            T_TOOLS => {
                title("Narzędzia pod skrótem klawiszowym", X, TITLE);
                card(X, TOP, CW, TOOLS.len(), TOOL);
                label("Szukajka pokazuje też:", X + 2.0, TOP + 7.0 * TOOL + 9.0, 180.0, 30.0, 13.0, true, TEXT);
                label("Kliknij skrót, żeby go zmienić. Wyłączone narzędzie zwalnia swój skrót.", X + 2.0, TOP + 7.0 * TOOL + 44.0, CW, 20.0, 12.0, false, DIM);
            }
            T_CAL => {
                title("Podepnij kalendarz", X, TITLE);
                let src = &SOURCES[self.source];
                let rows = if self.source == HOLIDAYS { 2 } else { src.fields.len() + 1 };
                card(X, TOP + 76.0, COL, rows, ROW);
                for (i, n) in std::iter::once(&"Nazwa").chain(src.fields).enumerate() {
                    let y = TOP + 76.0 + i as f32 * ROW;
                    label(n, X + 12.0, y, 76.0, ROW, 13.0, true, TEXT);
                    field(i, X + 84.0, y + 6.0, COL - 96.0);
                }
                let y = TOP + 84.0 + rows as f32 * ROW;
                let safe = if [Kind::File, Kind::Holidays].contains(&src.kind) { "" } else { "Hasła i linki trzyma Windows, nie plik ustawień." };
                for (i, t) in src.help.iter().filter(|t| !t.is_empty()).chain([&safe]).enumerate() {
                    if y + i as f32 * 20.0 < TOP + VIEW - 8.0 {
                        label(t, X + 2.0, y + i as f32 * 20.0, COL, 20.0, 12.0, false, DIM);
                    }
                }
                title("Podpięte", X2, TITLE);
                let list = events::overview();
                panel(X2, TOP, VIEW, list.is_empty().then_some("Nie masz jeszcze podpiętych kalendarzy"));
                for (i, (a, state, bad)) in list.iter().enumerate() {
                    let Some(y) = row_y(i, self.scroll[1]) else { continue };
                    if y > TOP + 1.0 {
                        fill(X2 + 1.0, y, COL - 2.0, 1.0, 0.0, BORDER);
                    }
                    raw(if a.kind == Kind::Holidays { tr(&a.name) } else { &a.name }, X2 + 46.0, y + 4.0, COL - 96.0, 20.0, 13.0, true, TEXT);
                    label(&lang::message(state), X2 + 46.0, y + 22.0, COL - 96.0, 18.0, 11.5, false, if *bad { RED } else { DIM });
                }
                bar(1, X2, list.len());
            }
            T_PROFILES => {
                title("Zapisz obecny układ jako profil", X, TITLE);
                card(X, TOP, COL, 1, 56.0);
                field(0, X + 8.0, TOP + 12.0, COL - 114.0);
                for (i, t) in ["Profil to osobny dock: własny wygląd, programy i widżety.", "Na przykład jeden do pracy, a drugi do gier.", "Zmiany zapisują się w profilu, który jest włączony.", "", "Przełączysz go tutaj, w menu docka albo w szukajce.", "Język, dodatki, narzędzia i kalendarze są wspólne."].iter().enumerate() {
                    label(t, X + 2.0, TOP + 72.0 + i as f32 * 21.0, COL, 21.0, 12.5, false, DIM);
                }
                title("Dodatkowe docki", X, TOP + 206.0);
                let docks = &self.cfg.extras.docks;
                if docks.is_empty() {
                    label("Drugi dock przy innej krawędzi, z wyglądem i zawartością profilu.", X + 2.0, TOP + 236.0, COL, 20.0, 12.5, false, DIM);
                } else {
                    card(X, TOP + 238.0, COL, docks.len(), LINE);
                    for (i, d) in docks.iter().enumerate() {
                        raw(&d.profile, X + 12.0, TOP + 238.0 + i as f32 * LINE, COL - 230.0, LINE, 13.0, true, TEXT);
                    }
                }
                title("Moje profile", X2, TITLE);
                panel(X2, TOP, VIEW, self.profiles.is_empty().then_some("Nie masz jeszcze profili"));
                for (i, n) in self.profiles.iter().enumerate() {
                    let Some(y) = row_y(i, self.scroll[1]) else { continue };
                    if y > TOP + 1.0 {
                        fill(X2 + 1.0, y, COL - 2.0, 1.0, 0.0, BORDER);
                    }
                    let on = *n == self.cfg.profile;
                    c.glyph(if on { "\u{E73E}" } else { "\u{E748}" }, (X2 + 10.0) * s, y * s, 28.0 * s, ROW * s, 16.0 * s, if on { accent } else { DIM });
                    raw(n, X2 + 46.0, y, COL - 190.0, ROW, 13.0, on, TEXT);
                    if on {
                        label("Włączony", X2 + COL - 84.0, y, 74.0, ROW, 12.0, false, DIM);
                    }
                }
                bar(1, X2, self.profiles.len());
            }
            T_THEMES => {
                title("Zapisz obecny wygląd", X, TITLE);
                card(X, TOP, COL, 1, 56.0);
                field(0, X + 8.0, TOP + 12.0, COL - 114.0);
                for (i, t) in ["Szablon to jeden plik: kolory, rozmiary, elementy i widżety docka.", "Wyślij go komuś albo wczytaj plik od kogoś.", "Przypięte programy i układ pulpitu nie trafiają do pliku.", "", "Wczytany szablon najpierw pojawia się na liście obok.", "Dock zmieni się dopiero po kliknięciu Zastosuj."].iter().enumerate() {
                    label(t, X + 2.0, TOP + 72.0 + i as f32 * 21.0, COL, 21.0, 12.5, false, DIM);
                }
                title("Moje szablony", X2, TITLE);
                panel(X2, TOP, VIEW, self.themes.is_empty().then_some("Nie masz jeszcze szablonów"));
                for (i, (_, t)) in self.themes.iter().enumerate() {
                    let Some(y) = row_y(i, self.scroll[1]) else { continue };
                    if y > TOP + 1.0 {
                        fill(X2 + 1.0, y, COL - 2.0, 1.0, 0.0, BORDER);
                    }
                    let w = &t.look;
                    fill(X2 + 10.0, y + 12.0, 38.0, 20.0, (w.corner_radius / 2.4).min(10.0), color(&w.background, 255));
                    line(X2 + 10.0, y + 12.0, 38.0, 20.0, (w.corner_radius / 2.4).min(10.0), color(&w.border, 255), 1.0);
                    for j in 0..3 {
                        fill(X2 + 17.0 + j as f32 * 9.0, y + 19.0, 6.0, 6.0, 2.0, color(if j == 0 { &w.accent } else { &w.text }, 255));
                    }
                    raw(&t.name, X2 + 56.0, y, COL - 226.0, ROW, 13.0, true, TEXT);
                }
                bar(1, X2, self.themes.len());
            }
            T_GALLERY => {
                title("Style od innych", X, TITLE);
                let t = match (self.gallery.is_empty(), self.loading) {
                    (true, true) => "Pobieram style",
                    (true, false) => "Nie ma tu jeszcze stylów. Opublikuj swój na karcie Szablony",
                    _ => "",
                };
                if !t.is_empty() {
                    fill(X, TOP, CW, 2.0 * TILE.1 + 12.0, 12.0, CARD);
                    line(X, TOP, CW, 2.0 * TILE.1 + 12.0, 12.0, BORDER, 1.0);
                    c.text(tr(t), X * s, TOP * s, CW * s, 388.0 * s, 13.0 * s, false, DIM, true);
                }
                let first = (self.scroll[0] / ROW) as usize * 3;
                for (i, g) in self.gallery.iter().enumerate().skip(first).take(TILES) {
                    let (x, y) = tile(i - first);
                    fill(x, y, TILE.0, TILE.1, 12.0, CARD);
                    c.texture(&self.wall, (x + 1.0) * s, (y + 1.0) * s, (TILE.0 - 2.0) * s, 98.0 * s, 11.0 * s);
                    miniature(&g.theme.look, (x + 1.0, y + 1.0, TILE.0 - 2.0, 98.0), &fill, &line);
                    line(x, y, TILE.0, TILE.1, 12.0, BORDER, 1.0);
                    raw(&g.theme.name, x + 12.0, y + 103.0, TILE.0 - 24.0, 22.0, 13.0, true, TEXT);
                    raw(&lang::message(&format!("Autor: {}", g.author)), x + 12.0, y + 123.0, TILE.0 - 24.0, 18.0, 11.5, false, DIM);
                }
                let rows = self.gallery.len().div_ceil(3) as f32;
                if rows > 2.0 {
                    let h = 2.0 * TILE.1 + 12.0;
                    fill(X + CW + 5.0, TOP + self.scroll[0] / ROW / rows * h, 4.0, h * 2.0 / rows, 2.0, HOT);
                }
            }
            T_APPS => {
                title("Kolejność na docku", X, TITLE);
                title("Otwarte teraz", X2, TITLE);
                for (k, x, list, room) in [(0, X, &self.order, 150.0), (1, X2, &self.open, 104.0)] {
                    panel(x, TOP, VIEW, list.is_empty().then_some(if k == 0 { "Dock jest pusty" } else { "Wszystkie otwarte programy są już przypięte" }));
                    for (i, p) in list.iter().enumerate() {
                        let Some(y) = row_y(i, self.scroll[k]) else { continue };
                        if y > TOP + 1.0 {
                            fill(x + 1.0, y, COL - 2.0, 1.0, 0.0, BORDER);
                        }
                        match self.icons.get(&self.image(p)) {
                            Some(Some(i)) => c.image(i, (x + 12.0) * s, (y + 8.0) * s, 28.0 * s),
                            _ if apps::members(p).is_some() => {
                                fill(x + 12.0, y + 8.0, 28.0, 28.0, 6.0, FIELD);
                                c.glyph("\u{F168}", (x + 12.0) * s, (y + 8.0) * s, 28.0 * s, 28.0 * s, 15.0 * s, TEXT);
                            }
                            _ => {
                                fill(x + 12.0, y + 8.0, 28.0, 28.0, 6.0, FIELD);
                                let own = p.strip_prefix("@widget|").and_then(widgets::load).map(|w| w.glyph()).filter(|g| !g.is_empty());
                                if p == "@start" {
                                    for (i, j) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                                        fill(x + 19.0 + i * 7.5, y + 15.0 + j * 7.5, 6.5, 6.5, 1.0, TEXT);
                                    }
                                }
                                c.glyph(own.as_deref().unwrap_or(sign(p)), (x + 12.0) * s, (y + 8.0) * s, 28.0 * s, 28.0 * s, 15.0 * s, TEXT);
                            }
                        }
                        raw(self.names.get(p).map_or("", |n| n), x + 48.0, y, COL - 48.0 - room, ROW, 13.0, false, TEXT);
                    }
                    bar(k, x, list.len());
                }
                field(0, X2, TOP + VIEW + 17.0, COL - 142.0);
                if self.field(0).is_empty() {
                    // the system field lies on top, so the hint goes below it
                    label("Nazwa grupy. Programy zaznacz kliknięciem po lewej", X2 + 4.0, TOP + VIEW + 50.0, COL, 20.0, 12.0, false, DIM);
                }
            }
            T_AUTO => {
                title("Dock", X, TITLE);
                title("Automatyczne profile", X2, TITLE);
                card(X, TOP, COL, 6, ROW);
                card(X2, TOP, COL, 5, ROW);
                for (i, (row, t)) in CHOICES.iter().enumerate() {
                    label(t, if i == 0 { X } else { X2 } + 14.0, TOP + row * ROW, 180.0, ROW, 13.0, true, TEXT);
                }
                let e = &self.cfg.extras;
                let time = |m: u32| format!("{}:{:02}", m / 60, m % 60);
                label("Od – do", X2 + 14.0, TOP + 4.0 * ROW, 100.0, ROW, 13.0, true, TEXT);
                c.text(&time(e.hours_from), (X2 + COL - 228.0) * s, (TOP + 4.0 * ROW) * s, 58.0 * s, ROW * s, 13.5 * s, true, TEXT, true);
                c.text(&time(e.hours_to), (X2 + COL - 96.0) * s, (TOP + 4.0 * ROW) * s, 58.0 * s, ROW * s, 13.5 * s, true, TEXT, true);
                for (i, t) in ["Potem Docko samo wraca do poprzedniego profilu.", "Gra jest ważniejsza niż pora dnia.", "Układ okien zapamiętasz prawym przyciskiem na jego ikonie."].into_iter().enumerate() {
                    label(t, X2 + 4.0, TOP + 5.0 * ROW + 12.0 + i as f32 * 22.0, COL, 20.0, 12.5, false, DIM);
                }
            }
            T_IDEA => {
                title("Zgłoś pomysł", X, TITLE);
                card(X, TOP, CW, 1, 382.0);
                label("Tytuł", X + 14.0, TOP + 10.0, 300.0, 20.0, 13.0, true, TEXT);
                field(0, X + 14.0, TOP + 34.0, CW - 28.0);
                label("Co ma robić Docko i kiedy się przyda", X + 14.0, TOP + 76.0, 500.0, 20.0, 13.0, true, TEXT);
                fill(X + 14.0, TOP + 100.0, CW - 28.0, IDEA_H, 8.0, FIELD);
                if self.fields.get(1).is_some_and(|f| unsafe { GetFocus() } == *f) {
                    line(X + 14.0, TOP + 100.0, CW - 28.0, IDEA_H, 8.0, accent, 1.5);
                }
                for (i, t) in ["Otworzy się GitHub z gotowym zgłoszeniem.", "Zatwierdzisz je tam zielonym przyciskiem.", "Potrzebne jest konto GitHub, a zgłoszenie zobaczy każdy."].into_iter().enumerate() {
                    label(t, X + 14.0, TOP + 318.0 + i as f32 * 19.0, CW - 250.0, 19.0, 12.0, false, DIM);
                }
            }
            T_NEWS => {
                title("Patch notes", X, TITLE);
                card(X, TOP, CW, 1, NEWS_ROWS as f32 * NEWS + 16.0);
                let from = (self.scroll[0] / ROW).round() as usize;
                for (i, (head, t)) in self.news.iter().skip(from).take(NEWS_ROWS).enumerate() {
                    let y = TOP + 8.0 + i as f32 * NEWS;
                    if *head {
                        raw(t, X + 14.0, y, CW - 28.0, NEWS, 13.5, true, TEXT);
                    } else {
                        fill(X + 18.0, y + NEWS / 2.0 - 2.0, 4.0, 4.0, 2.0, accent);
                        raw(t, X + 32.0, y, CW - 48.0, NEWS, 13.0, false, TEXT);
                    }
                }
                if self.news.len() > NEWS_ROWS {
                    // the bar shows that there is more below
                    let (h, n) = (NEWS_ROWS as f32 * NEWS, self.news.len() as f32);
                    fill(X + CW - 9.0, TOP + 8.0 + h * from as f32 / n, 3.0, h * NEWS_ROWS as f32 / n, 1.5, DIM);
                }
            }
            T_HELLO => {
                title("Wygląd", X, TITLE);
                title("Programy na docku", X, 354.0);
                if self.offer.is_empty() {
                    label("Dodasz je później na karcie Programy", X + 2.0, 384.0, CW, 24.0, 13.0, false, DIM);
                }
            }
            _ => {
                title("Ustawienia programu", X, TITLE);
                card(X, TOP, CW, ACTIONS.len() + 1, 58.0);
                let rows = std::iter::once(("Język", "Zmienia się od razu, w całym programie")).chain(ACTIONS.iter().map(|a| (a.0, a.1)));
                for (i, a) in rows.enumerate() {
                    label(a.0, X + 14.0, TOP + i as f32 * 58.0 + 8.0, 560.0, 22.0, 13.5, true, TEXT);
                    label(a.1, X + 14.0, TOP + i as f32 * 58.0 + 29.0, 560.0, 20.0, 12.0, false, DIM);
                }
            }
        }

        let mut cfg = self.cfg.clone();
        for k in &self.controls {
            let hot = self.hot == Some(k.act);
            let base = if hot { HOT } else { FIELD };
            let mut round = 8.0;
            match k.act {
                Act::Tab(i) => {
                    let on = i == self.tab || matches!((i, self.tab), (T_THEMES, T_GALLERY) | (T_LOOK, T_STYLE) | (T_APPS, T_ICON));
                    if on || hot {
                        fill(k.x, k.y, k.w, k.h, 10.0, if on { FIELD } else { 0xff272b33 });
                    }
                    if on {
                        fill(k.x, k.y + 9.0, 3.0, k.h - 18.0, 1.5, accent);
                    }
                    let col = if on || hot { TEXT } else { DIM };
                    c.glyph(TABS[i].1, (k.x + 10.0) * s, k.y * s, 26.0 * s, k.h * s, 16.0 * s, col);
                    label(TABS[i].0, k.x + 42.0, k.y, k.w - 46.0, k.h, 13.5, on, col);
                    round = 10.0;
                }
                Act::Version | Act::Site | Act::Idea | Act::News => {
                    let on = k.act == Act::Idea && self.tab == T_IDEA || k.act == Act::News && self.tab == T_NEWS;
                    if hot || on {
                        fill(k.x, k.y, k.w, k.h, 10.0, if on { FIELD } else { 0xff272b33 });
                    }
                    if on {
                        fill(k.x, k.y + 8.0, 3.0, k.h - 16.0, 1.5, accent);
                    }
                    let first = k.act == Act::Version;
                    let col = if hot || on { TEXT } else { DIM };
                    let icon = match k.act { Act::Version => "\u{E895}", Act::News => "\u{E81C}", Act::Idea => "\u{EA80}", _ => "\u{E774}" };
                    c.glyph(icon, (k.x + 10.0) * s, k.y * s, 26.0 * s, k.h * s, 16.0 * s, if first && self.state.1 { accent } else { col });
                    if first {
                        fill(22.0, k.y - 3.0, SIDE - 44.0, 1.0, 0.0, BORDER);
                        raw(&lang::message(&format!("Wersja {}", crate::update::NOW)), k.x + 42.0, k.y + 3.0, k.w - 46.0, 19.0, 13.0, false, TEXT);
                        raw(&lang::message(&self.state.0), k.x + 42.0, k.y + 21.0, k.w - 46.0, 17.0, 12.0, self.state.1, if self.state.1 { accent } else { col });
                    } else if k.act != Act::Site {
                        label(if k.act == Act::Idea { "Zgłoś pomysł" } else { "Patch notes" }, k.x + 42.0, k.y, k.w - 46.0, k.h, 13.0, on, col);
                    } else {
                        raw("GitHub", k.x + 42.0, k.y, k.w - 80.0, k.h, 13.0, false, col);
                        c.glyph("\u{E8A7}", (k.x + k.w - 30.0) * s, k.y * s, 22.0 * s, k.h * s, 12.0 * s, col);
                    }
                    round = 10.0;
                }
                Act::Style(i) => {
                    let st = &STYLES[i];
                    let on = styled(&cfg, st) == cfg;
                    fill(k.x, k.y, k.w, k.h, 12.0, if hot { 0xff292d35 } else { CARD });
                    c.texture(&self.wall, (k.x + 1.0) * s, (k.y + 1.0) * s, (k.w - 2.0) * s, 62.0 * s, 11.0 * s);
                    // a miniature of the shape at 1:2.4
                    let z = 1.0 / 2.4;
                    let (ic, gap, m) = (st.size[0] * z, st.size[1] * z, st.size[2] * z);
                    if st.mac {
                        fill(k.x + 1.0, k.y + 1.0, k.w - 2.0, 9.0, 8.0, color(&cfg.background, 200));
                        for (x, w) in [(8.0, 18.0), (30.0, 10.0), (k.w - 52.0, 12.0), (k.w - 34.0, 26.0)] {
                            fill(k.x + x, k.y + 4.5, w, 2.5, 1.2, color(&cfg.text, 200));
                        }
                    }
                    let (w, h) = (6.0 * ic + 5.0 * gap + 2.0 * m, ic + 2.0 * m);
                    let (x, y) = (k.x + (k.w - w) / 2.0, k.y + 62.0 - h - st.bottom as f32 * z);
                    fill(x, y, w, h, st.size[3] * z, color(&cfg.background, st.alpha * 255 / 100));
                    line(x, y, w, h, st.size[3] * z, color(&cfg.border, 200), 1.0);
                    for j in 0..6 {
                        fill(x + m + j as f32 * (ic + gap), y + m, ic, ic, 3.5, if j == 0 { accent } else { color(&cfg.text, 140) });
                    }
                    label(st.name, k.x + 10.0, k.y + 66.0, k.w - 20.0, 20.0, 13.0, true, TEXT);
                    label(st.note, k.x + 10.0, k.y + 84.0, k.w - 20.0, 18.0, 11.5, false, DIM);
                    line(k.x, k.y, k.w, k.h, 12.0, if on { accent } else { BORDER }, if on { 2.0 } else { 1.0 });
                    round = 12.0;
                }
                Act::Slider(i) => {
                    let (name, lo, hi, _, unit, get, _) = SLIDERS[i];
                    let v = get(&cfg);
                    label(name, k.x - 118.0, k.y, 116.0, k.h, 13.0, true, TEXT);
                    let t = format!("{} {unit}", v.round());
                    let tw = c.text(&t, 0.0, 0.0, 500.0, 50.0, 12.0 * s, false, 0, false) / s;
                    label(&t, k.x + k.w + 60.0 - tw, k.y, tw + 4.0, k.h, 12.0, false, DIM);
                    let mid = k.y + k.h / 2.0;
                    let at = ((v - lo) / (hi - lo)).clamp(0.0, 1.0) * (k.w - 16.0);
                    fill(k.x, mid - 2.5, k.w, 5.0, 2.5, FIELD);
                    fill(k.x, mid - 2.5, at + 8.0, 5.0, 2.5, accent);
                    let r = if hot || self.drag == Some(i) { 9.0 } else { 8.0 };
                    fill(k.x + 8.0 + at - r, mid - r, 2.0 * r, 2.0 * r, r, 0xffffffff);
                }
                Act::Swatch(i, j) => {
                    let (_, get, set) = COLORS[i];
                    let r = if hot { 12.0 } else { 11.0 };
                    let (mx, my) = (k.x + 14.0, k.y + 14.0);
                    fill(mx - r, my - r, 2.0 * r, 2.0 * r, r, if set[j].is_empty() { FIELD } else { color(set[j], 255) });
                    line(mx - r, my - r, 2.0 * r, 2.0 * r, r, 0x50ffffff, 1.0);
                    if set[j].is_empty() {
                        c.glyph("\u{E711}", k.x * s, k.y * s, k.w * s, k.h * s, 9.0 * s, TEXT);
                    }
                    if get(&mut cfg).eq_ignore_ascii_case(set[j]) {
                        line(k.x, k.y, 28.0, 28.0, 14.0, TEXT, 2.0);
                    }
                    round = 14.0;
                }
                Act::Color(i) => {
                    let (_, get, set) = COLORS[i];
                    let own = get(&mut cfg).clone();
                    let r = if hot { 12.0 } else { 11.0 };
                    c.wheel((k.x + 14.0) * s, (k.y + 14.0) * s, r * s);
                    if !set.iter().any(|h| h.eq_ignore_ascii_case(&own)) {
                        fill(k.x + 7.0, k.y + 7.0, 14.0, 14.0, 7.0, color(&own, 255));
                        line(k.x, k.y, 28.0, 28.0, 14.0, TEXT, 2.0);
                    }
                    round = 14.0;
                }
                Act::Place(i) => {
                    let on = cfg.position == PLACES[i].1;
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    center(PLACES[i].0, k, 12.5, on, if on { ink(accent) } else { TEXT });
                    round = 16.0;
                }
                Act::Flag(i) => {
                    let on = *FLAGS[i].2(&mut cfg);
                    label(FLAGS[i].0, k.x + 14.0, k.y + 2.0, 500.0, 20.0, 13.5, true, TEXT);
                    label(FLAGS[i].1, k.x + 14.0, k.y + 19.0, 500.0, 18.0, 12.0, false, DIM);
                    let x = k.x + k.w - 58.0;
                    fill(x, k.y + 8.0, 42.0, 23.0, 11.5, if on { accent } else { base });
                    fill(x + if on { 22.0 } else { 3.0 }, k.y + 11.0, 17.0, 17.0, 8.5, 0xffffffff);
                }
                Act::Switch(i) => {
                    let on = *SWITCHES[i].2(&mut cfg);
                    label(SWITCHES[i].0, k.x + 12.0, k.y + 3.0, k.w - 72.0, 21.0, 13.0, true, TEXT);
                    label(SWITCHES[i].1, k.x + 12.0, k.y + 21.0, k.w - 72.0, 18.0, 11.5, false, DIM);
                    let x = k.x + k.w - 54.0;
                    fill(x, k.y + 10.5, 42.0, 23.0, 11.5, if on { accent } else { base });
                    fill(x + if on { 22.0 } else { 3.0 }, k.y + 13.5, 17.0, 17.0, 8.5, 0xffffffff);
                }
                Act::Pill(i, j) => {
                    let (t, v) = PILLS[i].2[j];
                    let on = PILLS[i].1(&mut cfg) == v;
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    center(t, k, 11.5, on, if on { ink(accent) } else { TEXT });
                    round = 14.0;
                }
                Act::DockEdge(i, j) => {
                    let on = cfg.extras.docks[i].edge == EDGES[j].1;
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    center(EDGES[j].0, k, 11.5, on, if on { ink(accent) } else { TEXT });
                    round = 14.0;
                }
                Act::Chart(i) => {
                    let on = self.edit.as_ref().is_some_and(|e| e.chart == widgets::CHARTS[i].1);
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    center(widgets::CHARTS[i].0, k, 10.5, on, if on { ink(accent) } else { TEXT });
                    round = 13.0;
                }
                Act::Tint(i) => {
                    let (now, set) = (self.edit.as_ref().map_or("", |e| &e.color), COLORS[0].2);
                    let own = i == 6 && !now.is_empty() && !set.contains(&now);
                    let r = if hot { 12.0 } else { 11.0 };
                    let (mx, my) = (k.x + 14.0, k.y + 14.0);
                    if i == 6 {
                        c.wheel(mx * s, my * s, r * s);
                        if own {
                            fill(k.x + 7.0, k.y + 7.0, 14.0, 14.0, 7.0, color(now, 255));
                        }
                    } else {
                        fill(mx - r, my - r, 2.0 * r, 2.0 * r, r, if i == 0 { FIELD } else { color(set[i], 255) });
                        line(mx - r, my - r, 2.0 * r, 2.0 * r, r, 0x50ffffff, 1.0);
                        if i == 0 {
                            c.glyph("\u{E711}", k.x * s, k.y * s, k.w * s, k.h * s, 9.0 * s, TEXT);
                        }
                    }
                    if own || i < 6 && now == if i == 0 { "" } else { set[i] } {
                        line(k.x, k.y, 28.0, 28.0, 14.0, TEXT, 2.0);
                    }
                    round = 14.0;
                }
                Act::Font | Act::Image | Act::Mouse(_) | Act::OtherLang => {
                    fill(k.x, k.y, k.w, k.h, 8.0, base);
                    let file = |p: &str| p.rsplit(['\\', '/']).next().unwrap_or(p).to_string();
                    let t = match k.act {
                        Act::Font if cfg.style.font.is_empty() => "Segoe UI".into(),
                        Act::Font => cfg.style.font.clone(),
                        Act::Image if cfg.background_image.is_empty() => tr("Wybierz obraz").into(),
                        Act::Image => file(&cfg.background_image),
                        Act::OtherLang => lang::others().into_iter().find(|l| l.0 == cfg.language).map_or(tr("Inny").into(), |l| l.1),
                        Act::Mouse(i) => self.own.as_ref().map_or(String::new(), |(o, _)| self.action(i, MOUSE[i].1(&mut o.clone()))),
                        _ => String::new(),
                    };
                    raw(&t, k.x + 12.0, k.y, k.w - 38.0, k.h, 12.5, false, TEXT);
                    c.glyph("\u{E70D}", (k.x + k.w - 28.0) * s, k.y * s, 20.0 * s, k.h * s, 10.0 * s, DIM);
                }
                Act::Extra(i) => {
                    let on = EXTRAS[i].2.map_or(self.autostart, |f| *f(&mut cfg.extras));
                    label(EXTRAS[i].0, k.x + 14.0, k.y + 3.0, k.w - 76.0, 21.0, 13.0, true, TEXT);
                    label(EXTRAS[i].1, k.x + 14.0, k.y + 21.0, k.w - 76.0, 18.0, 11.5, false, DIM);
                    let x = k.x + k.w - 54.0;
                    fill(x, k.y + 10.5, 42.0, 23.0, 11.5, if on { accent } else { base });
                    fill(x + if on { 22.0 } else { 3.0 }, k.y + 13.5, 17.0, 17.0, 8.5, 0xffffffff);
                }
                Act::Auto(i) => {
                    let on = *AUTO[i].2(&mut cfg.extras);
                    label(AUTO[i].0, k.x + 14.0, k.y + 3.0, k.w - 76.0, 21.0, 13.0, true, TEXT);
                    label(AUTO[i].1, k.x + 14.0, k.y + 21.0, k.w - 72.0, 18.0, 11.5, false, DIM);
                    let x = k.x + k.w - 54.0;
                    fill(x, k.y + 10.5, 42.0, 23.0, 11.5, if on { accent } else { base });
                    fill(x + if on { 22.0 } else { 3.0 }, k.y + 13.5, 17.0, 17.0, 8.5, 0xffffffff);
                }
                Act::Daily => {
                    let on = cfg.extras.updates;
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    fill(k.x + if on { 22.0 } else { 3.0 }, k.y + 3.0, 17.0, 17.0, 8.5, 0xffffffff);
                    round = k.h / 2.0;
                }
                Act::Choice(i) => {
                    let v = self.choice(i);
                    fill(k.x, k.y, k.w, k.h, 8.0, base);
                    let t = match v.as_str() { "" if i == 0 => "Taki sam", crate::auto::CLOCK if i == 0 => "Zegar i muzyka", "" => "Wybierz", t => t };
                    // the profile name comes from the user, so it isn't translated
                    let t = if ["Taki sam", "Zegar i muzyka", "Wybierz"].contains(&t) { tr(t) } else { t };
                    raw(t, k.x + 12.0, k.y, k.w - 40.0, k.h, 12.5, false, TEXT);
                    c.glyph("\u{E76C}", (k.x + k.w - 28.0) * s, k.y * s, 20.0 * s, k.h * s, 11.0 * s, DIM);
                }
                Act::Time(i) => {
                    fill(k.x, k.y, k.w, k.h, 8.0, base);
                    c.glyph(if i % 2 == 0 { "\u{E738}" } else { "\u{E710}" }, k.x * s, k.y * s, k.w * s, k.h * s, 11.0 * s, TEXT);
                }
                Act::Hello(i) => {
                    let on = self.hello(i);
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    let ink = if on { ink(accent) } else { TEXT };
                    c.glyph(if on { "\u{E73E}" } else { "\u{E710}" }, (k.x + 8.0) * s, k.y * s, 20.0 * s, k.h * s, 11.0 * s, ink);
                    label(HELLO[i], k.x + 30.0, k.y, k.w - 34.0, k.h, 12.5, on, ink);
                    round = 15.0;
                }
                Act::Offer(i) => {
                    let p = &self.offer[i];
                    let on = cfg.pinned.contains(p);
                    fill(k.x, k.y, k.w, k.h, 9.0, if hot { 0xff292d35 } else { CARD });
                    line(k.x, k.y, k.w, k.h, 9.0, if on { accent } else { BORDER }, if on { 1.5 } else { 1.0 });
                    if let Some(Some(i)) = self.icons.get(p) {
                        c.image(i, (k.x + 9.0) * s, (k.y + 6.0) * s, 22.0 * s);
                    }
                    raw(self.names.get(p).map_or("", |n| n), k.x + 40.0, k.y, k.w - 70.0, k.h, 13.0, false, if on { TEXT } else { DIM });
                    if on {
                        c.glyph("\u{E73E}", (k.x + k.w - 30.0) * s, k.y * s, 22.0 * s, k.h * s, 13.0 * s, accent);
                    }
                    round = 9.0;
                }
                Act::Choose(i) => {
                    let on = self.order.get(i).is_some_and(|p| self.picked.contains(p));
                    if on || hot {
                        fill(k.x + 2.0, k.y + 2.0, k.w - 2.0, k.h - 4.0, 9.0, 0x18ffffff);
                    }
                    if on {
                        line(k.x + 2.0, k.y + 2.0, k.w - 2.0, k.h - 4.0, 9.0, accent, 1.5);
                        c.glyph("\u{E73E}", (k.x + k.w - 28.0) * s, k.y * s, 22.0 * s, k.h * s, 13.0 * s, accent);
                    }
                }
                Act::Tool(i) => {
                    let on = *cfg.tools.on(i);
                    let busy = i < config::KEYS && crate::with(|d| d.busy[i]) == Some(true);
                    let (name, note) = (TOOLS[i].1, if busy { "Ten skrót jest zajęty przez inny program. Kliknij go i wybierz inny" } else { TOOLS[i].2 });
                    let room = k.w - if i == 6 { 360.0 } else { 290.0 };
                    c.glyph(TOOLS[i].0, (k.x + 14.0) * s, k.y * s, 28.0 * s, k.h * s, 18.0 * s, if on { accent } else { DIM });
                    label(name, k.x + 56.0, k.y + 4.0, room, 22.0, 13.5, true, TEXT);
                    label(note, k.x + 56.0, k.y + 23.0, room, 20.0, 12.0, false, if busy { RED } else { DIM });
                    let x = k.x + k.w - 58.0;
                    fill(x, k.y + 12.5, 42.0, 23.0, 11.5, if on { accent } else { base });
                    fill(x + if on { 22.0 } else { 3.0 }, k.y + 15.5, 17.0, 17.0, 8.5, 0xffffffff);
                }
                Act::Layout(i) => {
                    let on = cfg.tools.zone_layout == zones::LAYOUTS[i].0;
                    if on || hot {
                        fill(k.x, k.y, k.w, k.h, 7.0, FIELD);
                    }
                    for (x, y, w, h) in zones::LAYOUTS[i].1 {
                        fill(k.x + 6.0 + x * 30.0 + 0.75, k.y + 6.0 + y * 18.0 + 0.75, w * 30.0 - 1.5, h * 18.0 - 1.5, 1.5, if on { accent } else { DIM });
                    }
                    if on {
                        line(k.x, k.y, k.w, k.h, 7.0, accent, 1.5);
                    }
                    round = 7.0;
                }
                Act::Find(i) => {
                    let on = *cfg.tools.finds(i);
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    let ink = if on { ink(accent) } else { TEXT };
                    c.glyph(if on { "\u{E73E}" } else { "\u{E710}" }, (k.x + 8.0) * s, k.y * s, 20.0 * s, k.h * s, 11.0 * s, ink);
                    label(FINDS[i], k.x + 30.0, k.y, k.w - 34.0, k.h, 12.5, on, ink);
                    round = 15.0;
                }
                Act::Key(i) => {
                    let wait = self.capture == Some(i);
                    let on = *cfg.tools.on(i);
                    fill(k.x, k.y, k.w, k.h, 8.0, base);
                    if wait {
                        line(k.x, k.y, k.w, k.h, 8.0, accent, 2.0);
                    }
                    center(if wait { "Naciśnij skrót" } else { cfg.tools.keys()[i] }, k, 12.5, wait, if on || wait { TEXT } else { DIM });
                }
                Act::Lang(i) => {
                    let on = LANGS[i].1 == lang::code();
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    center(LANGS[i].0, k, 12.5, on, if on { ink(accent) } else { TEXT });
                    round = 15.0;
                }
                Act::Side(i) => {
                    let on = cfg.edge == EDGES[i].1;
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    center(EDGES[i].0, k, 12.5, on, if on { ink(accent) } else { TEXT });
                    round = 15.0;
                }
                Act::Bar(i) => {
                    let on = self.edit.as_ref().is_some_and(|e| e.bar == widgets::BARS[i].1);
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    center(widgets::BARS[i].0, k, 11.5, on, if on { ink(accent) } else { TEXT });
                    round = 14.0;
                }
                Act::Var(i) => {
                    fill(k.x, k.y, k.w, k.h, 8.0, base);
                    center(widgets::VARS[i].1, k, 11.5, false, TEXT);
                }
                Act::Glyph(i) => {
                    let code = widgets::ICONS[i];
                    let on = self.edit.as_ref().is_some_and(|e| e.icon == code);
                    if on || hot {
                        fill(k.x, k.y, k.w, k.h, 8.0, FIELD);
                    }
                    if on {
                        line(k.x, k.y, k.w, k.h, 8.0, accent, 1.5);
                    }
                    if code.is_empty() {
                        center("brak", k, 11.5, false, DIM);
                    } else {
                        let g = Widget { icon: code.into(), ..Default::default() }.glyph();
                        c.glyph(&g, k.x * s, k.y * s, k.w * s, k.h * s, 17.0 * s, TEXT);
                    }
                }
                Act::Where(i) => {
                    let on = (i == 1) == self.on_desk;
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    let dock = if cfg.top_bar && cfg.widgets_on_top_bar { "Na pasku" } else { "Na docku" };
                    center(if i == 0 { dock } else { "Na pulpicie" }, k, 12.0, on, if on { ink(accent) } else { TEXT });
                    round = 13.0;
                }
                Act::CalKind(i) => {
                    let on = i == self.source;
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    center(SOURCES[i].name, k, 12.5, on, if on { ink(accent) } else { TEXT });
                    round = 15.0;
                }
                Act::CalSwitch => {
                    let on = self.all_days;
                    label("Dni okolicznościowe", k.x + 12.0, k.y + 3.0, k.w - 72.0, 21.0, 13.0, true, TEXT);
                    label("Na przykład Dzień Matki i Andrzejki", k.x + 12.0, k.y + 21.0, k.w - 72.0, 18.0, 11.5, false, DIM);
                    let x = k.x + k.w - 54.0;
                    fill(x, k.y + 10.5, 42.0, 23.0, 11.5, if on { accent } else { base });
                    fill(x + if on { 22.0 } else { 3.0 }, k.y + 13.5, 17.0, 17.0, 8.5, 0xffffffff);
                }
                Act::CalColor(i) => {
                    if let Some((a, ..)) = events::overview().get(i) {
                        let r = if hot { 8.0 } else { 7.0 };
                        fill(k.x + 16.0 - r, k.y + 16.0 - r, 2.0 * r, 2.0 * r, r, color(&a.color, 255));
                    }
                    round = 16.0;
                }
                Act::Own(_) | Act::FontOff | Act::ImageOff | Act::DockRemove(_) | Act::Thinner | Act::Wider | Act::Up(_) | Act::Down(_) | Act::Remove(_) | Act::CalRemove(_) | Act::Smaller(_) | Act::Bigger(_) | Act::WidgetEdit(_) | Act::WidgetDelete(_) | Act::ThemeShare(_) | Act::ThemeDelete(_) | Act::GalleryKeep(_) | Act::ProfileDelete(_) => {
                    if hot {
                        fill(k.x, k.y, k.w, k.h, 8.0, FIELD);
                    }
                    let (g, col) = match k.act {
                        Act::Up(_) => ("\u{E70E}", TEXT),
                        Act::Down(_) => ("\u{E70D}", TEXT),
                        Act::Smaller(_) => ("\u{E738}", TEXT),
                        Act::Bigger(_) => ("\u{E710}", TEXT),
                        Act::Thinner => ("\u{E738}", TEXT),
                        Act::Wider => ("\u{E710}", TEXT),
                        Act::WidgetEdit(_) | Act::Own(_) => ("\u{E70F}", TEXT),
                        Act::ThemeShare(_) => ("\u{E72D}", TEXT),
                        Act::GalleryKeep(_) => ("\u{E896}", TEXT),
                        Act::WidgetDelete(_) | Act::ThemeDelete(_) | Act::ProfileDelete(_) => ("\u{E74D}", RED),
                        _ => ("\u{E711}", RED),
                    };
                    c.glyph(g, k.x * s, k.y * s, k.w * s, k.h * s, 12.0 * s, col);
                }
                _ => {
                    let main = [Act::Add, Act::WidgetNew, Act::Save, Act::ThemeSave, Act::ProfileSave, Act::CalConnect, Act::CalShow, Act::Done, Act::IdeaSend, Act::OwnSave].contains(&k.act);
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if main { accent } else { base });
                    if main && hot {
                        fill(k.x, k.y, k.w, k.h, k.h / 2.0, 0x28ffffff);
                    }
                    let t = match k.act {
                        Act::Pin(_) => "Przypnij",
                        Act::Add => "Dodaj program",
                        Act::AddFolder | Act::RunFolder => "Dodaj folder",
                        Act::RunFile => "Dodaj program lub plik",
                        Act::Other => "Dodaj coś innego",
                        Act::IconPick => "Wybierz obraz",
                        Act::IconOff => "Zwykła ikona",
                        Act::Page(T_STYLE) => "Więcej opcji",
                        Act::Page(_) => "Wróć do wyglądu",
                        Act::DockNew => "Dodaj dock",
                        Act::City => "Zapisz",
                        Act::Group => "Połącz w grupę",
                        Act::Done => "Gotowe",
                        Act::IdeaSend => "Dalej na GitHubie",
                        Act::WidgetAdd(_) => "Dodaj",
                        Act::WidgetNew => "Stwórz własny widżet",
                        Act::WidgetFolder => "Otwórz folder z widżetami",
                        Act::Save | Act::ThemeSave | Act::ProfileSave | Act::OwnSave => "Zapisz",
                        Act::ProfileUse(_) => "Przełącz",
                        Act::Cancel | Act::OwnCancel => "Anuluj",
                        Act::CalConnect if SOURCES[self.source].kind == Kind::File => "Wybierz plik i podepnij",
                        Act::CalConnect if self.source == HOLIDAYS => "Dodaj święta",
                        Act::CalConnect => "Podepnij",
                        Act::CalPage => "Otwórz stronę",
                        Act::CalSync => "Odśwież teraz",
                        Act::CalShow => "Pokaż kalendarz na pulpicie",
                        Act::ThemeApply(_) | Act::GalleryApply(_) => "Zastosuj",
                        Act::Gallery => "Galeria stylów od innych",
                        Act::GalleryAgain => "Odśwież",
                        Act::Undo => "Cofnij styl",
                        Act::Backup => "Zapisz",
                        Act::DataFolder => "Otwórz folder",
                        Act::ThemeShareAll => "Udostępnij wszystkie w jednym pliku",
                        Act::ThemeImport => "Wczytaj z pliku",
                        a => ACTIONS.iter().find(|x| x.3 == a).map_or("", |x| x.2),
                    };
                    center(t, k, 12.5, main, if main { ink(accent) } else if k.act == Act::Quit { RED } else { TEXT });
                    round = k.h / 2.0;
                }
            }
            if self.focus == Some(k.act) {
                line(k.x - 1.0, k.y - 1.0, k.w + 2.0, k.h + 2.0, round, 0xffffffff, 2.0);
            }
        }
        if !self.note.is_empty() {
            fill(X + 10.0, 24.0, CW - 20.0, 28.0, 8.0, if self.good { 0xf0234a34 } else { 0xf05a2a2e });
            c.text(&lang::message(&self.note), (X + 14.0) * s, 24.0 * s, (CW - 28.0) * s, 28.0 * s, 12.0 * s, false, TEXT, true);
        }
        unsafe {
            let dc = GetDC(Some(self.hwnd));
            c.blit(dc);
            ReleaseDC(Some(self.hwnd), dc);
        }
    }

    fn hit(&self, lp: LPARAM) -> Option<Control> {
        let (x, y) = point(lp, self.scale);
        self.controls.iter().find(|k| x >= k.x && x < k.x + k.w && y >= k.y && y < k.y + k.h).copied()
    }

    /// Shows a change on the dock and saves the file if needed.
    fn commit(&mut self, save: bool) {
        let c = self.cfg.clone();
        crate::with(|d| d.preview(c, save));
        if save {
            self.good = false;
            self.note = match config::save(&self.cfg) {
                Ok(()) => String::new(),
                Err(e) => format!("Nie udało się zapisać: {e}"),
            };
        }
        self.paint();
    }

    fn slide(&mut self, i: usize, x: f32) {
        let (_, lo, hi, step, _, get, set) = SLIDERS[i];
        let Some(k) = self.controls.iter().find(|k| k.act == Act::Slider(i)) else { return };
        let raw = lo + ((x - k.x - 8.0) / (k.w - 16.0)).clamp(0.0, 1.0) * (hi - lo);
        let v = (lo + ((raw - lo) / step).round() * step).clamp(lo, hi);
        if v != get(&self.cfg) {
            set(&mut self.cfg, v);
            self.commit(false);
        }
    }

    /// Arrow keys
    fn step(&mut self, dir: f32) {
        if let Some(Act::Slider(i)) = self.focus {
            let (_, lo, hi, step, _, get, set) = SLIDERS[i];
            let v = (get(&self.cfg) + dir * step).clamp(lo, hi);
            set(&mut self.cfg, v);
            self.commit(true);
        }
    }

    /// End of waiting for a hotkey: the existing ones work again
    fn stop_capture(&mut self) {
        if self.capture.take().is_some() {
            crate::with(|d| d.hotkeys(true));
            self.paint();
        }
    }

    /// A key pressed while waiting for a hotkey
    fn captured(&mut self, key: u32) {
        let Some(i) = self.capture else { return };
        if key == VK_ESCAPE.0 as u32 {
            return self.stop_capture();
        }
        match crate::tools::pressed(key) {
            None => {}
            Some(Err(e)) => self.say(Err(e)),
            Some(Ok(k)) => {
                self.capture = None;
                *self.cfg.tools.key(i) = k;
                self.commit(true);
                // the changed hotkey is also restored when saving fails
                crate::with(|d| d.hotkeys(true));
                self.paint();
            }
        }
    }

    fn move_focus(&mut self, dir: i32) {
        let n = self.controls.len() as i32;
        let next = match self.focus.and_then(|f| self.controls.iter().position(|k| k.act == f)) {
            Some(i) => (i as i32 + dir).rem_euclid(n),
            None if dir > 0 => 0,
            None => n - 1,
        };
        self.focus = Some(self.controls[next as usize].act);
        self.paint();
    }

    /// The current value of a choice list
    fn choice(&self, i: usize) -> String {
        let e = &self.cfg.extras;
        [&e.second_monitor_layout, &e.games_profile, &e.hours_profile][i].clone()
    }

    fn hello(&self, i: usize) -> bool {
        [self.cfg.hide_taskbar, self.cfg.tools.clipboard, self.cfg.extras.follow_windows_theme, self.autostart][i]
    }

    fn pins_changed(&mut self) {
        self.picked.clear();
        self.commit(true);
        // the dock already knows the change, so the order comes from it
        self.list();
        self.paint();
    }

    /// Name of a mouse action
    fn action(&self, i: usize, v: &str) -> String {
        let list: &[(&str, &str)] = if i == 3 { &crate::WHEEL } else { &crate::ACTIONS };
        match list.iter().find(|a| a.0 == v) {
            Some(a) => tr(a.1).into(),
            None => lang::message(&format!("Przycisk: {}", self.cfg.own(v).map_or("?", |o| &o.name))),
        }
    }

    fn open_icon(&mut self, key: &str, new: bool) {
        self.own = Some((self.cfg.own(key).cloned().unwrap_or(Own { item: key.into(), ..Default::default() }), new));
        self.tab = T_ICON;
        self.focus = None;
        self.note.clear();
        self.enter();
        self.paint();
    }

    fn close_icon(&mut self) {
        self.own = None;
        self.tab = T_APPS;
        self.focus = None;
        self.enter();
        self.paint();
    }
}

impl Panel {
    /// The selected apps become one icon in place of the first of them
    fn make_group(&mut self) {
        let name = self.field(0).trim().to_string();
        let list: Vec<String> = self.cfg.pinned.iter().filter(|p| self.picked.contains(p)).cloned().collect();
        let rename = list.len() == 1 && apps::members(&list[0]).is_some();
        if list.len() < 2 && !rename {
            return self.say(Err("Zaznacz po lewej co najmniej dwa programy".into()));
        }
        if name.is_empty() {
            return self.say(Err("Wpisz nazwę grupy".into()));
        }
        if list.iter().any(|p| std::path::Path::new(p).is_dir()) {
            return self.say(Err("Folder nie może być w grupie. Odznacz go".into()));
        }
        let at = self.cfg.pinned.iter().position(|p| *p == list[0]).unwrap_or(0);
        self.cfg.pinned.retain(|p| !list.contains(p));
        self.cfg.pinned.insert(at, apps::group(&name, &list));
        unsafe { let _ = SetWindowTextW(self.fields[0], w!("")); }
        self.pins_changed();
        self.say(Ok(format!("Grupa „{name}” jest na docku")));
    }

    /// The welcome screen suggests apps from the Windows taskbar
    fn greet(&mut self) {
        self.offer = self.cfg.pinned.iter().take(12).cloned().collect();
        self.list();
        self.note.clear();
    }
}

/// First run: language, look and apps on one screen
pub fn welcome() {
    open();
    with(|p| {
        p.tab = T_HELLO;
        p.greet();
        p.enter();
        p.paint();
    });
}

/// Patch notes, opened after an update
pub fn news() {
    open();
    with(|p| {
        p.tab = T_NEWS;
        p.focus = None;
        p.enter();
        p.paint();
    });
}

/// Top left corner of a tile in the gallery
fn tile(i: usize) -> (f32, f32) {
    (X + (i % 3) as f32 * (TILE.0 + 12.0), TOP + (i / 3) as f32 * (TILE.1 + 12.0))
}

/// A small drawing of a style: a dock with sample icons on a piece of the desktop
fn miniature(l: &Config, (x, y, w, h): (f32, f32, f32, f32), fill: &impl Fn(f32, f32, f32, f32, f32, u32), line: &impl Fn(f32, f32, f32, f32, f32, u32, f32)) {
    const ICONS: [u32; 6] = [0xffd9982b, 0xff4c62e6, 0xff1f9d6b, 0xffd6493f, 0xffc04fb0, 0xff1d8fb8];
    let side = l.edge != "bottom";
    let bg = color(&l.background, (l.opacity * 255 + 50) / 100);
    let (n, clock) = (ICONS.len() as f32, if l.clock { 20.0 } else { 0.0 });
    let (long, thick) = (n * l.icon_size + (n - 1.0) * l.spacing + 2.0 * l.padding, l.icon_size + 2.0 * l.padding);
    // an ordinary dock at 1:2.2, and a very large one scaled to fit
    let k = 0.45f32.min((if side { h - 8.0 } else { w - 16.0 } - clock) / long).min(h * 0.55 / thick);
    let (long, thick, gap) = (long * k + clock, thick * k, (l.edge_distance as f32 * k).min(h * 0.2));
    let along = |room: f32| match l.position.as_str() { "left" => 4.0, "right" => room - long - 4.0, _ => (room - long) / 2.0 };
    let (dx, dy, dw, dh) = match l.edge.as_str() {
        "left" => (x + gap, y + along(h), thick, long),
        "right" => (x + w - gap - thick, y + along(h), thick, long),
        _ => (x + along(w), y + h - gap - thick, long, thick),
    };
    if l.top_bar {
        fill(x, y, w, 9.0, 4.0, bg);
        fill(x + 8.0, y + 3.5, 22.0, 2.0, 1.0, color(&l.text, 220));
        fill(x + w - 22.0, y + 3.5, 14.0, 2.0, 1.0, color(&l.text, 220));
    }
    let r = (l.corner_radius * k).min(thick / 2.0);
    fill(dx, dy, dw, dh, r, bg);
    line(dx, dy, dw, dh, r, color(&l.border, 200), 1.0);
    let (size, m) = (l.icon_size * k, l.padding * k);
    for (i, c) in ICONS.iter().enumerate() {
        let at = m + i as f32 * (l.icon_size + l.spacing) * k;
        let (ix, iy) = if side { (dx + m, dy + at) } else { (dx + at, dy + m) };
        fill(ix, iy, size, size, size * 0.24, *c);
        if i == 1 && l.open_windows {
            let a = color(&l.accent, 255);
            if side { fill(dx + 0.5, iy + size * 0.3, 2.0, size * 0.4, 1.0, a) } else { fill(ix + size * 0.3, dy + dh - 2.5, size * 0.4, 2.0, 1.0, a) }
        }
    }
    if l.clock {
        let (t, d) = (color(&l.text, 255), color(&l.text, 170));
        let (cx, cy) = if side { (dx + dw / 2.0, dy + dh - m - 8.0) } else { (dx + dw - m - 9.0, dy + dh / 2.0) };
        fill(cx - 7.0, cy - 3.5, 14.0, 3.0, 1.0, t);
        if l.date { fill(cx - 5.0, cy + 1.5, 10.0, 2.0, 1.0, d) }
    }
}

/// Elements that look like icons and have a name
fn is_icon(key: &str) -> bool {
    !["@clock", "@music", "@volume", "@weather", "@event", "@widget|"].iter().any(|k| key.starts_with(k))
}

/// Apps can be joined into a group
fn groupable(key: &str) -> bool {
    !key.starts_with('@') || apps::members(key).is_some()
}

/// Symbol of an element without its own picture
fn sign(key: &str) -> &'static str {
    match key.split('|').next().unwrap_or("") {
        "@start" => "",
        apps::OPEN => "\u{E7C4}",
        "@layout" => "\u{F0E2}",
        "@timer" => "\u{E916}",
        "@tray" => "\u{E70E}",
        "@clock" => "\u{E823}",
        "@music" => "\u{E768}",
        "@volume" => "\u{E767}",
        "@weather" => "\u{E753}",
        "@event" => "\u{E787}",
        "@line" => "\u{E738}",
        "@space" => "\u{E76F}",
        _ => "\u{ECAA}",
    }
}

/// Turns off a built-in element
fn turn_off(c: &mut Config, key: &str) {
    let e = &mut c.extras;
    let flag = match key {
        "@docko" => &mut c.docko_icon,
        "@start" => &mut c.windows_icon,
        apps::OPEN => &mut c.open_windows,
        "@clock" => &mut c.clock,
        "@layout" => &mut e.window_layout,
        "@timer" => &mut e.timer,
        "@bin" => &mut e.recycle_bin,
        "@tray" => &mut e.tray_button,
        "@music" => &mut e.music,
        "@volume" => &mut e.volume,
        "@weather" => &mut e.weather,
        "@event" => &mut e.event,
        _ => return c.widgets.retain(|w| key.strip_prefix("@widget|") != Some(w)),
    };
    *flag = false;
}

/// Can a custom button do this
fn check_run(r: &str) -> Result<(), String> {
    if let Some(k) = r.strip_prefix("keys:") {
        return crate::tools::parse_key(k).map(|_| ()).ok_or_else(|| format!("Nie rozumiem skrótu: {k}"));
    }
    let (p, _) = apps::command(r);
    // names without a folder, like notepad, are found by Windows
    let known = p.contains("://") || p.starts_with("shell:") || p.starts_with("ms-settings:") || !p.contains(['\\', '/']) || std::path::Path::new(&p).exists();
    if known { Ok(()) } else { Err(format!("Nie ma takiego pliku: {p}")) }
}

/// Position of a list row; None = out of view
fn row_y(i: usize, scroll: f32) -> Option<f32> {
    let y = TOP + i as f32 * ROW - scroll;
    (y >= TOP - 1.0 && y + ROW <= TOP + VIEW + 1.0).then_some(y)
}

fn point(lp: LPARAM, s: f32) -> (f32, f32) {
    ((lp.0 as i16) as f32 / s, ((lp.0 >> 16) as i16) as f32 / s)
}

/// System windows (color, file, question) run outside `with`, because they handle messages themselves.
fn run(hwnd: HWND, act: Act) {
    with(|p| p.stop_capture());
    match act {
        Act::Color(i) => {
            let Some(old) = with(|p| COLORS[i].1(&mut p.cfg).clone()) else { return };
            if let Some(hex) = pick_color(hwnd, &old) {
                with(|p| {
                    *COLORS[i].1(&mut p.cfg) = hex;
                    p.commit(true)
                });
            }
        }
        Act::Tint(6) => {
            let Some(old) = with(|p| p.edit.as_ref().map(|e| e.color.clone()).filter(|c| !c.is_empty()).unwrap_or(p.cfg.accent.clone())) else { return };
            if let Some(hex) = pick_color(hwnd, &old) {
                with(|p| {
                    if let Some(e) = &mut p.edit {
                        e.color = hex;
                    }
                    p.paint()
                });
            }
        }
        Act::Add => {
            if let Some(f) = pick_file(hwnd) {
                with(|p| {
                    if !p.cfg.pinned.contains(&f) {
                        p.cfg.pinned.push(f);
                    }
                    p.scroll[0] = f32::MAX;
                    p.pins_changed()
                });
            }
        }
        Act::Font => {
            let Some(old) = with(|p| p.cfg.style.font.clone()) else { return };
            if let Some(f) = pick_font(hwnd, &old) {
                with(|p| {
                    p.cfg.style.font = if f == "Segoe UI" { String::new() } else { f };
                    p.commit(true)
                });
            }
        }
        Act::Image => {
            if let Some(f) = pick(hwnd, "Obrazy", "*.png;*.jpg;*.jpeg;*.bmp", "Wybierz obraz") {
                with(|p| {
                    p.cfg.background_image = f;
                    p.commit(true)
                });
            }
        }
        Act::IconPick => {
            if let Some(f) = pick(hwnd, "Obrazy, ikony i programy", "*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.ico;*.exe;*.lnk", "Wybierz obraz") {
                with(|p| {
                    if let Some((o, _)) = &mut p.own {
                        o.icon = f;
                    }
                    p.paint()
                });
            }
        }
        Act::RunFile | Act::RunFolder => {
            let f = if act == Act::RunFolder { setup::pick_folder(hwnd) } else { pick(hwnd, "Wszystkie pliki", "*.*", "Wybierz program lub plik") };
            if let Some(f) = f {
                with(|p| {
                    let old = p.field(1);
                    let text = if old.trim().is_empty() { f } else { format!("{}\r\n{f}", old.trim_end()) };
                    unsafe { let _ = SetWindowTextW(p.fields[1], &HSTRING::from(text)); }
                    p.paint()
                });
            }
        }
        Act::Mouse(i) => {
            let Some((mut values, now)) = with(|p| {
                let now = p.own.as_ref().map(|(o, _)| MOUSE[i].1(&mut o.clone()).clone()).unwrap_or_default();
                let mut v: Vec<String> = if i == 3 { crate::WHEEL.iter().map(|a| a.0.into()).collect() } else { crate::ACTIONS.iter().map(|a| a.0.into()).collect() };
                if i != 3 {
                    v.extend(p.cfg.icons.iter().filter(|o| o.item.starts_with(apps::BUTTON) && !o.run.is_empty()).map(|o| o.item.clone()));
                }
                (v, now)
            }) else { return };
            let rows = with(|p| values.iter().map(|v| (p.action(i, v), *v == now)).collect::<Vec<_>>()).unwrap_or_default();
            if let Some(n) = drop_menu(hwnd, act, &rows) {
                with(|p| {
                    if let Some((o, _)) = &mut p.own {
                        *MOUSE[i].1(o) = values.swap_remove(n);
                    }
                    p.paint()
                });
            }
        }
        Act::Other => {
            let rows: Vec<_> = ["Własny przycisk", "Folder", "Linia", "Odstęp"].iter().map(|t| (tr(t).to_string(), false)).collect();
            match drop_menu(hwnd, act, &rows) {
                Some(0) => {
                    with(|p| {
                        let all: Vec<String> = p.cfg.icons.iter().map(|o| o.item.clone()).chain(p.cfg.pinned.iter().cloned()).collect();
                        let key = apps::fresh(apps::BUTTON, &all);
                        p.cfg.icons.push(Own { item: key.clone(), name: tr("Mój przycisk").into(), ..Default::default() });
                        p.open_icon(&key, true);
                    });
                }
                Some(1) => run(hwnd, Act::AddFolder),
                Some(n) => {
                    with(|p| {
                        let mut v = p.order.clone();
                        // next to the last of the user's own things, where it can be seen at once
                        let at = v.iter().rposition(|k| !apps::builtin(k)).map_or(v.len(), |i| i + 1);
                        v.insert(at, apps::fresh(if n == 2 { apps::LINE } else { apps::SPACE }, &p.cfg.pinned));
                        p.reorder(v);
                    });
                }
                None => {}
            }
        }
        Act::OtherLang => {
            let list = lang::others();
            let now = lang::code();
            let mut rows: Vec<_> = list.iter().map(|l| (l.1.clone(), l.0 == now)).collect();
            rows.extend(["Stwórz plik tłumaczenia", "Otwórz folder z tłumaczeniami"].iter().map(|t| (tr(t).to_string(), false)));
            let Some(n) = drop_menu(hwnd, act, &rows) else { return };
            let _ = std::fs::create_dir_all(lang::folder());
            if n == list.len() + 1 {
                return crate::open(&lang::folder().to_string_lossy());
            }
            let code = match list.get(n) {
                Some(l) => l.0.clone(),
                None => {
                    let id = widgets::free(&lang::folder(), "my-language");
                    let file = lang::folder().join(format!("{id}.toml"));
                    if let Err(e) = std::fs::write(&file, lang::template()) {
                        with(|p| p.say(Err(format!("Nie udało się zapisać: {e}"))));
                        return;
                    }
                    if crate::with(|d| d.test) != Some(true) {
                        unsafe { ShellExecuteW(None, None, w!("notepad.exe"), &HSTRING::from(format!("\"{}\"", file.display())), None, SW_SHOWNORMAL) };
                    }
                    id
                }
            };
            with(|p| {
                p.cfg.language = code;
                p.commit(true);
                if n == list.len() {
                    p.say(Ok("Przetłumacz teksty w otwartym pliku. Zmiany widać po zapisaniu".into()));
                }
            });
        }
        Act::DockNew => {
            let Some((names, taken)) = with(|p| (p.profiles.clone(), p.cfg.extras.docks.iter().map(|d| d.profile.clone()).collect::<Vec<_>>())) else { return };
            let free: Vec<String> = names.into_iter().filter(|n| !taken.contains(n)).collect();
            let mut rows = vec![(tr("Nowy, z samymi widżetami").to_string(), false)];
            rows.extend(free.iter().map(|n| (lang::message(&format!("Profil: {n}")), false)));
            let Some(n) = drop_menu(hwnd, act, &rows) else { return };
            with(|p| {
                let name = if n > 0 { Ok(free[n - 1].clone()) } else {
                    let widgets = if p.cfg.widgets.is_empty() { widgets::all().into_iter().take(3).map(|w| w.0).collect() } else { p.cfg.widgets.clone() };
                    profiles::add(tr("Widżety"), &Config { pinned: vec![], widgets, open_windows: false, docko_icon: false, windows_icon: false, clock: true, top_bar: false, auto_hide: false, ..p.cfg.clone() })
                };
                match name {
                    Ok(profile) => {
                        // an edge without a dock
                        let docks = &mut p.cfg.extras.docks;
                        let edge = ["right", "left", "bottom"].into_iter().find(|e| *e != p.cfg.edge && !docks.iter().any(|d| d.edge == *e)).unwrap_or("right");
                        docks.push(ExtraDock { profile, edge: edge.into(), position: "center".into() });
                        p.profiles = profiles::list();
                        p.commit(true);
                        p.say(Ok("Dock pojawi się za chwilę. Zmienisz go, przełączając się na jego profil".into()));
                    }
                    Err(e) => p.say(Err(e)),
                }
            });
        }
        Act::Remove(i) if with(|p| p.tab == T_APPS && p.order[i].starts_with(apps::BUTTON)) == Some(true) => {
            let Some((key, name)) = with(|p| (p.order[i].clone(), p.names.get(&p.order[i]).cloned().unwrap_or_default())) else { return };
            if ask(hwnd, &format!("Usunąć przycisk „{name}”?\n\nTego nie da się cofnąć.")) {
                with(|p| {
                    p.cfg.pinned.retain(|k| *k != key);
                    p.cfg.icons.retain(|o| o.item != key);
                    p.pins_changed()
                });
            }
        }
        Act::AddFolder => {
            if let Some(f) = setup::pick_folder(hwnd) {
                with(|p| {
                    if !p.cfg.pinned.contains(&f) {
                        p.cfg.pinned.push(f);
                    }
                    p.scroll[0] = f32::MAX;
                    p.pins_changed()
                });
            }
        }
        Act::Reset => {
            let q = &lang::wide("Przywrócić domyślne kolory, rozmiary i elementy docka?\n\nPrzypięte programy i widżety zostaną.");
            if unsafe { MessageBoxW(Some(hwnd), q, w!("Docko"), MB_YESNO | MB_ICONQUESTION) } == IDYES {
                with(|p| {
                    let old = p.cfg.clone();
                    p.cfg = Config { pinned: std::mem::take(&mut p.cfg.pinned), icons: std::mem::take(&mut p.cfg.icons), widgets: std::mem::take(&mut p.cfg.widgets), desktop: std::mem::take(&mut p.cfg.desktop), extras: p.cfg.extras.clone(), tools: p.cfg.tools.clone(), language: p.cfg.language.clone(), profile: p.cfg.profile.clone(), ..Default::default() };
                    themes::remember(&old, &p.cfg);
                    p.commit(true)
                });
            }
        }
        Act::Quit => unsafe { PostQuitMessage(0) },
        Act::Done => unsafe { let _ = DestroyWindow(hwnd); },
        Act::WidgetFolder => {
            crate::open(&widgets::folder("widgets").to_string_lossy());
        }
        Act::WidgetDelete(i) => {
            let Some((id, w)) = with(|p| p.widgets[i].clone()) else { return };
            if ask(hwnd, &format!("Usunąć widżet „{}”?\n\nTego nie da się cofnąć.", w.name)) {
                widgets::delete(&id);
                with(|p| {
                    // it may have been in the other place too
                    p.cfg.widgets.retain(|w| *w != id);
                    p.cfg.desktop.retain(|w| w.widget != id);
                    p.cfg.pinned.retain(|k| k.strip_prefix("@widget|") != Some(&id));
                    p.load_catalog();
                    p.commit(true)
                });
            }
        }
        Act::ProfileDelete(i) => {
            let Some(n) = with(|p| p.profiles[i].clone()) else { return };
            if ask(hwnd, &format!("Usunąć profil „{n}”?\n\nJego układ docka zniknie. Tego nie da się cofnąć.")) {
                profiles::remove(&n);
                with(|p| {
                    if p.cfg.extras.docks.iter().any(|d| d.profile == n) {
                        p.cfg.extras.docks.retain(|d| d.profile != n);
                        p.commit(true);
                    }
                    p.profiles = profiles::list();
                    p.paint()
                });
            }
        }
        // outside `with`, because the dock refreshes this window itself
        Act::ProfileUse(i) => {
            if let Some(n) = with(|p| p.profiles[i].clone()) {
                crate::switch_profile(&n);
            }
        }
        Act::ThemeDelete(i) => {
            let Some((path, t)) = with(|p| p.themes[i].clone()) else { return };
            if ask(hwnd, &format!("Usunąć szablon „{}”?\n\nObecny wygląd docka się nie zmieni. Usunięcia nie da się cofnąć.", t.name)) {
                let _ = std::fs::remove_file(path);
                with(|p| {
                    p.themes = themes::list();
                    p.paint()
                });
            }
        }
        Act::DataFolder => crate::open(&config::home().to_string_lossy()),
        Act::Backup => {
            let name = format!("docko-{}", tr("kopia"));
            if let Some(f) = pick_toml(hwnd, Some(&name), "Kopia ustawień Docko", "Zapisz kopię ustawień") {
                let r = crate::backup::save(&f).map(|n| format!("Zapisano kopię, plików: {n}. Nie udostępniaj jej, bo zawiera listę programów"));
                with(|p| p.say(r));
            }
        }
        Act::Restore => {
            let Some(f) = pick_toml(hwnd, None, "Kopia ustawień Docko", "Wczytaj kopię ustawień") else { return };
            if !ask(hwnd, "Przywrócić ustawienia z tej kopii?\n\nZastąpi wygląd, programy, widżety, szablony, profile i układy okien. Obecne zapisze obok jako kopia-przed-przywroceniem.toml. Kalendarze zostaną.\n\nWczytuj tylko własne kopie.") {
                return;
            }
            match crate::backup::restore(&f) {
                Ok(c) => {
                    crate::with(|d| {
                        d.refresh();
                        d.load_widgets();
                    });
                    changed(c);
                    with(|p| p.say(Ok("Przywrócono ustawienia z kopii".into())));
                }
                Err(e) => { with(|p| p.say(Err(e))); }
            }
        }
        Act::ThemeShare(i) => match share_menu(hwnd, i) {
            1 => publish(hwnd, i),
            2 => {
                if let Some(t) = with(|p| p.themes[i].1.clone()) {
                    share_file(hwnd, &widgets::slug(&t.name), &[t]);
                }
            }
            _ => {}
        },
        Act::ThemeShareAll => {
            let Some(v) = with(|p| p.themes.iter().map(|t| t.1.clone()).collect::<Vec<_>>()) else { return };
            if v.is_empty() {
                with(|p| p.say(Err("Najpierw zapisz jakiś szablon".into())));
            } else {
                share_file(hwnd, tr("szablony-docka"), &v);
            }
        }
        Act::Site => crate::open(crate::update::PAGE),
        Act::IdeaSend => {
            let Some(r) = with(|p| crate::update::idea(&p.field(0), &p.field(1))) else { return };
            if let Ok(u) = &r {
                if crate::with(|d| d.test) == Some(true) {
                    let _ = std::fs::write(widgets::folder("zgloszenie-test.txt"), u);
                } else {
                    crate::open(u);
                }
            }
            with(|p| p.say(r.map(|_| "Zatwierdź zgłoszenie w przeglądarce".into())));
        }
        Act::CalPage => {
            if let Some(i) = with(|p| p.source) {
                crate::open(SOURCES[i].page);
            }
        }
        Act::CalConnect => {
            let Some(r) = with(|p| p.account()) else { return };
            let r = match r {
                Ok((mut a, _)) if a.kind == Kind::File => match pick(hwnd, "Kalendarz", "*.ics;*.xml", "Wybierz plik kalendarza") {
                    Some(f) if f.to_lowercase().ends_with(".xml") => login::connect(&f, if a.name == tr("Plik") { "iCloud".into() } else { a.name }),
                    Some(f) => {
                        a.file = f;
                        events::connect(a, "")
                    }
                    None => return,
                },
                Ok((a, secret)) => events::connect(a, &secret),
                Err(e) => Err(e),
            };
            with(|p| p.connected(r));
        }
        Act::CalRemove(i) => {
            let Some((a, ..)) = events::overview().into_iter().nth(i) else { return };
            let local = a.kind == Kind::Local && !events::local().is_empty();
            if local && !ask(hwnd, &format!("Usunąć kalendarz „{}” razem z jego wydarzeniami?\n\nSą tylko na tym komputerze. Tego nie da się cofnąć.", a.name)) {
                return;
            }
            if local || ask(hwnd, &format!("Odpiąć kalendarz „{}”?\n\nWydarzenia zostaną na koncie lub w pliku. Docko usunie tylko swoją kopię i zapisane hasło lub link.", a.name)) {
                events::remove(&a.id);
                with(|p| p.paint());
            }
        }
        Act::ThemeImport => {
            if let Some(f) = pick_theme(hwnd, None) {
                let r = themes::import(&f).map(|n| if n == 1 { "Dodano szablon do listy".into() } else { format!("Dodano szablony: {n}") });
                with(|p| {
                    p.themes = themes::list();
                    p.say(r)
                });
            }
        }
        Act::File => unsafe {
            ShellExecuteW(None, None, w!("notepad.exe"), &HSTRING::from(format!("\"{}\"", config::path().display())), None, SW_SHOWNORMAL);
        },
        _ => {
            with(|p| match act {
                Act::Tab(i) => {
                    p.tab = i;
                    p.scroll = [0.0; 2];
                    p.edit = None;
                    p.note = error_note();
                    p.good = false;
                    p.enter();
                    p.paint();
                }
                Act::Page(i) => {
                    p.tab = i;
                    p.focus = None;
                    p.note.clear();
                    p.enter();
                    p.paint();
                }
                Act::Switch(i) => {
                    let f = SWITCHES[i].2(&mut p.cfg);
                    *f = !*f;
                    p.commit(true);
                }
                Act::Pill(i, j) => {
                    *PILLS[i].1(&mut p.cfg) = PILLS[i].2[j].1.into();
                    p.commit(true);
                }
                Act::FontOff => {
                    p.cfg.style.font.clear();
                    p.commit(true);
                }
                Act::ImageOff => {
                    p.cfg.background_image.clear();
                    p.commit(true);
                }
                Act::Own(i) => {
                    let key = p.order[i].clone();
                    p.open_icon(&key, false);
                }
                Act::IconOff => {
                    if let Some((o, _)) = &mut p.own {
                        o.icon.clear();
                    }
                    p.paint();
                }
                Act::OwnSave => match p.own_draft() {
                    Ok(o) => {
                        let (key, button) = (o.item.clone(), o.item.starts_with(apps::BUTTON));
                        p.cfg.icons.retain(|x| x.item != key);
                        if button || o != (Own { item: key.clone(), ..Default::default() }) {
                            p.cfg.icons.push(o);
                        }
                        if button && !p.cfg.pinned.contains(&key) {
                            // before the place of open apps, next to the user's own things
                            let at = p.cfg.pinned.iter().rposition(|k| !apps::builtin(k)).map_or(p.cfg.pinned.len(), |i| i + 1);
                            p.cfg.pinned.insert(at, key);
                        }
                        p.commit(true);
                        p.close_icon();
                    }
                    Err(e) => p.say(Err(e)),
                },
                Act::OwnCancel => {
                    if let Some((o, true)) = &p.own {
                        let key = o.item.clone();
                        p.cfg.icons.retain(|x| x.item != key);
                    }
                    p.note.clear();
                    p.close_icon();
                }
                Act::DockEdge(i, j) => {
                    p.cfg.extras.docks[i].edge = EDGES[j].1.into();
                    p.commit(true);
                }
                Act::DockRemove(i) => {
                    p.cfg.extras.docks.remove(i);
                    p.commit(true);
                    p.say(Ok("Dock zniknie za chwilę, a jego profil zostaje na liście".into()));
                }
                Act::Chart(i) => {
                    if let Some(e) = &mut p.edit {
                        e.chart = widgets::CHARTS[i].1.into();
                    }
                    p.paint();
                }
                Act::Thinner | Act::Wider => {
                    if let Some(e) = &mut p.edit {
                        e.size = (e.size / 10 * 10 + if act == Act::Wider { 10 } else { 0 } - if act == Act::Thinner { 10 } else { 0 }).clamp(70, 160);
                    }
                    p.paint();
                }
                Act::Tint(i) if i < 6 => {
                    if let Some(e) = &mut p.edit {
                        e.color = if i == 0 { String::new() } else { COLORS[0].2[i].into() };
                    }
                    p.paint();
                }
                Act::WidgetAdd(i) => {
                    let id = p.widgets[i].0.clone();
                    p.put(id);
                    p.commit(true);
                }
                Act::Where(i) => {
                    p.on_desk = i == 1;
                    p.scroll = [0.0; 2];
                    p.paint();
                }
                Act::Extra(0) => {
                    let r = setup::set_autostart(!p.autostart);
                    p.autostart = setup::autostart();
                    p.say(r.map(|_| if p.autostart { "Docko uruchomi się po zalogowaniu" } else { "Docko nie uruchomi się samo" }.into()));
                }
                Act::Extra(i) => {
                    if let Some(f) = EXTRAS[i].2 {
                        let city = p.field(0).trim().to_string();
                        let on = !*f(&mut p.cfg.extras);
                        if EXTRAS[i].0 == "Pogoda" && on && city.is_empty() {
                            return p.say(Err("Najpierw wpisz miasto".into()));
                        }
                        *f(&mut p.cfg.extras) = on;
                        p.cfg.extras.city = city;
                        p.commit(true);
                    }
                }
                Act::Auto(i) => {
                    let f = AUTO[i].2(&mut p.cfg.extras);
                    *f = !*f;
                    p.commit(true);
                }
                Act::Choice(i) => {
                    let mut all: Vec<String> = if i == 0 { vec![String::new(), crate::auto::CLOCK.into()] } else { vec![] };
                    all.extend(p.profiles.iter().cloned());
                    if all.is_empty() {
                        return p.say(Err("Najpierw zapisz profil na karcie Profile".into()));
                    }
                    let now = p.choice(i);
                    let next = all[all.iter().position(|v| *v == now).map_or(0, |n| (n + 1) % all.len())].clone();
                    let e = &mut p.cfg.extras;
                    *[&mut e.second_monitor_layout, &mut e.games_profile, &mut e.hours_profile].into_iter().nth(i).unwrap() = next;
                    p.commit(true);
                }
                Act::Time(i) => {
                    let e = &mut p.cfg.extras;
                    let t = if i < 2 { &mut e.hours_from } else { &mut e.hours_to };
                    *t = (*t / 30 * 30 + if i % 2 == 0 { 1410 } else { 30 }) % 1440;
                    p.commit(true);
                }
                Act::Daily => {
                    let f = &mut p.cfg.extras.updates;
                    *f = !*f;
                    p.commit(true);
                }
                Act::Version if crate::update::SOURCE.is_none() => p.say(Err("Ta wersja nie ma jeszcze adresu aktualizacji".into())),
                Act::Version => {
                    let h = p.hwnd.0 as isize;
                    crate::update::check(true, move || unsafe { let _ = PostMessageW(Some(HWND(h as _)), CHECKED, WPARAM(0), LPARAM(0)); });
                    p.say(Ok("Sprawdzam, czy jest nowa wersja".into()));
                }
                Act::News | Act::Idea => {
                    p.tab = if act == Act::News { T_NEWS } else { T_IDEA };
                    p.focus = None;
                    p.enter();
                    p.paint();
                }
                Act::Choose(i) => {
                    let a = p.order[i].clone();
                    if p.picked.contains(&a) { p.picked.retain(|x| *x != a) } else { p.picked.push(a) }
                    p.paint();
                }
                Act::Group => p.make_group(),
                Act::Hello(3) => {
                    let r = setup::set_autostart(!p.autostart);
                    p.autostart = setup::autostart();
                    match r { Ok(()) => p.paint(), e => p.say(e.map(|_| String::new())) }
                }
                Act::Hello(i) => {
                    let f = [&mut p.cfg.hide_taskbar, &mut p.cfg.tools.clipboard, &mut p.cfg.extras.follow_windows_theme].into_iter().nth(i).unwrap();
                    *f = !*f;
                    p.commit(true);
                }
                Act::Offer(i) => {
                    let a = p.offer[i].clone();
                    let had = p.cfg.pinned.contains(&a);
                    // the order comes from the list, so unselecting and selecting again doesn't move anything
                    p.cfg.pinned = p.offer.iter().filter(|o| if **o == a { !had } else { p.cfg.pinned.contains(o) }).cloned().collect();
                    p.commit(true);
                }
                Act::City => {
                    p.cfg.extras.city = p.field(0).trim().to_string();
                    p.commit(true);
                }
                Act::Tool(i) => {
                    let on = p.cfg.tools.on(i);
                    *on = !*on;
                    p.commit(true);
                }
                Act::Key(i) => {
                    p.capture = Some(i);
                    p.note = String::new();
                    crate::with(|d| d.hotkeys(false));
                    p.paint();
                }
                Act::Lang(i) => {
                    p.cfg.language = LANGS[i].1.into();
                    p.commit(true);
                    unsafe { let _ = SetWindowTextW(p.hwnd, &lang::wide("Ustawienia Docko")); }
                }
                Act::Side(i) => {
                    p.cfg.edge = EDGES[i].1.into();
                    p.commit(true);
                }
                Act::CalKind(i) => {
                    let name = p.field(0);
                    p.source = i;
                    p.note.clear();
                    p.calendar_fields(&name);
                    p.paint();
                }
                Act::CalSwitch => {
                    p.all_days = !p.all_days;
                    p.paint();
                }
                Act::CalColor(i) => {
                    if let Some((a, ..)) = events::overview().get(i) {
                        events::next_color(&a.id);
                    }
                    p.paint();
                }
                Act::CalSync => {
                    events::sync_now();
                    p.say(Ok("Pobieram wydarzenia".into()));
                }
                Act::CalShow => {
                    let (x, y) = desktop::place(&p.cfg, p.scale);
                    p.cfg.desktop.push(Desk { widget: "@calendar".into(), x, y, scale: 1.0 });
                    p.commit(true);
                }
                Act::Smaller(i) | Act::Bigger(i) => {
                    let s = &mut p.cfg.desktop[i].scale;
                    *s = desktop::resized(*s, if act == Act::Bigger(i) { 1 } else { -1 });
                    p.commit(true);
                }
                Act::WidgetEdit(i) => {
                    let (id, mut w) = p.widgets[i].clone();
                    for t in [&mut w.name, &mut w.text, &mut w.caption] {
                        *t = tr(t).to_string();
                    }
                    p.open_editor(Some(id), w);
                    p.paint();
                }
                Act::WidgetNew => {
                    p.open_editor(None, Widget { icon: widgets::ICONS[7].into(), ..Default::default() });
                    p.paint();
                }
                Act::Glyph(i) => {
                    if let Some(e) = &mut p.edit {
                        e.icon = widgets::ICONS[i].into();
                    }
                    p.paint();
                }
                Act::Bar(i) => {
                    if let Some(e) = &mut p.edit {
                        e.bar = widgets::BARS[i].1.into();
                    }
                    p.paint();
                }
                Act::Var(i) => {
                    // data only makes sense in the text and caption
                    let f = p.fields[if [2, 3].contains(&p.last_field) { p.last_field } else { 1 }];
                    let t = HSTRING::from(widgets::VARS[i].0);
                    unsafe {
                        SendMessageW(f, 0x00C2 /* EM_REPLACESEL */, Some(WPARAM(1)), Some(LPARAM(t.as_ptr() as isize)));
                        let _ = SetFocus(Some(f));
                    }
                    p.paint();
                }
                Act::Cancel => {
                    p.edit = None;
                    p.note.clear();
                    p.enter();
                    p.paint();
                }
                Act::Save => {
                    let id = p.edit.as_ref().and_then(|e| e.id.clone());
                    let new = id.is_none();
                    match p.draft().ok_or_else(String::new).and_then(Widget::checked).and_then(|w| widgets::save(id.as_deref(), &w)) {
                        Ok(id) => {
                            p.edit = None;
                            p.enter();
                            if new {
                                p.put(id);
                            }
                            crate::with(|d| d.load_widgets());
                            p.commit(true);
                        }
                        Err(e) => p.say(Err(e)),
                    }
                }
                Act::ProfileSave => match profiles::create(&p.field(0), &p.cfg) {
                    Ok(c) => {
                        let name = c.profile.clone();
                        p.cfg = c;
                        p.commit(true);
                        p.enter();
                        if p.note.is_empty() {
                            p.say(Ok(format!("Profil „{name}” jest zapisany i włączony")));
                        }
                    }
                    Err(e) => p.say(Err(e)),
                },
                Act::Layout(i) => {
                    p.cfg.tools.zone_layout = zones::LAYOUTS[i].0.into();
                    p.commit(true);
                }
                Act::Find(i) => {
                    let f = p.cfg.tools.finds(i);
                    *f = !*f;
                    p.commit(true);
                }
                Act::ThemeSave => {
                    let name = p.field(0);
                    let r = themes::save(&name, &p.cfg).map(|_| format!("Zapisano szablon „{}”", name.trim()));
                    if r.is_ok() {
                        p.enter();
                    }
                    p.say(r);
                }
                Act::ThemeApply(i) => match themes::apply(&p.themes[i].1, &p.cfg) {
                    Ok(c) => p.restyle(c),
                    Err(e) => p.say(Err(e)),
                },
                Act::GalleryApply(i) => match themes::apply(&p.gallery[i].theme, &p.cfg) {
                    Ok(c) => p.restyle(c),
                    Err(e) => p.say(Err(e)),
                },
                Act::GalleryKeep(i) => {
                    let t = &p.gallery[i].theme;
                    let r = themes::keep(t).map(|_| format!("Dodano do Twoich szablonów: {}", t.name));
                    p.say(r);
                }
                Act::GalleryAgain => {
                    p.note.clear();
                    p.load_gallery(true);
                    p.paint();
                }
                Act::Gallery => {
                    p.tab = T_GALLERY;
                    p.note.clear();
                    p.enter();
                    p.paint();
                }
                Act::Undo => match themes::undo(&p.cfg) {
                    Ok(c) => {
                        p.cfg = c;
                        p.commit(true);
                    }
                    Err(e) => p.say(Err(e)),
                },
                Act::Style(i) => {
                    let c = styled(&p.cfg, &STYLES[i]);
                    p.restyle(c);
                }
                Act::Swatch(i, j) => {
                    *COLORS[i].1(&mut p.cfg) = COLORS[i].2[j].into();
                    p.commit(true);
                }
                Act::Place(i) => {
                    p.cfg.position = PLACES[i].1.into();
                    p.commit(true);
                }
                Act::Flag(i) => {
                    let f = FLAGS[i].2(&mut p.cfg);
                    *f = !*f;
                    p.commit(true);
                }
                Act::Up(i) | Act::Down(i) => {
                    let j = if act == Act::Up(i) { i - 1 } else { i + 1 };
                    if p.tab == T_WIDGETS {
                        // places given to the widgets on the dock change together with the list
                        let at = |p: &Panel, n: usize| p.cfg.pinned.iter().position(|k| k.strip_prefix("@widget|") == Some(&p.cfg.widgets[n]));
                        if let (Some(a), Some(b)) = (at(p, i), at(p, j)) {
                            p.cfg.pinned.swap(a, b);
                        }
                        p.cfg.widgets.swap(i, j);
                        p.commit(true);
                    } else {
                        let mut v = p.order.clone();
                        v.swap(i, j);
                        p.reorder(v);
                    }
                }
                Act::Remove(i) => {
                    if p.tab == T_WIDGETS {
                        if p.on_desk {
                            p.cfg.desktop.remove(i);
                        } else {
                            p.cfg.widgets.remove(i);
                        }
                        p.commit(true);
                    } else {
                        let a = p.order[i].clone();
                        if apps::builtin(&a) {
                            p.cfg.pinned.retain(|k| *k != a);
                            turn_off(&mut p.cfg, &a);
                            p.pins_changed();
                            return p.say(Ok("Wyłączone. Włączysz to znowu na karcie Elementy, Widżety, Dodatki albo Automatyka".into()));
                        }
                        if apps::members(&a).is_some() {
                            // nothing is lost: the apps return to the list separately
                            p.cfg.pinned = crate::split(&p.cfg.pinned, &a);
                            p.pins_changed();
                            return p.say(Ok("Grupa jest rozdzielona, programy wróciły na listę".into()));
                        }
                        p.cfg.pinned.retain(|k| *k != a);
                        p.cfg.icons.retain(|o| o.item != a);
                        p.pins_changed();
                    }
                }
                Act::Pin(i) => {
                    let a = p.open[i].clone();
                    p.cfg.pinned.push(a);
                    p.pins_changed();
                }
                _ => {}
            });
        }
    }
}

fn ask(hwnd: HWND, text: &str) -> bool {
    unsafe { MessageBoxW(Some(hwnd), &lang::wide(text), w!("Docko"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES }
}

/// A menu below a button: (text, whether it is the current choice)
fn drop_menu(hwnd: HWND, act: Act, rows: &[(String, bool)]) -> Option<usize> {
    let (x, y) = with(|p| p.controls.iter().find(|k| k.act == act).map(|k| (k.x * p.scale, (k.y + k.h) * p.scale)))??;
    unsafe {
        let m = CreatePopupMenu().ok()?;
        for (i, (t, on)) in rows.iter().enumerate() {
            let _ = AppendMenuW(m, if *on { MF_STRING | MF_CHECKED } else { MF_STRING }, i + 1, &HSTRING::from(t.replace('&', "&&")));
        }
        let mut p = POINT { x: x as i32, y: y as i32 };
        let _ = ClientToScreen(hwnd, &mut p);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD, p.x, p.y, None, hwnd, None).0;
        let _ = DestroyMenu(m);
        (cmd as usize).checked_sub(1)
    }
}

fn pick_font(hwnd: HWND, old: &str) -> Option<String> {
    let mut f = LOGFONTW { lfHeight: -16, ..Default::default() };
    for (a, b) in f.lfFaceName.iter_mut().take(31).zip(if old.is_empty() { "Segoe UI" } else { old }.encode_utf16()) {
        *a = b;
    }
    let mut c = CHOOSEFONTW { lStructSize: size_of::<CHOOSEFONTW>() as u32, hwndOwner: hwnd, lpLogFont: &mut f, Flags: CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT | CF_NOSIZESEL | CF_NOSTYLESEL | CF_NOSCRIPTSEL | CF_NOVERTFONTS, ..Default::default() };
    unsafe { ChooseFontW(&mut c) }.as_bool().then(|| apps::wide(&f.lfFaceName)).filter(|n| !n.is_empty())
}

/// The settings of one icon, opened from its menu on the dock
pub fn edit_icon(key: &str) {
    open();
    with(|p| {
        p.edit = None;
        p.open_icon(key, false)
    });
}

/// The menu of a theme: 1 = publish in the gallery, 2 = file, 0 = closed without choosing
fn share_menu(hwnd: HWND, i: usize) -> i32 {
    let Some(Some((x, y))) = with(|p| p.controls.iter().find(|k| k.act == Act::ThemeShare(i)).map(|k| (k.x * p.scale, (k.y + k.h) * p.scale))) else { return 0 };
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return 0 };
        for (i, t) in ["Opublikuj w galerii", "Zapisz jako plik"].into_iter().enumerate() {
            let _ = AppendMenuW(m, MF_STRING, i + 1, &lang::wide(t));
        }
        let mut p = POINT { x: x as i32, y: y as i32 };
        let _ = ClientToScreen(hwnd, &mut p);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD, p.x, p.y, None, hwnd, None).0;
        let _ = DestroyMenu(m);
        cmd
    }
}

fn share_file(hwnd: HWND, name: &str, v: &[Theme]) {
    if let Some(f) = pick_theme(hwnd, Some(name)) {
        let r = themes::export(&f, v).map(|_| format!("Gotowe, możesz wysłać plik: {}", f.file_name().unwrap_or_default().to_string_lossy()));
        with(|p| p.say(r));
    }
}

fn publish(hwnd: HWND, i: usize) {
    let Some(t) = with(|p| p.themes[i].1.clone()) else { return };
    if !ask(hwnd, &format!("Opublikować styl „{}” w galerii?\n\nOtworzy się formularz na GitHubie. Potrzebne jest konto, a styl, teksty widżetów i nazwa konta będą publiczne. Odnośniki do stron znikną z widżetów.\n\nStyl wyślesz dopiero w przeglądarce.", t.name)) {
        return;
    }
    let test = crate::with(|d| d.test) == Some(true);
    let r = themes::publish(&t).and_then(|(u, paste)| {
        if paste.as_ref().is_some_and(|t| !crate::tools::copy(t, test)) {
            return Err("Schowek jest zajęty. Spróbuj jeszcze raz".into());
        }
        if test { let _ = std::fs::write(widgets::folder("zgloszenie-test.txt"), &u); } else { crate::open(&u); }
        Ok(if paste.is_some() { "Styl jest w schowku. Wklej go w formularzu i zatwierdź" } else { "Zatwierdź zgłoszenie w przeglądarce" }.into())
    });
    with(|p| p.say(r));
}

fn pick_theme(hwnd: HWND, save: Option<&str>) -> Option<PathBuf> {
    pick_toml(hwnd, save, "Szablon docka", if save.is_some() { "Zapisz szablon do wysłania" } else { "Wczytaj szablon" })
}

/// Some(name) = a save window, None = an open window
fn pick_toml(hwnd: HWND, save: Option<&str>, kind: &str, title: &str) -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    for (b, c) in buf.iter_mut().zip(save.unwrap_or("").encode_utf16()) {
        *b = c;
    }
    let filter = HSTRING::from(format!("{}\0*.toml\0", tr(kind)));
    let title = lang::wide(title);
    let mut o = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrDefExt: w!("toml"),
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_NOCHANGEDIR | OFN_HIDEREADONLY | if save.is_some() { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST },
        ..Default::default()
    };
    let ok = unsafe { if save.is_some() { GetSaveFileNameW(&mut o) } else { GetOpenFileNameW(&mut o) } };
    ok.as_bool().then(|| apps::wide(&buf).into())
}

/// Keys in text fields; true = handled
pub fn field_key(m: &MSG) -> bool {
    if m.message != WM_KEYDOWN {
        return false;
    }
    let Some(Some((i, n, hwnd, editor, tab))) = with(|p| p.fields.iter().position(|f| *f == m.hwnd).map(|i| (i, p.fields.len(), p.hwnd, p.edit.is_some(), p.tab))) else { return false };
    match VIRTUAL_KEY(m.wParam.0 as u16) {
        // a field with many lines can't do this on its own
        VK_A if unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 && GetKeyState(VK_MENU.0 as i32) >= 0 } => unsafe { SendMessageW(m.hwnd, 0x00B1 /* EM_SETSEL */, Some(WPARAM(0)), Some(LPARAM(-1))); },
        VK_RETURN if [T_IDEA, T_ICON].contains(&tab) && i == 1 => return false,
        VK_RETURN if tab == T_ICON => run(hwnd, Act::OwnSave),
        VK_ESCAPE if tab == T_ICON => run(hwnd, Act::OwnCancel),
        VK_RETURN if tab == T_IDEA => { with(|p| unsafe { let _ = SetFocus(Some(p.fields[1])); }); }
        VK_TAB => {
            let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            let next = if back { i.checked_sub(1) } else { (i + 1 < n).then_some(i + 1) };
            with(|p| unsafe {
                match next {
                    Some(j) => {
                        let _ = SetFocus(Some(p.fields[j]));
                        SendMessageW(p.fields[j], 0x00B1 /* EM_SETSEL */, Some(WPARAM(0)), Some(LPARAM(-1)));
                        p.last_field = j;
                        p.paint();
                    }
                    // the buttons start after the last field
                    None => {
                        let _ = SetFocus(Some(p.hwnd));
                        p.focus = None;
                        p.move_focus(if back { -1 } else { 1 });
                    }
                }
            });
        }
        VK_RETURN => run(hwnd, if editor { Act::Save } else if tab == T_CAL { Act::CalConnect } else if tab == T_EXTRA { Act::City } else if tab == T_PROFILES { Act::ProfileSave } else if tab == T_APPS { Act::Group } else { Act::ThemeSave }),
        VK_ESCAPE if editor => run(hwnd, Act::Cancel),
        VK_ESCAPE => unsafe { let _ = SetFocus(Some(hwnd)); },
        _ => return false,
    }
    true
}

fn pick_color(hwnd: HWND, old: &str) -> Option<String> {
    thread_local!(static CUSTOM: RefCell<[COLORREF; 16]> = const { RefCell::new([COLORREF(0x00ffffff); 16]) });
    let swap = |c: u32| (c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff);
    let mut custom = CUSTOM.with(|c| *c.borrow());
    let mut cc = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: hwnd,
        rgbResult: COLORREF(swap(color(old, 0))),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_FULLOPEN | CC_RGBINIT,
        ..Default::default()
    };
    let ok = unsafe { ChooseColorW(&mut cc) }.as_bool();
    CUSTOM.with(|c| *c.borrow_mut() = custom);
    ok.then(|| format!("#{:06x}", swap(cc.rgbResult.0)))
}

fn pick_file(hwnd: HWND) -> Option<String> {
    pick(hwnd, "Programy i skróty", "*.exe;*.lnk", "Wybierz program")
}

fn pick(hwnd: HWND, kind: &str, mask: &str, title: &str) -> Option<String> {
    // only in a build made for testing: no window on the screen
    if let Some(f) = option_env!("DOCKO_BUILD_PICK") {
        return Some(f.into());
    }
    let (filter, title) = (HSTRING::from(format!("{}\0{mask}\0", tr(kind))), lang::wide(title));
    let (filter, title) = (PCWSTR(filter.as_ptr()), PCWSTR(title.as_ptr()));
    let mut buf = [0u16; 1024];
    let mut o = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter,
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrTitle: title,
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_NODEREFERENCELINKS | OFN_HIDEREADONLY,
        ..Default::default()
    };
    unsafe { GetOpenFileNameW(&mut o) }.as_bool().then(|| apps::wide(&buf))
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            if with(|p| p.canvas.blit(dc)).is_none() {
                crate::draw::blit_last(hwnd, dc);
            }
            let _ = EndPaint(hwnd, &ps);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => {
            with(|p| match p.drag {
                Some(i) => p.slide(i, point(lp, p.scale).0),
                None => {
                    let h = p.hit(lp).map(|k| k.act);
                    if h != p.hot {
                        p.hot = h;
                        p.paint();
                    }
                }
            });
        }
        WM_LBUTTONDOWN => {
            let act = with(|p| {
                p.focus = None;
                let k = p.hit(lp).map(|k| k.act);
                if let Some(Act::Slider(i)) = k {
                    p.drag = Some(i);
                    SetCapture(hwnd);
                    p.slide(i, point(lp, p.scale).0);
                }
                k
            });
            if let Some(Some(a)) = act {
                run(hwnd, a);
            }
        }
        WM_LBUTTONUP => {
            if with(|p| p.drag.is_some()).unwrap_or(false) {
                let _ = ReleaseCapture();
            }
        }
        // end of dragging, also an interrupted one: only now it is saved to disk
        WM_CAPTURECHANGED => {
            with(|p| {
                if p.drag.take().is_some() {
                    p.commit(true);
                }
            });
        }
        WM_MOUSEWHEEL => {
            with(|p| {
                if [T_WIDGETS, T_CAL, T_APPS, T_THEMES, T_PROFILES, T_NEWS, T_GALLERY].contains(&p.tab) {
                    // the list under the cursor, by whole rows
                    let mut m = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
                    let _ = ScreenToClient(hwnd, &mut m);
                    let k = (![T_NEWS, T_GALLERY].contains(&p.tab) && m.x as f32 / p.scale >= X2) as usize;
                    p.scroll[k] = ((p.scroll[k] - (wp.0 >> 16) as i16 as f32 / 120.0 * ROW) / ROW).round() * ROW;
                    p.paint();
                }
            });
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if with(|p| p.capture.is_some()) == Some(true) => { with(|p| p.captured(wp.0 as u32)); }
        // the update check finished
        CHECKED => { with(|p| { p.state = crate::update::state(); p.note.clear(); p.paint(); }); }
        LOADED => {
            with(|p| {
                p.loading = false;
                let new = gallery::read().unwrap_or_default();
                if p.tab == T_GALLERY {
                    p.gallery = new.style;
                    p.hot = None;
                    if !new.error.is_empty() {
                        return p.say(Err(new.error));
                    }
                }
                p.paint();
            });
        }
        WM_KILLFOCUS => { with(|p| p.stop_capture()); }
        WM_KEYDOWN => {
            match VIRTUAL_KEY(wp.0 as u16) {
                VK_TAB => { let d = if GetKeyState(VK_SHIFT.0 as i32) < 0 { -1 } else { 1 }; with(|p| p.move_focus(d)); }
                VK_UP | VK_DOWN if with(|p| [T_NEWS, T_GALLERY].contains(&p.tab) && p.focus.is_none()) == Some(true) => {
                    let d = if wp.0 as u16 == VK_UP.0 { -ROW } else { ROW };
                    with(|p| { p.scroll[0] += d; p.paint(); });
                }
                VK_LEFT | VK_DOWN => { with(|p| p.step(-1.0)); }
                VK_RIGHT | VK_UP => { with(|p| p.step(1.0)); }
                VK_SPACE | VK_RETURN => {
                    if let Some(Some(a)) = with(|p| p.focus.filter(|f| p.controls.iter().any(|k| k.act == *f))) {
                        run(hwnd, a);
                    }
                }
                VK_ESCAPE => { let _ = DestroyWindow(hwnd); }
                _ => {}
            }
        }
        WM_ACTIVATE if wp.0 & 0xffff != 0 => {
            let to = with(|p| p.fields.get(p.last_field).copied()).flatten().unwrap_or(hwnd);
            let _ = SetFocus(Some(to));
            // the file may have changed in Notepad, and the list of open apps in the background
            with(|p| {
                if let Some(c) = crate::with(|d| { d.refresh(); d.raw.clone() }) {
                    p.cfg = c;
                }
                match p.tab {
                    T_APPS => p.list(),
                    // files can be added to the folder by hand
                    T_WIDGETS if p.edit.is_none() => p.load_catalog(),
                    _ => {}
                }
                if !p.good {
                    p.note = error_note();
                }
                p.paint();
            });
        }
        WM_CTLCOLOREDIT => {
            let dc = HDC(wp.0 as _);
            SetTextColor(dc, COLORREF(0x00f5eeeb));
            SetBkColor(dc, COLORREF(0x00423834));
            SetDCBrushColor(dc, COLORREF(0x00423834));
            return LRESULT(GetStockObject(DC_BRUSH).0 as isize);
        }
        WM_COMMAND => {
            let code = (wp.0 >> 16) as u32;
            with(|p| {
                if code == EN_SETFOCUS {
                    p.last_field = p.fields.iter().position(|f| f.0 as isize == lp.0).unwrap_or(0);
                }
                if [EN_SETFOCUS, EN_CHANGE].contains(&code) {
                    p.paint();
                }
            });
        }
        // the clock and open apps in the preview
        WM_TIMER => {
            with(|p| {
                let live = p.tab == T_WIDGETS && crate::with(|d| d.sys.update()).unwrap_or(false);
                let cal = p.tab == T_CAL && events::version() != p.cal_seen;
                if live || cal || crate::with(|d| d.drawn.get()) != p.seen {
                    p.paint();
                }
            });
        }
        WM_NCDESTROY => {
            crate::with(|d| d.hotkeys(true));
            PANEL.with(|p| {
                if let Ok(mut p) = p.try_borrow_mut() {
                    if let Some(p) = p.as_ref() {
                        let _ = DeleteObject(p.font.into());
                    }
                    *p = None;
                }
            });
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

fn error_note() -> String {
    match crate::with(|d| d.error.is_some()) {
        Some(true) => "W pliku ustawień jest błąd. Zmiana tutaj go naprawi, a stary plik zostanie jako dock-bledny.toml.".into(),
        _ => String::new(),
    }
}

pub fn register(module: HINSTANCE) {
    unsafe {
        let c = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: w!("DockUstawienia"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), hIcon: LoadIconW(Some(module), PCWSTR(1 as _)).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&c);
    }
}

/// Settings on the page for connecting calendars
pub fn open_calendars() {
    open();
    with(|p| {
        p.tab = T_CAL;
        p.scroll = [0.0; 2];
        p.edit = None;
        p.enter();
        p.paint();
    });
}

pub fn open() {
    if let Some(h) = with(|p| p.hwnd) {
        unsafe { let _ = SetForegroundWindow(h); }
        return;
    }
    let Some((cfg, scale, test)) = crate::with(|d| (d.raw.clone(), d.scale, d.test)) else { return };
    unsafe {
        let style = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        // on a small screen the window shrinks to fit
        let a = crate::work_area();
        let scale = scale.min((a.right - a.left) as f32 / (W + 40.0)).min((a.bottom - a.top) as f32 / (H + 60.0));
        let (w, h) = ((W * scale) as i32, (H * scale) as i32);
        let mut r = RECT { left: 0, top: 0, right: w, bottom: h };
        let _ = AdjustWindowRectEx(&mut r, style, false, WINDOW_EX_STYLE(0));
        let (ww, wh) = (r.right - r.left, r.bottom - r.top);
        let y = if test { -9000 } else { ((a.top + a.bottom - wh) / 2 - 30).max(a.top) };
        let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("DockUstawienia"), &lang::wide("Ustawienia Docko"), style, (a.left + a.right - ww) / 2, y, ww, wh, None, None, None, None) else { return };
        let dark = BOOL_TRUE;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let caption = COLORREF(0x001e1917);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &caption as *const _ as _, 4);
        PANEL.with(|p| {
            *p.borrow_mut() = Some(Panel {
                hwnd, cfg, tab: 0, scale, canvas: Canvas::new(w, h), wall: wallpaper((PREVIEW.2 * scale) as i32, (PREVIEW.3 * scale) as i32), seen: None, capture: None, controls: vec![], hot: None, focus: None, drag: None, scroll: [0.0; 2], news: vec![], state: crate::update::state(),
                order: vec![], own: None, open: vec![], icons: HashMap::new(), names: HashMap::new(), note: error_note(), good: false, widgets: vec![], themes: vec![], gallery: vec![], loading: false, profiles: vec![], picked: vec![], offer: vec![], edit: None, on_desk: false, source: 0, all_days: false, autostart: setup::autostart(), cal_seen: 0, fields: vec![], last_field: 0,
                font: CreateFontW((-13.5 * scale) as i32, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI")),
            })
        });
        with(|p| p.paint());
        SetTimer(Some(hwnd), 1, 1000, None);
        let _ = ShowWindow(hwnd, if test { SW_SHOWNOACTIVATE } else { SW_SHOW });
        if !test {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}
const BOOL_TRUE: i32 = 1;

/// Wallpaper cropped for the preview. The shell makes the thumbnail, so a large file never gets into the dock's memory.
fn wallpaper(w: i32, h: i32) -> Canvas {
    let c = Canvas::new(w, h);
    c.fill(-2.0, -2.0, w as f32 + 4.0, h as f32 + 4.0, 0.0, 0xff39455c);
    let mut buf = [0u16; 1024];
    unsafe { let _ = SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr() as _), Default::default()); }
    let path = apps::wide(&buf);
    if let Some(t) = (!path.is_empty()).then(|| apps::thumbnail(&path, w)).flatten() {
        let (iw, ih) = (t.0 as f32, t.1 as f32);
        let k = (w as f32 / iw).max(h as f32 / ih);
        c.image_rect(&Image::new(t), (w as f32 - iw * k) / 2.0, (h as f32 - ih * k) * 0.6, iw * k, ih * k);
    }
    c
}

/// The settings window or its dialog (color, file) is in front. Open somewhere in the background doesn't count.
/// A busy settings window is doing something right now, so it is in use.
pub fn in_front() -> bool {
    PANEL.with(|p| p.try_borrow().map_or(true, |p| p.as_ref().is_some_and(|p| unsafe { GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) } == p.hwnd)))
}

/// Icons were rearranged on the dock while the settings window is open
/// The profile was switched; the settings window may be open
pub fn changed(c: Config) {
    with(|p| {
        p.cfg = c;
        p.edit = None;
        if p.tab == T_ICON {
            p.tab = T_APPS;
        }
        p.own = None;
        p.scroll = [0.0; 2];
        p.note = String::new();
        p.enter();
        p.paint();
    });
}

pub fn pins_moved(list: Vec<String>) {
    with(|p| {
        p.cfg.pinned = list;
        if p.tab == T_APPS {
            p.list();
        }
        p.paint();
    });
}

/// A widget was moved or changed on the desktop while the settings window is open
pub fn desktop_changed(list: Vec<Desk>) {
    with(|p| {
        p.cfg.desktop = list;
        p.paint();
    });
}

/// For checking the look: saves a picture of every tab (without system text fields).
pub fn snapshot(path: &str) {
    for i in 0..=T_ICON + 1 {
        with(|p| {
            p.tab = i.min(T_ICON);
            if i > T_ICON {
                // the widget editor
                p.own = None;
                p.tab = T_WIDGETS;
                p.enter();
                p.open_editor(None, Widget { name: tr("Sieć").into(), icon: "E839".into(), text: "{net_down}".into(), caption: "{net_up}".into(), chart: "net_down".into(), ..Default::default() });
                p.paint();
                return p.canvas.save_png(&format!("{path}-{i}.png"));
            }
            if i == T_ICON {
                let key = p.cfg.icons.first().map_or("@bin".into(), |o| o.item.clone());
                p.own = Some((p.cfg.own(&key).cloned().unwrap_or(Own { item: key, ..Default::default() }), false));
            }
            if i == T_HELLO {
                p.greet();
            }
            p.enter();
            p.paint();
            p.canvas.save_png(&format!("{path}-{i}.png"));
        });
    }
}

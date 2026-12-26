//! Okno ustawień, rysowane tym samym kodem co dock. Każda zmiana od razu widać na docku.
use crate::{profiles, zones};
use crate::apps::{self, same_app};
use crate::config::{self, color, ink, Config, Desk, Extras};
use crate::desktop;
use crate::draw::{Canvas, Image};
use crate::events::{self, Account, Kind};
use crate::fetch;
use crate::lang::{self, tr};
use crate::setup;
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
/// podgląd docka
const PREVIEW: (f32, f32, f32, f32) = (X, 16.0, CW, 190.0);
const TITLE: f32 = 214.0;
const TOP: f32 = 240.0;
const COL: f32 = (CW - 12.0) / 2.0;
const X2: f32 = X + COL + 12.0;
const ROWS: f32 = 382.0;
const LINE: f32 = 40.0;
const ROW: f32 = 44.0;
/// wiersz na karcie Elementy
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
/// (nazwa, od, do, krok, jednostka, odczyt, zapis); dwa pierwsze w lewej karcie, reszta w prawej
const SLIDERS: [(&str, f32, f32, f32, &str, Get, Set); 7] = [
    ("Krycie tła", 0.0, 100.0, 1.0, "%", |c| c.krycie as f32, |c, v| c.krycie = v as u32),
    ("Zaokrąglenie", 0.0, 100.0, 1.0, "px", |c| c.zaokraglenie, |c, v| c.zaokraglenie = v),
    ("Rozmiar ikon", 16.0, 128.0, 2.0, "px", |c| c.wielkosc_ikon, |c, v| c.wielkosc_ikon = v),
    ("Odstęp ikon", 0.0, 64.0, 1.0, "px", |c| c.odstep, |c, v| c.odstep = v),
    ("Margines", 0.0, 64.0, 1.0, "px", |c| c.margines, |c, v| c.margines = v),
    ("Od dołu ekranu", 0.0, 100.0, 1.0, "px", |c| c.od_dolu as f32, |c, v| c.od_dolu = v as i32),
    ("Powiększenie", 100.0, 200.0, 5.0, "%", |c| (c.powiekszenie * 100.0).round(), |c, v| c.powiekszenie = v / 100.0),
];
const COLORS: [(&str, fn(&mut Config) -> &mut String, [&str; 6]); 4] = [
    ("Akcent", |c| &mut c.akcent, ["#4ca0ff", "#a78bfa", "#f58fb8", "#7ccf8f", "#4fc4c4", "#dcb98a"]),
    ("Tło", |c| &mut c.tlo, ["#1e2026", "#000000", "#14213d", "#2d1b36", "#1d2b24", "#f2f3f5"]),
    ("Obwódka", |c| &mut c.obwodka, ["#4a4e5a", "#000000", "#ffffff", "#4ca0ff", "#a78bfa", "#dcb98a"]),
    ("Tekst", |c| &mut c.tekst, ["#ebeef5", "#ffffff", "#14161a", "#ffd9a0", "#b8d8ff", "#c8f0d0"]),
];
/// Gotowe kształty; kolorów i programów nie ruszają.
struct Style {
    name: &'static str,
    note: &'static str,
    /// ikony, odstęp, margines, zaokrąglenie, powiększenie
    size: [f32; 5],
    bottom: i32,
    alpha: u32,
    /// górny pasek z zegarem i widżetami, fala ikon na docku
    mac: bool,
}
const STYLES: [Style; 4] = [
    Style { name: "Wyspa", note: "Nad dolną krawędzią", size: [40.0, 12.0, 10.0, 18.0, 1.25], bottom: 8, alpha: 84, mac: false },
    Style { name: "Przy krawędzi", note: "Niski, bez odstępu", size: [32.0, 10.0, 6.0, 0.0, 1.0], bottom: 0, alpha: 96, mac: false },
    Style { name: "Szkło", note: "Duży i przezroczysty", size: [48.0, 14.0, 14.0, 28.0, 1.4], bottom: 14, alpha: 35, mac: false },
    Style { name: "macOS", note: "Pasek u góry, dock na dole", size: [48.0, 8.0, 8.0, 20.0, 1.5], bottom: 6, alpha: 55, mac: true },
];
fn styled(c: &Config, s: &Style) -> Config {
    let [wielkosc_ikon, odstep, margines, zaokraglenie, powiekszenie] = s.size;
    // zegar wraca na dock tylko wtedy, gdy znika górny pasek
    let zegar = !s.mac && (c.zegar || c.gorny_pasek);
    Config { wielkosc_ikon, odstep, margines, zaokraglenie, powiekszenie, od_dolu: s.bottom, krycie: s.alpha, gorny_pasek: s.mac, widzety_u_gory: s.mac, fala: s.mac, zegar, ..c.clone() }
}
const PLACES: [(&str, &str); 3] = [("Lewo", "left"), ("Środek", "center"), ("Prawo", "right")];
const FLAGS: [(&str, &str, fn(&mut Config) -> &mut bool); 10] = [
    ("Chowaj pasek Windows", "Wraca po zamknięciu docka", |c| &mut c.chowaj_pasek),
    ("Zwijaj dock przy oknie na cały pulpit", "Wraca po najechaniu myszą na dół ekranu", |c| &mut c.chowaj_dock),
    ("Pokazuj otwarte programy", "Także te, które nie są przypięte", |c| &mut c.otwarte_okna),
    ("Ikona Docko", "Otwiera ustawienia; prawy przycisk pokazuje menu", |c| &mut c.ikona_docko),
    ("Ikona Windows", "Zablokuj, uśpij, zamknij, uruchom ponownie; prawy przycisk otwiera menu Start", |c| &mut c.ikona_windows),
    ("Górny pasek", "Jak w macOS: nazwa programu, wyszukiwanie, szybkie ustawienia i zegar", |c| &mut c.gorny_pasek),
    ("Widżety na górnym pasku", "Zamiast na docku; działa, gdy górny pasek jest włączony", |c| &mut c.widzety_u_gory),
    ("Fala ikon", "Pod kursorem rosną też sąsiednie ikony", |c| &mut c.fala),
    ("Zegar", "Godzina po prawej stronie docka", |c| &mut c.zegar),
    ("Data", "Dzień tygodnia i data pod zegarem", |c| &mut c.data),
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
/// ekran powitalny; nie ma go na liście kart
const T_HELLO: usize = TABS.len();
const CHECKED: u32 = WM_APP + 1;
/// Lista zmian (Patch notes)
const T_NEWS: usize = T_HELLO + 1;
/// Zgłaszanie pomysłu na GitHubie
const T_IDEA: usize = T_NEWS + 1;
const NEWS: f32 = 26.0;
const NEWS_ROWS: usize = 14;
/// wysokość pola z opisem pomysłu
const IDEA_H: f32 = 206.0;
/// Karta Narzędzia: (ikona, nazwa, opis); pierwsze KEYS mają skrót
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
/// Karta Automatyka: sześć przełączników po lewej, dwa po prawej
const AUTO: [(&str, &str, fn(&mut Extras) -> &mut bool); 7] = [
    ("Jasny i ciemny motyw", "Kolory docka zmieniają się razem z Windows", |e| &mut e.motyw),
    ("Liczniki na ikonach", "Liczba z tytułu okna albo kropka, gdy program woła", |e| &mut e.liczniki),
    ("Minutnik", "Ikona na docku; kółko myszy zmienia minuty", |e| &mut e.minutnik),
    ("Układ okien", "Ikona otwiera i rozstawia zapamiętane programy", |e| &mut e.uklad_okien),
    ("Układ okien razem z profilem", "Zmiana profilu rozstawia jego okna", |e| &mut e.uklad_z_profilem),
    ("Profil w czasie gry", "Gry ze Steam, Epic, Xbox, GOG i pełnoekranowe", |e| &mut e.auto_gry),
    ("Profil o wybranej porze", "Na przykład praca od 8:00 do 16:00", |e| &mut e.auto_godziny),
];
/// (wiersz w prawej karcie, nazwa) list wyboru; pierwsza jest w lewej
const CHOICES: [(f32, &str); 3] = [(5.0, "Dodatkowy monitor"), (1.0, "Włącz profil"), (3.0, "Włącz profil")];
/// szybkie wybory na ekranie powitalnym
const HELLO: [&str; 4] = ["Bez paska Windows", "Historia schowka", "Motyw jak w Windows", "Start z Windows"];
/// co jeszcze pokazuje szukajka
const FINDS: [&str; 3] = ["Obliczenia", "Pliki", "Polecenia"];
/// Karta Dodatki: siedem przełączników w lewej karcie, reszta w prawej. None = start z Windows, zapisany w systemie.
type Switch = Option<fn(&mut Extras) -> &mut bool>;
const EXTRAS: [(&str, &str, Switch); 13] = [
    ("Uruchamiaj razem z Windows", "Docko startuje po zalogowaniu", None),
    ("Podgląd okien", "Miniatury po najechaniu na ikonę", Some(|e| &mut e.podglad_okien)),
    ("Przeciąganie ikon", "Zmienia kolejność i przypina programy", Some(|e| &mut e.przeciaganie)),
    ("Lista plików folderu", "Klik w folder na docku rozwija pliki", Some(|e| &mut e.lista_folderu)),
    ("Skrót Ctrl+Alt+D", "Wysuwa zwinięty dock", Some(|e| &mut e.skrot)),
    ("Przypomnienia", "Przed wydarzeniem z podpiętych kalendarzy", Some(|e| &mut e.przypomnienia)),
    ("Dock na każdym monitorze", "Każdy dodatkowy zajmuje osobno pamięć", Some(|e| &mut e.drugi_monitor)),
    ("Ikony obok zegara", "Przycisk pokazuje na chwilę pasek Windows", Some(|e| &mut e.ikony_zegara)),
    ("Kosz", "Prawy przycisk myszy opróżnia", Some(|e| &mut e.kosz)),
    ("Muzyka", "Tytuł, pauza i następny utwór", Some(|e| &mut e.muzyka)),
    ("Głośność", "Kółko zmienia, klik wycisza", Some(|e| &mut e.glosnosc)),
    ("Najbliższe wydarzenie", "Z podpiętych kalendarzy", Some(|e| &mut e.wydarzenie)),
    ("Pogoda", "Wpisane miasto trafia do Open-Meteo.com", Some(|e| &mut e.pogoda)),
];
const EDGES: [(&str, &str); 3] = [("Dół", "bottom"), ("Lewa", "left"), ("Prawa", "right")];
/// Rodzaj kalendarza: co wpisać i gdzie to znaleźć
struct Source {
    kind: Kind,
    name: &'static str,
    /// pola po nazwie
    fields: &'static [&'static str],
    help: [&'static str; 3],
    page: &'static str,
}
const SOURCES: [Source; 6] = [
    Source { kind: Kind::Icloud, name: "iCloud", fields: &["Apple ID", "Hasło"], page: "https://account.apple.com/account/manage", help: ["Potrzebne jest hasło do aplikacji, nie zwykłe hasło Apple ID.", "Na stronie Apple: Logowanie i ochrona, potem", "Hasła do aplikacji."] },
    Source { kind: Kind::Google, name: "Google", fields: &["Link"], page: "https://calendar.google.com/calendar/u/0/r/settings", help: ["W ustawieniach Kalendarza Google wybierz swój kalendarz,", "potem Integrowanie kalendarza i skopiuj", "Tajny adres w formacie iCal."] },
    Source { kind: Kind::Outlook, name: "Outlook", fields: &["Link"], page: "https://outlook.live.com/calendar/0/options/calendar/SharedCalendars", help: ["W ustawieniach Outlooka: Kalendarz, Udostępnione kalendarze,", "Opublikuj kalendarz. Skopiuj link ICS.", "Każdy, kto zna ten link, widzi kalendarz."] },
    Source { kind: Kind::Caldav, name: "Nextcloud, inne", fields: &["Serwer", "Login", "Hasło"], page: "", help: ["Dowolny serwer CalDAV: Nextcloud, Fastmail, Synology i inne.", "Najlepiej utwórz na nim osobne hasło do aplikacji.", ""] },
    Source { kind: Kind::Link, name: "Inny link", fields: &["Link"], page: "", help: ["Link do pliku .ics, zaczyna się od https:// albo webcal://", "Na przykład plan zajęć, mecze albo święta.", ""] },
    Source { kind: Kind::Plik, name: "Plik", fields: &[], page: "", help: ["Plik .ics z dysku. Zostaje na swoim miejscu,", "a dock odczytuje go od nowa co 15 minut.", ""] },
];
/// pola kreatora widżetu
const FIELDS: [(&str, i32); 4] = [("Nazwa", 40), ("Tekst", 80), ("Podpis", 80), ("Odnośnik", 300)];
const LANGS: [(&str, &str); 2] = [("English", "en"), ("Polski", "pl")];
const ACTIONS: [(&str, &str, &str, Act); 4] = [
    ("Aktualizacje", "Raz dziennie sprawdza i pyta przed instalacją", "", Act::Daily),
    ("Domyślny wygląd", "Przywraca kolory, rozmiary i elementy. Programy i widżety zostają", "Przywróć", Act::Reset),
    ("Plik ustawień", "dock.toml, dla osób, które wolą edytować tekst", "Otwórz", Act::File),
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
    /// 0 = dock, 1 = pulpit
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
    CalKind(usize),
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
    /// skrót narzędzia
    Key(usize),
    /// układ stref
    Layout(usize),
    Find(usize),
    ProfileSave,
    ProfileUse(usize),
    ProfileDelete(usize),
    AddFolder,
    /// program zaznaczony do grupy
    Choose(usize),
    Group,
    Auto(usize),
    /// następna możliwość z listy
    Choice(usize),
    /// 0, 1 = początek wcześniej, później; 2, 3 = koniec
    Time(usize),
    Daily,
    News,
    /// wersja i stan aktualizacji na dole menu
    Version,
    Site,
    Idea,
    IdeaSend,
    Hello(usize),
    Offer(usize),
    Done,
}

/// Kreator: nowy widżet albo zmiana istniejącego (id)
struct Edit {
    id: Option<String>,
    icon: String,
    bar: String,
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
    /// tapeta przycięta do podglądu
    wall: Canvas,
    /// które rysowanie docka jest na podglądzie
    seen: Option<u32>,
    /// narzędzie, które czeka na nowy skrót
    capture: Option<usize>,
    controls: Vec<Control>,
    hot: Option<Act>,
    /// element wybrany klawiaturą
    focus: Option<Act>,
    drag: Option<usize>,
    /// przewinięcie list: przypięte, otwarte
    scroll: [f32; 2],
    news: Vec<(bool, String)>,
    /// stan aktualizacji i czy czeka nowa wersja
    state: (String, bool),
    /// otwarte programy, które można przypiąć
    open: Vec<String>,
    icons: HashMap<String, Option<Image>>,
    names: HashMap<String, String>,
    note: String,
    /// komunikat o powodzeniu, nie błąd
    good: bool,
    widgets: Vec<(String, Widget)>,
    themes: Vec<(PathBuf, Theme)>,
    profiles: Vec<String>,
    /// zaznaczone przypięte programy
    picked: Vec<String>,
    /// programy zaproponowane na ekranie powitalnym
    offer: Vec<String>,
    edit: Option<Edit>,
    /// karta Widżety pokazuje pulpit zamiast docka
    on_desk: bool,
    /// wybrany rodzaj na karcie Kalendarze (numer w SOURCES)
    source: usize,
    autostart: bool,
    /// stan kalendarzy, który jest narysowany
    cal_seen: u32,
    /// systemowe pola tekstowe bieżącego widoku
    fields: Vec<HWND>,
    /// pole, do którego trafiają wstawiane dane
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
                    add(Act::Bar(i), X + 84.0 + i as f32 * 57.0, TOP + 4.0 * ROW + 8.0, 54.0, 28.0);
                }
                for i in 0..10 {
                    add(Act::Var(i), X + (i % 5) as f32 * 76.5, TOP + 252.0 + (i / 5) as f32 * 34.0, 72.0, 28.0);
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
                // skrót przed wierszem, bo leży na nim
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
                for i in 0..SOURCES.len() {
                    add(Act::CalKind(i), X + (i % 3) as f32 * 127.0, TOP + (i / 3) as f32 * 36.0, 124.0, 30.0);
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
                let shown = self.cfg.pulpit.iter().any(|d| d.widzet == "@calendar");
                add(if shown { Act::CalSync } else { Act::CalShow }, X2, TOP + VIEW + 14.0, COL, 38.0);
            }
            T_PROFILES => {
                add(Act::ProfileSave, X + COL - 98.0, TOP + 12.0, 86.0, 32.0);
                let n = self.profiles.len();
                self.scroll[1] = self.scroll[1].clamp(0.0, (n as f32 * ROW - VIEW).max(0.0));
                for i in 0..n {
                    // bieżącego nie da się usunąć, więc układ docka nigdy nie ginie
                    if let Some(y) = row_y(i, self.scroll[1]).filter(|_| self.profiles[i] != self.cfg.profil) {
                        add(Act::ProfileUse(i), X2 + COL - 134.0, y + 7.0, 82.0, 30.0);
                        add(Act::ProfileDelete(i), X2 + COL - 44.0, y + 6.0, 32.0, 32.0);
                    }
                }
            }
            T_THEMES => {
                add(Act::ThemeSave, X + COL - 98.0, TOP + 12.0, 86.0, 32.0);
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
                let n = [self.cfg.przypiete.len(), self.open.len()];
                for k in 0..2 {
                    self.scroll[k] = self.scroll[k].clamp(0.0, (n[k] as f32 * ROW - VIEW).max(0.0));
                }
                for i in 0..n[0] {
                    if let Some(y) = row_y(i, self.scroll[0]) {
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
                add(Act::AddFolder, X + 195.0, TOP + VIEW + 14.0, 183.0, 38.0);
                add(Act::Group, X2 + COL - 130.0, TOP + VIEW + 17.0, 130.0, 32.0);
                for i in 0..n[0] {
                    if let Some(y) = row_y(i, self.scroll[0]) {
                        add(Act::Choose(i), X, y, COL - 116.0, ROW);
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
                    add(Act::Lang(i), X + CW - 194.0 + i as f32 * 92.0, TOP + 14.0, 88.0, 30.0);
                }
                for (i, a) in ACTIONS.iter().enumerate() {
                    let y = TOP + (i + 1) as f32 * 58.0;
                    if a.3 == Act::Daily {
                        add(a.3, X + CW - 56.0, y + 17.5, 42.0, 23.0);
                    } else {
                        add(a.3, X + CW - 116.0, y + 13.0, 102.0, 32.0);
                    }
                }
            }
        }
        self.controls = v;
    }

    /// widżety, których nie ma na docku (numery w self.widgets)
    fn free_widgets(&self) -> Vec<usize> {
        let used = self.used();
        // wbudowane, np. kalendarz, mieszczą się tylko na pulpicie
        (0..self.widgets.len()).filter(|i| !used.contains(&self.widgets[*i].0) && (self.on_desk || !self.widgets[*i].0.starts_with('@'))).collect()
    }

    fn used(&self) -> Vec<String> {
        if self.on_desk { self.cfg.pulpit.iter().map(|d| d.widzet.clone()).collect() } else { self.cfg.widzety.clone() }
    }

    fn load_catalog(&mut self) {
        self.widgets = desktop::builtin().into_iter().chain(widgets::all()).collect();
    }

    fn put(&mut self, id: String) {
        if self.on_desk {
            let (x, y) = desktop::place(&self.cfg, self.scale);
            self.cfg.pulpit.push(Desk { widzet: id, x, y, skala: 1.0 });
        } else {
            self.cfg.widzety.push(id);
        }
    }

    /// Wczytuje dane potrzebne na karcie i ustawia jej pola.
    fn enter(&mut self) {
        match self.tab {
            T_APPS => self.list(),
            T_WIDGETS => self.load_catalog(),
            T_THEMES => self.themes = themes::list(),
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
            let city = self.cfg.dodatki.miasto.clone();
            self.set_fields(&[((X2 + 78.0, TOP + 6.0 * ROW + 13.0, COL - 180.0), 60, &city)]);
        } else if self.tab == T_IDEA {
            self.set_fields(&[((X + 24.0, TOP + 40.0, CW - 48.0), 100, ""), ((X + 24.0, TOP + 108.0, CW - 48.0), 1500, "")]);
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
                // opis pomysłu ma wiele wierszy
                let tall = self.tab == T_IDEA && self.fields.len() == 1;
                let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(if tall { ES_MULTILINE | ES_WANTRETURN | ES_AUTOVSCROLL } else { ES_AUTOHSCROLL } as u32);
                let h = if tall { IDEA_H - 16.0 } else { 20.0 };
                let Ok(f) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), &HSTRING::from(*text), style, (x * s) as i32, (y * s) as i32, (w * s) as i32, (h * s) as i32, Some(self.hwnd), None, None, None) else { continue };
                SendMessageW(f, WM_SETFONT, Some(WPARAM(self.font.0 as usize)), Some(LPARAM(1)));
                SendMessageW(f, 0x00C5 /* EM_LIMITTEXT */, Some(WPARAM(*limit as usize)), None);
                self.fields.push(f);
            }
            self.last_field = 0;
            let _ = SetFocus(Some(self.fields.first().copied().unwrap_or(self.hwnd)));
        }
    }

    /// Pola do podpięcia wybranego rodzaju kalendarza
    fn calendar_fields(&mut self, name: &str) {
        let f = SOURCES[self.source].fields;
        let v: Vec<_> = (0..=f.len()).map(|i| ((X + 92.0, TOP + 89.0 + i as f32 * ROW, COL - 112.0), if i == 0 { 40 } else { 1000 }, if i == 0 { name } else { "" })).collect();
        self.set_fields(&v);
        if let Some(i) = f.iter().position(|n| *n == "Hasło") {
            unsafe { SendMessageW(self.fields[i + 1], 0x00CC /* EM_SETPASSWORDCHAR */, Some(WPARAM(0x25cf)), None); }
        }
    }

    /// Konto z tego, co wpisano, i jego hasło albo tajny link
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
        let a = Account { id: String::new(), rodzaj: s.kind, nazwa: if name.is_empty() { s.name.into() } else { name }, kolor: String::new(), serwer: server, uzytkownik: get("Apple ID") + &get("Login"), plik: String::new() };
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
        let mut b = [0u16; 2048];
        self.fields.get(i).map(|f| unsafe { GetWindowTextW(*f, &mut b) });
        apps::wide(&b)
    }

    fn open_editor(&mut self, id: Option<String>, w: Widget) {
        let texts = [&w.nazwa, &w.tekst, &w.opis, &w.klik];
        let v: Vec<_> = (0..4).map(|i| ((X + 92.0, TOP + i as f32 * ROW + 13.0, COL - 112.0), FIELDS[i].1, texts[i].as_str())).collect();
        self.set_fields(&v);
        self.edit = Some(Edit { id, icon: w.ikona, bar: w.pasek });
    }

    /// Widżet z tego, co wpisano w kreatorze
    fn draft(&self) -> Option<Widget> {
        let e = self.edit.as_ref()?;
        Some(Widget { nazwa: self.field(0), tekst: self.field(1), opis: self.field(2), klik: self.field(3), ikona: e.icon.clone(), pasek: e.bar.clone() })
    }

    fn say(&mut self, r: Result<String, String>) {
        self.good = r.is_ok();
        self.note = r.unwrap_or_else(|e| e);
        self.paint();
    }

    fn list(&mut self) {
        let windows = apps::windows(&[]);
        let pins: Vec<_> = self.cfg.przypiete.iter().map(|p| apps::pin(p)).collect();
        self.open.clear();
        for w in windows {
            if !pins.iter().any(|p| p.has(&w.app)) && !self.open.iter().any(|o| same_app(o, &w.app)) {
                self.open.push(w.app);
            }
        }
        // małe wersje ikon bywają zniekształcone, więc zmniejszamy większą
        let size = (28.0 * self.scale).max(48.0) as i32;
        for p in self.cfg.przypiete.iter().chain(&self.open) {
            self.icons.entry(p.clone()).or_insert_with(|| apps::icon(p, size).map(Image::new));
            self.names.entry(p.clone()).or_insert_with(|| apps::name(p));
        }
    }

    fn paint(&mut self) {
        self.layout();
        self.seen = crate::with(|d| d.drawn.get());
        self.cal_seen = events::version();
        let (c, s) = (&self.canvas, self.scale);
        let accent = color(&self.cfg.akcent, 255);
        let fill = |x: f32, y: f32, w: f32, h: f32, r: f32, col: u32| c.fill(x * s, y * s, w * s, h * s, r * s, col);
        let line = |x: f32, y: f32, w: f32, h: f32, r: f32, col: u32, t: f32| c.outline(x * s, y * s, w * s, h * s, r * s, col, t * s);
        // `raw` pokazuje nazwy od użytkownika, `label` tłumaczy teksty programu
        let raw = |t: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, col: u32| c.label(t, x * s, y * s, w * s, h * s, size * s, bold, col);
        let label = |t: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, col: u32| c.label(tr(t), x * s, y * s, w * s, h * s, size * s, bold, col);
        let center = |t: &str, k: &Control, size: f32, bold: bool, col: u32| {
            c.text(tr(t), k.x * s, k.y * s, k.w * s, k.h * s, size * s, bold, col, true);
        };
        // karta z wierszami oddzielonymi kreską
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
        // tło pola tekstowego; samo pole rysuje Windows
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
            T_PARTS => {
                title("Elementy docka", X, TITLE);
                card(X, TOP, CW, FLAGS.len(), PART);
            }
            T_WIDGETS if self.edit.is_some() => {
                title(if self.edit.as_ref().is_some_and(|e| e.id.is_some()) { "Zmień widżet" } else { "Nowy widżet" }, X, TITLE);
                card(X, TOP, COL, 5, ROW);
                for (i, f) in FIELDS.iter().enumerate() {
                    let y = TOP + i as f32 * ROW;
                    label(f.0, X + 12.0, y, 76.0, ROW, 13.0, true, TEXT);
                    field(i, X + 84.0, y + 6.0, COL - 96.0);
                }
                label("Pasek", X + 12.0, TOP + 4.0 * ROW, 76.0, ROW, 13.0, true, TEXT);
                title("Wstaw dane, które same się odświeżają", X, TOP + 5.0 * ROW + 6.0);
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
                    fill(x, TOP + 16.0, bw, bh, self.cfg.zaokraglenie.min(30.0), color(&self.cfg.tlo, 255));
                    line(x, TOP + 16.0, bw, bh, self.cfg.zaokraglenie.min(30.0), color(&self.cfg.obwodka, 200), 1.0);
                    w.draw(c, (x + 16.0) * s, (TOP + 16.0) * s, bh * s, s, &self.cfg);
                }
                title("Ikona", X2, TOP + 102.0);
                panel(X2, TOP + 126.0, 102.0, None);
                for (i, t) in ["Odnośnik jest opcjonalny: https:// albo ms-settings:", "Datę wpisz jako {days_until:12-24} (co roku) albo {days_until:2027-06-30}"].iter().enumerate() {
                    label(t, X2 + 2.0, TOP + 240.0 + i as f32 * 20.0, COL, 20.0, 12.0, false, DIM);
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
                    let (name, sub) = w.map_or((id.to_string(), "brak pliku widżetu".into()), |w| (w.nazwa.clone(), expand(format!("{}  {}", tr(&w.tekst), tr(&w.opis)).trim())));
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
                card(X, TOP + 76.0, COL, src.fields.len() + 1, ROW);
                for (i, n) in std::iter::once(&"Nazwa").chain(src.fields).enumerate() {
                    let y = TOP + 76.0 + i as f32 * ROW;
                    label(n, X + 12.0, y, 76.0, ROW, 13.0, true, TEXT);
                    field(i, X + 84.0, y + 6.0, COL - 96.0);
                }
                let y = TOP + 84.0 + (src.fields.len() + 1) as f32 * ROW;
                let safe = if src.kind == Kind::Plik { "" } else { "Hasła i linki trzyma Windows, nie plik ustawień." };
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
                    raw(&a.nazwa, X2 + 46.0, y + 4.0, COL - 96.0, 20.0, 13.0, true, TEXT);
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
                title("Moje profile", X2, TITLE);
                panel(X2, TOP, VIEW, self.profiles.is_empty().then_some("Nie masz jeszcze profili"));
                for (i, n) in self.profiles.iter().enumerate() {
                    let Some(y) = row_y(i, self.scroll[1]) else { continue };
                    if y > TOP + 1.0 {
                        fill(X2 + 1.0, y, COL - 2.0, 1.0, 0.0, BORDER);
                    }
                    let on = *n == self.cfg.profil;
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
                    let w = &t.wyglad;
                    fill(X2 + 10.0, y + 12.0, 38.0, 20.0, (w.zaokraglenie / 2.4).min(10.0), color(&w.tlo, 255));
                    line(X2 + 10.0, y + 12.0, 38.0, 20.0, (w.zaokraglenie / 2.4).min(10.0), color(&w.obwodka, 255), 1.0);
                    for j in 0..3 {
                        fill(X2 + 17.0 + j as f32 * 9.0, y + 19.0, 6.0, 6.0, 2.0, color(if j == 0 { &w.akcent } else { &w.tekst }, 255));
                    }
                    raw(&t.nazwa, X2 + 56.0, y, COL - 226.0, ROW, 13.0, true, TEXT);
                }
                bar(1, X2, self.themes.len());
            }
            T_APPS => {
                title("Przypięte", X, TITLE);
                title("Otwarte teraz", X2, TITLE);
                for (k, x, list, room) in [(0, X, &self.cfg.przypiete, 116.0), (1, X2, &self.open, 104.0)] {
                    panel(x, TOP, VIEW, list.is_empty().then_some(if k == 0 { "Nic nie jest przypięte" } else { "Wszystkie otwarte programy są już przypięte" }));
                    for (i, p) in list.iter().enumerate() {
                        let Some(y) = row_y(i, self.scroll[k]) else { continue };
                        if y > TOP + 1.0 {
                            fill(x + 1.0, y, COL - 2.0, 1.0, 0.0, BORDER);
                        }
                        match self.icons.get(p) {
                            Some(Some(i)) => c.image(i, (x + 12.0) * s, (y + 8.0) * s, 28.0 * s),
                            _ if apps::members(p).is_some() => {
                                fill(x + 12.0, y + 8.0, 28.0, 28.0, 6.0, FIELD);
                                c.glyph("\u{F168}", (x + 12.0) * s, (y + 8.0) * s, 28.0 * s, 28.0 * s, 15.0 * s, TEXT);
                            }
                            _ => fill(x + 12.0, y + 8.0, 28.0, 28.0, 6.0, FIELD),
                        }
                        raw(self.names.get(p).map_or("", |n| n), x + 48.0, y, COL - 48.0 - room, ROW, 13.0, false, TEXT);
                    }
                    bar(k, x, list.len());
                }
                field(0, X2, TOP + VIEW + 17.0, COL - 142.0);
                if self.field(0).is_empty() {
                    // pole systemowe leży wyżej, więc podpowiedź stoi pod nim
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
                let e = &self.cfg.dodatki;
                let time = |m: u32| format!("{}:{:02}", m / 60, m % 60);
                label("Od – do", X2 + 14.0, TOP + 4.0 * ROW, 100.0, ROW, 13.0, true, TEXT);
                c.text(&time(e.godzina_od), (X2 + COL - 228.0) * s, (TOP + 4.0 * ROW) * s, 58.0 * s, ROW * s, 13.5 * s, true, TEXT, true);
                c.text(&time(e.godzina_do), (X2 + COL - 96.0) * s, (TOP + 4.0 * ROW) * s, 58.0 * s, ROW * s, 13.5 * s, true, TEXT, true);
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
                    // pasek pokazuje, że niżej jest więcej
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
                    let on = i == self.tab;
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
                    // miniatura kształtu w podziałce 1:2,4
                    let z = 1.0 / 2.4;
                    let (ic, gap, m) = (st.size[0] * z, st.size[1] * z, st.size[2] * z);
                    if st.mac {
                        fill(k.x + 1.0, k.y + 1.0, k.w - 2.0, 9.0, 8.0, color(&cfg.tlo, 200));
                        for (x, w) in [(8.0, 18.0), (30.0, 10.0), (k.w - 52.0, 12.0), (k.w - 34.0, 26.0)] {
                            fill(k.x + x, k.y + 4.5, w, 2.5, 1.2, color(&cfg.tekst, 200));
                        }
                    }
                    let (w, h) = (6.0 * ic + 5.0 * gap + 2.0 * m, ic + 2.0 * m);
                    let (x, y) = (k.x + (k.w - w) / 2.0, k.y + 62.0 - h - st.bottom as f32 * z);
                    fill(x, y, w, h, st.size[3] * z, color(&cfg.tlo, st.alpha * 255 / 100));
                    line(x, y, w, h, st.size[3] * z, color(&cfg.obwodka, 200), 1.0);
                    for j in 0..6 {
                        fill(x + m + j as f32 * (ic + gap), y + m, ic, ic, 3.5, if j == 0 { accent } else { color(&cfg.tekst, 140) });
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
                    fill(mx - r, my - r, 2.0 * r, 2.0 * r, r, color(set[j], 255));
                    line(mx - r, my - r, 2.0 * r, 2.0 * r, r, 0x50ffffff, 1.0);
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
                    let on = cfg.pozycja == PLACES[i].1;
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
                Act::Extra(i) => {
                    let on = EXTRAS[i].2.map_or(self.autostart, |f| *f(&mut cfg.dodatki));
                    label(EXTRAS[i].0, k.x + 14.0, k.y + 3.0, k.w - 76.0, 21.0, 13.0, true, TEXT);
                    label(EXTRAS[i].1, k.x + 14.0, k.y + 21.0, k.w - 76.0, 18.0, 11.5, false, DIM);
                    let x = k.x + k.w - 54.0;
                    fill(x, k.y + 10.5, 42.0, 23.0, 11.5, if on { accent } else { base });
                    fill(x + if on { 22.0 } else { 3.0 }, k.y + 13.5, 17.0, 17.0, 8.5, 0xffffffff);
                }
                Act::Auto(i) => {
                    let on = *AUTO[i].2(&mut cfg.dodatki);
                    label(AUTO[i].0, k.x + 14.0, k.y + 3.0, k.w - 76.0, 21.0, 13.0, true, TEXT);
                    label(AUTO[i].1, k.x + 14.0, k.y + 21.0, k.w - 72.0, 18.0, 11.5, false, DIM);
                    let x = k.x + k.w - 54.0;
                    fill(x, k.y + 10.5, 42.0, 23.0, 11.5, if on { accent } else { base });
                    fill(x + if on { 22.0 } else { 3.0 }, k.y + 13.5, 17.0, 17.0, 8.5, 0xffffffff);
                }
                Act::Daily => {
                    let on = cfg.dodatki.aktualizacje;
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    fill(k.x + if on { 22.0 } else { 3.0 }, k.y + 3.0, 17.0, 17.0, 8.5, 0xffffffff);
                    round = k.h / 2.0;
                }
                Act::Choice(i) => {
                    let v = self.choice(i);
                    fill(k.x, k.y, k.w, k.h, 8.0, base);
                    let t = match v.as_str() { "" if i == 0 => "Taki sam", crate::auto::CLOCK if i == 0 => "Zegar i muzyka", "" => "Wybierz", t => t };
                    // nazwa profilu jest od użytkownika, więc bez tłumaczenia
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
                    let on = cfg.przypiete.contains(p);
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
                    let on = self.cfg.przypiete.get(i).is_some_and(|p| self.picked.contains(p));
                    if on || hot {
                        fill(k.x + 2.0, k.y + 2.0, k.w - 2.0, k.h - 4.0, 9.0, 0x18ffffff);
                    }
                    if on {
                        line(k.x + 2.0, k.y + 2.0, k.w - 2.0, k.h - 4.0, 9.0, accent, 1.5);
                        c.glyph("\u{E73E}", (k.x + k.w - 28.0) * s, k.y * s, 22.0 * s, k.h * s, 13.0 * s, accent);
                    }
                }
                Act::Tool(i) => {
                    let on = *cfg.narzedzia.on(i);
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
                    let on = cfg.narzedzia.uklad_stref == zones::LAYOUTS[i].0;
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
                    let on = *cfg.narzedzia.finds(i);
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    let ink = if on { ink(accent) } else { TEXT };
                    c.glyph(if on { "\u{E73E}" } else { "\u{E710}" }, (k.x + 8.0) * s, k.y * s, 20.0 * s, k.h * s, 11.0 * s, ink);
                    label(FINDS[i], k.x + 30.0, k.y, k.w - 34.0, k.h, 12.5, on, ink);
                    round = 15.0;
                }
                Act::Key(i) => {
                    let wait = self.capture == Some(i);
                    let on = *cfg.narzedzia.on(i);
                    fill(k.x, k.y, k.w, k.h, 8.0, base);
                    if wait {
                        line(k.x, k.y, k.w, k.h, 8.0, accent, 2.0);
                    }
                    center(if wait { "Naciśnij skrót" } else { cfg.narzedzia.keys()[i] }, k, 12.5, wait, if on || wait { TEXT } else { DIM });
                }
                Act::Lang(i) => {
                    let on = (LANGS[i].1 == "pl") == lang::polish();
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    center(LANGS[i].0, k, 12.5, on, if on { ink(accent) } else { TEXT });
                    round = 15.0;
                }
                Act::Side(i) => {
                    let on = cfg.krawedz == EDGES[i].1;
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
                        let g = Widget { ikona: code.into(), ..Default::default() }.glyph();
                        c.glyph(&g, k.x * s, k.y * s, k.w * s, k.h * s, 17.0 * s, TEXT);
                    }
                }
                Act::Where(i) => {
                    let on = (i == 1) == self.on_desk;
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    let dock = if cfg.gorny_pasek && cfg.widzety_u_gory { "Na pasku" } else { "Na docku" };
                    center(if i == 0 { dock } else { "Na pulpicie" }, k, 12.0, on, if on { ink(accent) } else { TEXT });
                    round = 13.0;
                }
                Act::CalKind(i) => {
                    let on = i == self.source;
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if on { accent } else { base });
                    center(SOURCES[i].name, k, 12.5, on, if on { ink(accent) } else { TEXT });
                    round = 15.0;
                }
                Act::CalColor(i) => {
                    if let Some((a, ..)) = events::overview().get(i) {
                        let r = if hot { 8.0 } else { 7.0 };
                        fill(k.x + 16.0 - r, k.y + 16.0 - r, 2.0 * r, 2.0 * r, r, color(&a.kolor, 255));
                    }
                    round = 16.0;
                }
                Act::Up(_) | Act::Down(_) | Act::Remove(_) | Act::CalRemove(_) | Act::Smaller(_) | Act::Bigger(_) | Act::WidgetEdit(_) | Act::WidgetDelete(_) | Act::ThemeShare(_) | Act::ThemeDelete(_) | Act::ProfileDelete(_) => {
                    if hot {
                        fill(k.x, k.y, k.w, k.h, 8.0, FIELD);
                    }
                    let (g, col) = match k.act {
                        Act::Up(_) => ("\u{E70E}", TEXT),
                        Act::Down(_) => ("\u{E70D}", TEXT),
                        Act::Smaller(_) => ("\u{E738}", TEXT),
                        Act::Bigger(_) => ("\u{E710}", TEXT),
                        Act::WidgetEdit(_) => ("\u{E70F}", TEXT),
                        Act::ThemeShare(_) => ("\u{E72D}", TEXT),
                        Act::WidgetDelete(_) | Act::ThemeDelete(_) | Act::ProfileDelete(_) => ("\u{E74D}", RED),
                        _ => ("\u{E711}", RED),
                    };
                    c.glyph(g, k.x * s, k.y * s, k.w * s, k.h * s, 12.0 * s, col);
                }
                _ => {
                    let main = [Act::Add, Act::WidgetNew, Act::Save, Act::ThemeSave, Act::ProfileSave, Act::CalConnect, Act::CalShow, Act::Done, Act::IdeaSend].contains(&k.act);
                    fill(k.x, k.y, k.w, k.h, k.h / 2.0, if main { accent } else { base });
                    if main && hot {
                        fill(k.x, k.y, k.w, k.h, k.h / 2.0, 0x28ffffff);
                    }
                    let t = match k.act {
                        Act::Pin(_) => "Przypnij",
                        Act::Add => "Dodaj program",
                        Act::AddFolder => "Dodaj folder",
                        Act::City => "Zapisz",
                        Act::Group => "Połącz w grupę",
                        Act::Done => "Gotowe",
                        Act::IdeaSend => "Dalej na GitHubie",
                        Act::WidgetAdd(_) => "Dodaj",
                        Act::WidgetNew => "Stwórz własny widżet",
                        Act::WidgetFolder => "Otwórz folder z widżetami",
                        Act::Save | Act::ThemeSave | Act::ProfileSave => "Zapisz",
                        Act::ProfileUse(_) => "Przełącz",
                        Act::Cancel => "Anuluj",
                        Act::CalConnect if SOURCES[self.source].kind == Kind::Plik => "Wybierz plik i podepnij",
                        Act::CalConnect => "Podepnij",
                        Act::CalPage => "Otwórz stronę",
                        Act::CalSync => "Odśwież teraz",
                        Act::CalShow => "Pokaż kalendarz na pulpicie",
                        Act::ThemeApply(_) => "Zastosuj",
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

    /// Pokazuje zmianę na docku i, jeśli trzeba, zapisuje plik.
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

    /// Strzałki na klawiaturze
    fn step(&mut self, dir: f32) {
        if let Some(Act::Slider(i)) = self.focus {
            let (_, lo, hi, step, _, get, set) = SLIDERS[i];
            let v = (get(&self.cfg) + dir * step).clamp(lo, hi);
            set(&mut self.cfg, v);
            self.commit(true);
        }
    }

    /// Koniec czekania na skrót: dotychczasowe znowu działają
    fn stop_capture(&mut self) {
        if self.capture.take().is_some() {
            crate::with(|d| d.hotkeys(true));
            self.paint();
        }
    }

    /// Klawisz wciśnięty w czasie czekania na skrót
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
                *self.cfg.narzedzia.key(i) = k;
                self.commit(true);
                // zmieniony skrót wraca też wtedy, gdy zapis się nie uda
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

    /// Bieżąca wartość listy wyboru
    fn choice(&self, i: usize) -> String {
        let e = &self.cfg.dodatki;
        [&e.drugi_uklad, &e.profil_gry, &e.profil_godziny][i].clone()
    }

    fn hello(&self, i: usize) -> bool {
        [self.cfg.chowaj_pasek, self.cfg.narzedzia.schowek, self.cfg.dodatki.motyw, self.autostart][i]
    }

    fn pins_changed(&mut self) {
        self.picked.clear();
        self.list();
        self.commit(true);
    }
}

impl Panel {
    /// Zaznaczone programy stają się jedną ikoną w miejscu pierwszego z nich
    fn make_group(&mut self) {
        let name = self.field(0).trim().to_string();
        let list: Vec<String> = self.cfg.przypiete.iter().filter(|p| self.picked.contains(p)).cloned().collect();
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
        let at = self.cfg.przypiete.iter().position(|p| *p == list[0]).unwrap_or(0);
        self.cfg.przypiete.retain(|p| !list.contains(p));
        self.cfg.przypiete.insert(at, apps::group(&name, &list));
        unsafe { let _ = SetWindowTextW(self.fields[0], w!("")); }
        self.pins_changed();
        self.say(Ok(format!("Grupa „{name}” jest na docku")));
    }

    /// Ekran powitalny proponuje programy z paska Windows
    fn greet(&mut self) {
        self.offer = self.cfg.przypiete.iter().take(12).cloned().collect();
        self.list();
        self.note.clear();
    }
}

/// Pierwsze uruchomienie: język, wygląd i programy na jednym ekranie
pub fn welcome() {
    open();
    with(|p| {
        p.tab = T_HELLO;
        p.greet();
        p.enter();
        p.paint();
    });
}

/// Lista zmian, otwierana po aktualizacji
pub fn news() {
    open();
    with(|p| {
        p.tab = T_NEWS;
        p.focus = None;
        p.enter();
        p.paint();
    });
}

/// Położenie wiersza listy; None = poza widokiem
fn row_y(i: usize, scroll: f32) -> Option<f32> {
    let y = TOP + i as f32 * ROW - scroll;
    (y >= TOP - 1.0 && y + ROW <= TOP + VIEW + 1.0).then_some(y)
}

fn point(lp: LPARAM, s: f32) -> (f32, f32) {
    ((lp.0 as i16) as f32 / s, ((lp.0 >> 16) as i16) as f32 / s)
}

/// Okna systemowe (kolor, plik, pytanie) działają poza `with`, bo same obsługują komunikaty.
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
        Act::Add => {
            if let Some(f) = pick_file(hwnd) {
                with(|p| {
                    if !p.cfg.przypiete.contains(&f) {
                        p.cfg.przypiete.push(f);
                    }
                    p.scroll[0] = f32::MAX;
                    p.pins_changed()
                });
            }
        }
        Act::AddFolder => {
            if let Some(f) = setup::pick_folder(hwnd) {
                with(|p| {
                    if !p.cfg.przypiete.contains(&f) {
                        p.cfg.przypiete.push(f);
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
                    p.cfg = Config { przypiete: std::mem::take(&mut p.cfg.przypiete), widzety: std::mem::take(&mut p.cfg.widzety), pulpit: std::mem::take(&mut p.cfg.pulpit), dodatki: p.cfg.dodatki.clone(), narzedzia: p.cfg.narzedzia.clone(), jezyk: p.cfg.jezyk.clone(), profil: p.cfg.profil.clone(), ..Default::default() };
                    p.commit(true)
                });
            }
        }
        Act::Quit => unsafe { PostQuitMessage(0) },
        Act::Done => unsafe { let _ = DestroyWindow(hwnd); },
        Act::WidgetFolder => {
            crate::open(&widgets::folder("widzety").to_string_lossy());
        }
        Act::WidgetDelete(i) => {
            let Some((id, w)) = with(|p| p.widgets[i].clone()) else { return };
            if ask(hwnd, &format!("Usunąć widżet „{}”?\n\nTego nie da się cofnąć.", w.nazwa)) {
                widgets::delete(&id);
                with(|p| {
                    // mógł być też w drugim miejscu
                    p.cfg.widzety.retain(|w| *w != id);
                    p.cfg.pulpit.retain(|w| w.widzet != id);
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
                    p.profiles = profiles::list();
                    p.paint()
                });
            }
        }
        // poza `with`, bo dock sam odświeża panel
        Act::ProfileUse(i) => {
            if let Some(n) = with(|p| p.profiles[i].clone()) {
                crate::switch_profile(&n);
            }
        }
        Act::ThemeDelete(i) => {
            let Some((path, t)) = with(|p| p.themes[i].clone()) else { return };
            if ask(hwnd, &format!("Usunąć szablon „{}”?\n\nObecny wygląd docka się nie zmieni. Usunięcia nie da się cofnąć.", t.nazwa)) {
                let _ = std::fs::remove_file(path);
                with(|p| {
                    p.themes = themes::list();
                    p.paint()
                });
            }
        }
        Act::ThemeShare(_) | Act::ThemeShareAll => {
            let Some(v) = with(|p| p.themes.iter().map(|t| t.1.clone()).collect::<Vec<_>>()) else { return };
            let (v, name) = match act {
                Act::ThemeShare(i) => (vec![v[i].clone()], widgets::slug(&v[i].nazwa)),
                _ => (v, tr("szablony-docka").into()),
            };
            if v.is_empty() {
                with(|p| p.say(Err("Najpierw zapisz jakiś szablon".into())));
            } else if let Some(f) = pick_theme(hwnd, Some(&name)) {
                let r = themes::export(&f, &v).map(|_| format!("Gotowe, możesz wysłać plik: {}", f.file_name().unwrap_or_default().to_string_lossy()));
                with(|p| p.say(r));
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
                Ok((mut a, _)) if a.rodzaj == Kind::Plik => match pick(hwnd, "Kalendarz", "*.ics", "Wybierz plik kalendarza") {
                    Some(f) => {
                        a.plik = f;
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
            if ask(hwnd, &format!("Odpiąć kalendarz „{}”?\n\nWydarzenia zostaną na koncie lub w pliku. Docko usunie tylko swoją kopię i zapisane hasło lub link.", a.nazwa)) {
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
                        let on = !*f(&mut p.cfg.dodatki);
                        if EXTRAS[i].0 == "Pogoda" && on && city.is_empty() {
                            return p.say(Err("Najpierw wpisz miasto".into()));
                        }
                        *f(&mut p.cfg.dodatki) = on;
                        p.cfg.dodatki.miasto = city;
                        p.commit(true);
                    }
                }
                Act::Auto(i) => {
                    let f = AUTO[i].2(&mut p.cfg.dodatki);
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
                    let e = &mut p.cfg.dodatki;
                    *[&mut e.drugi_uklad, &mut e.profil_gry, &mut e.profil_godziny].into_iter().nth(i).unwrap() = next;
                    p.commit(true);
                }
                Act::Time(i) => {
                    let e = &mut p.cfg.dodatki;
                    let t = if i < 2 { &mut e.godzina_od } else { &mut e.godzina_do };
                    *t = (*t / 30 * 30 + if i % 2 == 0 { 1410 } else { 30 }) % 1440;
                    p.commit(true);
                }
                Act::Daily => {
                    let f = &mut p.cfg.dodatki.aktualizacje;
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
                    let a = p.cfg.przypiete[i].clone();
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
                    let f = [&mut p.cfg.chowaj_pasek, &mut p.cfg.narzedzia.schowek, &mut p.cfg.dodatki.motyw].into_iter().nth(i).unwrap();
                    *f = !*f;
                    p.commit(true);
                }
                Act::Offer(i) => {
                    let a = p.offer[i].clone();
                    let had = p.cfg.przypiete.contains(&a);
                    // kolejność z listy, żeby odznaczenie i powrót nic nie przestawiały
                    p.cfg.przypiete = p.offer.iter().filter(|o| if **o == a { !had } else { p.cfg.przypiete.contains(o) }).cloned().collect();
                    p.commit(true);
                }
                Act::City => {
                    p.cfg.dodatki.miasto = p.field(0).trim().to_string();
                    p.commit(true);
                }
                Act::Tool(i) => {
                    let on = p.cfg.narzedzia.on(i);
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
                    p.cfg.jezyk = LANGS[i].1.into();
                    p.commit(true);
                    unsafe { let _ = SetWindowTextW(p.hwnd, &lang::wide("Ustawienia Docko")); }
                }
                Act::Side(i) => {
                    p.cfg.krawedz = EDGES[i].1.into();
                    p.commit(true);
                }
                Act::CalKind(i) => {
                    let name = p.field(0);
                    p.source = i;
                    p.note.clear();
                    p.calendar_fields(&name);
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
                    p.cfg.pulpit.push(Desk { widzet: "@calendar".into(), x, y, skala: 1.0 });
                    p.commit(true);
                }
                Act::Smaller(i) | Act::Bigger(i) => {
                    let s = &mut p.cfg.pulpit[i].skala;
                    *s = desktop::resized(*s, if act == Act::Bigger(i) { 1 } else { -1 });
                    p.commit(true);
                }
                Act::WidgetEdit(i) => {
                    let (id, mut w) = p.widgets[i].clone();
                    for t in [&mut w.nazwa, &mut w.tekst, &mut w.opis] {
                        *t = tr(t).to_string();
                    }
                    p.open_editor(Some(id), w);
                    p.paint();
                }
                Act::WidgetNew => {
                    p.open_editor(None, Widget { ikona: widgets::ICONS[7].into(), ..Default::default() });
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
                    // dane mają sens tylko w tekście i podpisie
                    let f = p.fields[if p.last_field == 2 { 2 } else { 1 }];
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
                        let name = c.profil.clone();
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
                    p.cfg.narzedzia.uklad_stref = zones::LAYOUTS[i].0.into();
                    p.commit(true);
                }
                Act::Find(i) => {
                    let f = p.cfg.narzedzia.finds(i);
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
                    Ok(c) => {
                        p.cfg = c;
                        p.commit(true);
                    }
                    Err(e) => p.say(Err(e)),
                },
                Act::Style(i) => {
                    p.cfg = styled(&p.cfg, &STYLES[i]);
                    p.commit(true);
                }
                Act::Swatch(i, j) => {
                    *COLORS[i].1(&mut p.cfg) = COLORS[i].2[j].into();
                    p.commit(true);
                }
                Act::Place(i) => {
                    p.cfg.pozycja = PLACES[i].1.into();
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
                        p.cfg.widzety.swap(i, j);
                        p.commit(true);
                    } else {
                        p.cfg.przypiete.swap(i, j);
                        p.pins_changed();
                    }
                }
                Act::Remove(i) => {
                    if p.tab == T_WIDGETS {
                        if p.on_desk {
                            p.cfg.pulpit.remove(i);
                        } else {
                            p.cfg.widzety.remove(i);
                        }
                        p.commit(true);
                    } else {
                        let a = p.cfg.przypiete[i].clone();
                        if apps::members(&a).is_some() {
                            // nic nie znika: programy wracają na listę osobno
                            p.cfg.przypiete = crate::split(&p.cfg.przypiete, &a);
                            p.pins_changed();
                            return p.say(Ok("Grupa jest rozdzielona, programy wróciły na listę".into()));
                        }
                        p.cfg.przypiete.remove(i);
                        p.pins_changed();
                    }
                }
                Act::Pin(i) => {
                    let a = p.open[i].clone();
                    p.cfg.przypiete.push(a);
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

/// Some(nazwa) = okno zapisu, None = okno otwierania
fn pick_theme(hwnd: HWND, save: Option<&str>) -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    for (b, c) in buf.iter_mut().zip(save.unwrap_or("").encode_utf16()) {
        *b = c;
    }
    let filter = HSTRING::from(format!("{}\0*.toml\0", tr("Szablon docka")));
    let title = lang::wide(if save.is_some() { "Zapisz szablon do wysłania" } else { "Wczytaj szablon" });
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

/// Klawisze w polach tekstowych; true = obsłużone
pub fn field_key(m: &MSG) -> bool {
    if m.message != WM_KEYDOWN {
        return false;
    }
    let Some(Some((i, n, hwnd, editor, tab))) = with(|p| p.fields.iter().position(|f| *f == m.hwnd).map(|i| (i, p.fields.len(), p.hwnd, p.edit.is_some(), p.tab))) else { return false };
    match VIRTUAL_KEY(m.wParam.0 as u16) {
        // pole z wieloma wierszami samo tego nie umie
        VK_A if unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 && GetKeyState(VK_MENU.0 as i32) >= 0 } => unsafe { SendMessageW(m.hwnd, 0x00B1 /* EM_SETSEL */, Some(WPARAM(0)), Some(LPARAM(-1))); },
        VK_RETURN if tab == T_IDEA && i == 1 => return false,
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
                    // za ostatnim polem zaczynają się przyciski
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
            with(|p| p.canvas.blit(dc));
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
        // koniec przeciągania, także przerwanego: dopiero teraz zapis na dysk
        WM_CAPTURECHANGED => {
            with(|p| {
                if p.drag.take().is_some() {
                    p.commit(true);
                }
            });
        }
        WM_MOUSEWHEEL => {
            with(|p| {
                if [T_WIDGETS, T_CAL, T_APPS, T_THEMES, T_PROFILES, T_NEWS].contains(&p.tab) {
                    // lista pod kursorem, całymi wierszami
                    let mut m = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
                    let _ = ScreenToClient(hwnd, &mut m);
                    let k = (p.tab != T_NEWS && m.x as f32 / p.scale >= X2) as usize;
                    p.scroll[k] = ((p.scroll[k] - (wp.0 >> 16) as i16 as f32 / 120.0 * ROW) / ROW).round() * ROW;
                    p.paint();
                }
            });
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if with(|p| p.capture.is_some()) == Some(true) => { with(|p| p.captured(wp.0 as u32)); }
        // koniec sprawdzania aktualizacji
        CHECKED => { with(|p| { p.state = crate::update::state(); p.note.clear(); p.paint(); }); }
        WM_KILLFOCUS => { with(|p| p.stop_capture()); }
        WM_KEYDOWN => {
            match VIRTUAL_KEY(wp.0 as u16) {
                VK_TAB => { let d = if GetKeyState(VK_SHIFT.0 as i32) < 0 { -1 } else { 1 }; with(|p| p.move_focus(d)); }
                VK_UP | VK_DOWN if with(|p| p.tab == T_NEWS && p.focus.is_none()) == Some(true) => {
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
            // plik mógł się zmienić w Notatniku, a lista otwartych programów w tle
            with(|p| {
                if let Some(c) = crate::with(|d| { d.refresh(); d.raw.clone() }) {
                    p.cfg = c;
                }
                match p.tab {
                    T_APPS => p.list(),
                    // pliki można dorzucić do folderu ręcznie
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
        // zegar i otwarte programy na podglądzie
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

pub fn open() {
    if let Some(h) = with(|p| p.hwnd) {
        unsafe { let _ = SetForegroundWindow(h); }
        return;
    }
    let Some((cfg, scale, test)) = crate::with(|d| (d.raw.clone(), d.scale, d.test)) else { return };
    unsafe {
        let style = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        // na małym ekranie okno się zmniejsza, żeby się zmieścić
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
                open: vec![], icons: HashMap::new(), names: HashMap::new(), note: error_note(), good: false, widgets: vec![], themes: vec![], profiles: vec![], picked: vec![], offer: vec![], edit: None, on_desk: false, source: 0, autostart: setup::autostart(), cal_seen: 0, fields: vec![], last_field: 0,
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

/// Tapeta wykadrowana do podglądu. Miniaturę robi powłoka, więc duży plik nie trafia do pamięci docka.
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

/// Panel albo jego okienko (kolor, plik) jest na wierzchu. Otwarty gdzieś w tle się nie liczy.
/// Zajęty panel właśnie coś robi, więc jest używany.
pub fn in_front() -> bool {
    PANEL.with(|p| p.try_borrow().map_or(true, |p| p.as_ref().is_some_and(|p| unsafe { GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) } == p.hwnd)))
}

/// Ikony przestawione na docku, gdy panel jest otwarty
/// Przełączono profil; panel może być otwarty
pub fn changed(c: Config) {
    with(|p| {
        p.cfg = c;
        p.edit = None;
        p.scroll = [0.0; 2];
        p.note = String::new();
        p.enter();
        p.paint();
    });
}

pub fn pins_moved(list: Vec<String>) {
    with(|p| {
        p.cfg.przypiete = list;
        if p.tab == T_APPS {
            p.list();
        }
        p.paint();
    });
}

/// Widżet przesunięty lub zmieniony na pulpicie, gdy panel jest otwarty
pub fn desktop_changed(list: Vec<Desk>) {
    with(|p| {
        p.cfg.pulpit = list;
        p.paint();
    });
}

/// Do sprawdzania wyglądu: zapisuje obraz każdej karty (bez systemowych pól tekstowych).
pub fn snapshot(path: &str) {
    for i in 0..=T_IDEA {
        with(|p| {
            p.tab = i;
            if i == T_HELLO {
                p.greet();
            }
            p.enter();
            p.paint();
            p.canvas.save_png(&format!("{path}-{i}.png"));
        });
    }
}

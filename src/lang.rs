//! Program language. Texts in the code are Polish; the table swaps in English ones only when they are shown.
//! Files and caches keep the Polish ones, so changing the language works at once.
//! Other languages come from files in the `languages` folder that anyone can write: "English text" = "translation".
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::RwLock;
use std::time::SystemTime;
use windows::core::HSTRING;

static POLISH: AtomicBool = AtomicBool::new(false);

/// Polish text -> translation
type Table = HashMap<&'static str, &'static str>;
struct Other {
    code: String,
    stamp: Option<SystemTime>,
    table: Option<&'static Table>,
}
static OTHER: RwLock<Other> = RwLock::new(Other { code: String::new(), stamp: None, table: None });

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    name: String,
    texts: BTreeMap<String, String>,
}

pub fn folder() -> PathBuf {
    crate::widgets::folder("languages")
}

fn path(code: &str) -> Option<PathBuf> {
    (code == crate::widgets::slug(code)).then(|| folder().join(format!("{code}.toml")))
}

fn read(text: &str) -> Option<(String, Table)> {
    let f: File = toml::from_str(text).ok()?;
    let name: String = f.name.chars().filter(|c| !c.is_control()).take(30).collect();
    let mut t = Table::new();
    for (pl, en) in EN {
        // an empty or damaged translation leaves the English text
        if let Some(s) = f.texts.get(*en).filter(|s| !s.trim().is_empty() && s.len() < 2000 && s.matches("{}").count() == en.matches("{}").count()) {
            // the program uses these texts until it ends, and languages change rarely
            t.insert(pl, Box::leak(s.chars().filter(|c| *c == '\n' || !c.is_control()).collect::<String>().into_boxed_str()));
        }
    }
    (!name.trim().is_empty()).then(|| (name.trim().into(), t))
}

pub fn valid(text: &str) -> bool {
    text.len() < 1 << 20 && toml::from_str::<File>(text).is_ok()
}

/// Languages from files: (code, name)
pub fn others() -> Vec<(String, String)> {
    let mut v: Vec<_> = std::fs::read_dir(folder())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let code = e.file_name().to_str()?.strip_suffix(".toml")?.to_string();
            let f: File = toml::from_str(&std::fs::read_to_string(path(&code)?).ok()?).ok()?;
            Some((code, f.name.chars().filter(|c| !c.is_control()).take(30).collect()))
        })
        .collect();
    v.sort_by_key(|l: &(String, String)| l.1.to_lowercase());
    v
}

/// A file ready to be translated, with every text of the program
pub fn template() -> String {
    let quote = |s: &str| toml::Value::from(s).to_string();
    let mut seen = std::collections::HashSet::new();
    let rows: String = EN.iter().filter(|e| seen.insert(e.1)).map(|e| format!("{} = \"\"\n", quote(&e.1.replace('\n', "\u{1}")).replace("\\u0001", "\\n"))).collect();
    format!("# Docko translation. Write your text between the quotation marks on the right, e.g. \"Settings\" = \"Einstellungen\".\n# Leave {{}} in place: a name or a number goes there. Empty ones stay in English.\n# The file name is the language code (de.toml, fr.toml), and Windows writes dates in that language.\nname = \"My language\"\n\n[texts]\n{rows}")
}

pub fn set(code: &str) {
    POLISH.store(code == "pl", Ordering::Relaxed);
    let file = Some(code).filter(|c| !["pl", "en"].contains(c)).and_then(path);
    let stamp = file.as_ref().and_then(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok());
    if OTHER.read().is_ok_and(|o| o.code == code && o.stamp == stamp) {
        return;
    }
    let table = file.and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| read(&t)).map(|t| &*Box::leak(Box::new(t.1)));
    if let Ok(mut o) = OTHER.write() {
        *o = Other { code: code.into(), stamp, table };
    }
}

/// The current language: en, pl or the name of a file
pub fn code() -> String {
    OTHER.read().map(|o| o.code.clone()).ok().filter(|c| !c.is_empty()).unwrap_or("en".into())
}

pub fn polish() -> bool {
    POLISH.load(Ordering::Relaxed)
}

/// Language from the settings file, for processes without a dock
pub fn init() {
    // the installer runs from another folder than the settings
    let places = [Some(crate::config::home()), crate::setup::data(), crate::setup::before()];
    let c = places.into_iter().flatten().find_map(|p| std::fs::read_to_string(p.join("dock.toml")).ok()).and_then(|t| crate::config::parse(&t).ok()).unwrap_or_default();
    set(&c.language);
}

/// A fixed text from the program. An unknown one (e.g. a name from the user) comes back unchanged.
pub fn tr(s: &str) -> &str {
    if polish() { s } else { exact(s).unwrap_or(s) }
}

/// The built-in English version, whatever the chosen language
pub fn english(s: &str) -> &str {
    EN.iter().find(|e| e.0 == s).map_or(s, |e| e.1)
}

#[cfg(test)]
pub fn translated(s: &str) -> bool {
    exact(s).is_some()
}

fn exact(s: &str) -> Option<&'static str> {
    other(s).or_else(|| EN.iter().find(|e| e.0 == s).map(|e| e.1))
}

fn other(s: &str) -> Option<&'static str> {
    OTHER.read().ok()?.table?.get(s).copied()
}

/// A message with a name or number already inserted
pub fn message(s: &str) -> String {
    if polish() {
        return s.into();
    }
    exact(s).map(String::from).or_else(|| EN.iter().filter(|e| e.0.contains("{}")).find_map(|e| fill(e.0, other(e.0).unwrap_or(e.1), s))).unwrap_or_else(|| s.into())
}

/// Matches a text to a pattern with {} and moves the inserted parts to the translation (translated too, as they may be error descriptions)
fn fill(from: &str, to: &str, s: &str) -> Option<String> {
    let parts: Vec<&str> = from.split("{}").collect();
    let mut rest = s.strip_prefix(parts[0])?;
    let mut args = vec![];
    for (i, p) in parts.iter().enumerate().skip(1) {
        let at = if i + 1 == parts.len() { rest.strip_suffix(p)?.len() } else { rest.find(p)? };
        args.push(&rest[..at]);
        rest = &rest[at + p.len()..];
    }
    let mut out = String::new();
    for (i, p) in to.split("{}").enumerate() {
        if i > 0 {
            out += tr(args.get(i - 1)?);
        }
        out += p;
    }
    Some(out)
}

/// For menus and system windows
pub fn wide(s: &str) -> HSTRING {
    HSTRING::from(message(s))
}

const EN: &[(&str, &str)] = &[
    // own icons, buttons, look and additional docks
    ("Własny przycisk", "Custom button"),
    ("Odstęp", "Gap"),
    ("Linia", "Line"),
    ("Otwarte programy", "Open apps"),
    ("Zwykłe działanie", "Usual action"),
    ("Nic", "Nothing"),
    ("Minimalizuj okna", "Minimize windows"),
    ("Zamknij okna", "Close windows"),
    ("Pokaż menu", "Show the menu"),
    ("Otwórz szukajkę", "Open search"),
    ("Otwórz ustawienia Docko", "Open Docko settings"),
    ("Przełączaj okna programu", "Switch between its windows"),
    ("Zmieniaj głośność", "Change the volume"),
    ("Zmień ikonę i działanie", "Change icon and actions"),
    ("Rozmiar tekstu", "Text size"),
    ("Drugi kolor", "Second color"),
    ("Kolor znaku", "Mark color"),
    ("Uruchom", "Run"),
    ("Kierunek", "Direction"),
    ("W dół", "Down"),
    ("W bok", "Across"),
    ("Ruch", "Motion"),
    ("Wolny", "Slow"),
    ("Szybki", "Fast"),
    ("Znak programu", "App mark"),
    ("Kreska", "Dash"),
    ("Kropka", "Dot"),
    ("Krótka", "Short"),
    ("Pełna", "Full"),
    ("Liczby", "Numbers"),
    ("ISO", "ISO"),
    ("Rozmycie za dockiem", "Blur behind the dock"),
    ("Widać je przy przezroczystym tle", "Visible when the background is transparent"),
    ("Cień", "Shadow"),
    ("Widać go, gdy dock ma odstęp od krawędzi", "Visible when the dock is away from the edge"),
    ("Kolory z tapety", "Colors from the wallpaper"),
    ("Zmieniają się razem z tapetą, Twoje zostają w pliku", "They follow the wallpaper, yours stay in the file"),
    ("Podskok ikony", "Icon bounce"),
    ("Gdy uruchamiasz program", "When you start an app"),
    ("Sekundy", "Seconds"),
    ("Zegar na docku odświeża się co sekundę", "The dock clock updates every second"),
    ("Zegar 12-godzinny", "12-hour clock"),
    ("Z dopiskiem AM albo PM", "With AM or PM"),
    ("Lewy przycisk", "Left button"),
    ("Środkowy przycisk", "Middle button"),
    ("Prawy przycisk", "Right button"),
    ("Kółko", "Wheel"),
    ("Tło i ruch", "Background and motion"),
    ("Tekst, zegar i znaki", "Text, clock and marks"),
    ("Czcionka", "Font"),
    ("Własny obraz", "Own picture"),
    ("Działanie myszy", "Mouse actions"),
    ("Nazwę i wygląd zmienisz na karcie Widżety albo Elementy.", "Change its name and look on the Widgets or Elements tab."),
    ("Co otwiera, każda rzecz w osobnej linii", "What it opens, one thing per line"),
    ("Strona: https://example.com", "Website: https://example.com"),
    ("Program z parametrami: \"C:\\Program\\app.exe\" --nowe", "App with options: \"C:\\Program\\app.exe\" --new"),
    ("Skrót klawiszy: keys:Ctrl+Shift+S", "Keyboard shortcut: keys:Ctrl+Shift+S"),
    ("Co można wpisać", "What you can type"),
    ("Obraz PNG, JPG albo ICO. Zostaje na swoim miejscu na dysku.", "A PNG, JPG or ICO picture. It stays where it is on the disk."),
    ("Drugi dock przy innej krawędzi, z wyglądem i zawartością profilu.", "Another dock at a different edge, made from a profile."),
    ("Dodatkowe docki", "Additional docks"),
    ("Kolejność na docku", "Order on the dock"),
    ("Dock jest pusty", "The dock is empty"),
    ("Dodaj coś innego", "Add something else"),
    ("Dodaj program lub plik", "Add app or file"),
    ("Wybierz program lub plik", "Choose an app or file"),
    ("Wszystkie pliki", "All files"),
    ("Wybierz obraz", "Choose a picture"),
    ("Obrazy", "Pictures"),
    ("Obrazy, ikony i programy", "Pictures, icons and apps"),
    ("Zwykła ikona", "Usual icon"),
    ("Więcej opcji", "More options"),
    ("Wróć do wyglądu", "Back to look"),
    ("Dodaj dock", "Add dock"),
    ("Nie rozumiem skrótu: {}", "I don't understand this shortcut: {}"),
    ("Nie ma takiego pliku: {}", "There is no such file: {}"),
    ("Przycisk: {}", "Button: {}"),
    ("Inny", "Other"),
    ("Mój przycisk", "My button"),
    ("Stwórz plik tłumaczenia", "Create a translation file"),
    ("Otwórz folder z tłumaczeniami", "Open the translations folder"),
    ("Przetłumacz teksty w otwartym pliku. Zmiany widać po zapisaniu", "Translate the texts in the open file. Changes show up after saving"),
    ("Nowy, z samymi widżetami", "New, with widgets only"),
    ("Dock pojawi się za chwilę. Zmienisz go, przełączając się na jego profil", "The dock will show up shortly. To change it, switch to its profile"),
    ("Usunąć przycisk „{}”?\n\nTego nie da się cofnąć.", "Remove the button “{}”?\n\nThis can't be undone."),
    ("Dock zniknie za chwilę, a jego profil zostaje na liście", "The dock will disappear shortly, its profile stays on the list"),
    ("Wyłączone. Włączysz to znowu na karcie Elementy, Widżety, Dodatki albo Automatyka", "Turned off. Turn it on again on the Elements, Widgets, Extras or Automation tab"),
    ("Sieć", "Network"),
    ("Pobieranie", "Download"),
    ("Wysyłanie", "Upload"),
    ("Wykres", "Chart"),
    ("Rozmiar", "Size"),
    ("Kolor", "Color"),
    ("Dalej", "More"),
    ("Dalej: jeszcze dwie linie, oddzielone znakiem |", "More: two more lines, separated by |"),
    ("Folder", "Folder"),
    // calendar and clock
    ("niedziela", "Sunday"), ("poniedziałek", "Monday"), ("wtorek", "Tuesday"), ("środa", "Wednesday"), ("czwartek", "Thursday"), ("piątek", "Friday"), ("sobota", "Saturday"),
    ("ndz.", "Sun"), ("pon.", "Mon"), ("wt.", "Tue"), ("śr.", "Wed"), ("czw.", "Thu"), ("pt.", "Fri"), ("sob.", "Sat"),
    ("pn", "Mo"), ("wt", "Tu"), ("śr", "We"), ("cz", "Th"), ("pt", "Fr"), ("so", "Sa"), ("nd", "Su"),
    ("styczeń", "January"), ("luty", "February"), ("marzec", "March"), ("kwiecień", "April"), ("maj", "May"), ("czerwiec", "June"),
    ("lipiec", "July"), ("sierpień", "August"), ("wrzesień", "September"), ("październik", "October"), ("listopad", "November"), ("grudzień", "December"),
    ("stycznia", "January"), ("lutego", "February"), ("marca", "March"), ("kwietnia", "April"), ("maja", "May"), ("czerwca", "June"),
    ("lipca", "July"), ("sierpnia", "August"), ("września", "September"), ("października", "October"), ("listopada", "November"), ("grudnia", "December"),
    ("sty", "Jan"), ("lut", "Feb"), ("mar", "Mar"), ("kwi", "Apr"), ("cze", "Jun"), ("lip", "Jul"), ("sie", "Aug"), ("wrz", "Sep"), ("paź", "Oct"), ("lis", "Nov"), ("gru", "Dec"),
    ("trwa", "now"), ("dziś", "today"), ("jutro", "tomorrow"), ("cały dzień", "all day"), ("do", "until"), ("Najbliższe", "Up next"),
    ("Brak wydarzeń tego dnia", "No events on this day"), ("Brak nadchodzących wydarzeń", "No upcoming events"), ("i jeszcze {}", "and {} more"), ("(bez nazwy)", "(untitled)"),
    ("teraz", "now"), ("za {} min", "in {} min"),
    // menus
    ("Nowy Rok", "New Year's Day"), ("Trzech Króli", "Epiphany"), ("Święto Pracy", "Labour Day"), ("Święto Konstytucji 3 Maja", "Constitution Day"),
    ("Wniebowzięcie NMP", "Assumption of Mary"), ("Wszystkich Świętych", "All Saints' Day"), ("Narodowe Święto Niepodległości", "Independence Day"),
    ("Boże Narodzenie", "Christmas Day"), ("Drugi dzień Bożego Narodzenia", "Second Day of Christmas"), ("Wielkanoc", "Easter Sunday"),
    ("Poniedziałek Wielkanocny", "Easter Monday"), ("Zielone Świątki", "Pentecost"), ("Boże Ciało", "Corpus Christi"), ("Wigilia", "Christmas Eve"),
    ("Dzień Babci", "Grandmother's Day"), ("Dzień Dziadka", "Grandfather's Day"), ("Walentynki", "Valentine's Day"), ("Dzień Kobiet", "Women's Day"),
    ("Prima aprilis", "April Fools' Day"), ("Dzień Flagi", "Flag Day"), ("Dzień Matki", "Mother's Day"), ("Dzień Dziecka", "Children's Day"),
    ("Dzień Ojca", "Father's Day"), ("Zaduszki", "All Souls' Day"), ("Andrzejki", "St Andrew's Eve"), ("Mikołajki", "St Nicholas Day"), ("Sylwester", "New Year's Eve"),
    ("Tłusty czwartek", "Fat Thursday"), ("Środa Popielcowa", "Ash Wednesday"), ("Niedziela Palmowa", "Palm Sunday"), ("Wielki Czwartek", "Maundy Thursday"),
    ("Wielki Piątek", "Good Friday"), ("Wielka Sobota", "Holy Saturday"),
    ("Święta", "Holidays"), ("Święta w Polsce. Działają bez internetu.", "Holidays in Poland. They work without the internet."),
    ("Usuniesz je na liście obok, jak każdy kalendarz.", "Remove them on the list next to this, like any calendar."),
    ("Święta są już na liście. Usuń je tam, żeby dodać inne", "Holidays are already on the list. Remove them there to add others"),
    ("Dni okolicznościowe", "Observances"), ("Na przykład Dzień Matki i Andrzejki", "For example Mother's Day and Valentine's Day"),
    ("Dodaj święta", "Add holidays"),
    ("Podaj godzinę, na przykład 17:30", "Enter a time, for example 17:30"), ("Wpisz tytuł wydarzenia", "Enter a title"),
    ("Nieprawidłowe powtarzanie lub przypomnienie", "Wrong repeat or reminder"), ("Koniec wydarzenia jest przed początkiem", "The event ends before it starts"),
    ("Nie znaleziono tego wydarzenia. Odśwież kalendarz", "This event was not found. Refresh the calendar"),
    ("Tej serii nie da się tu przenieść na inny dzień", "This series can't be moved to another day here"), ("Nie ma już tego kalendarza", "This calendar is gone"),
    ("Wydarzenie zmieniło się gdzie indziej, więc zmiana nie została zapisana", "The event changed elsewhere, so your change was not saved"),
    ("Serwer nie przyjął wydarzenia (kod {})", "The server refused the event (code {})"), ("Zmiany czekają na wysłanie (kod {})", "Changes are waiting to be sent (code {})"),
    ("Dodaj wydarzenie", "Add event"), ("Nowe wydarzenie", "New event"), ("Zmień wydarzenie", "Edit event"),
    ("Początek", "Starts"), ("Koniec", "Ends"), ("Cały dzień", "All day"), ("Powtarzanie", "Repeat"), ("Przypomnienie", "Reminder"), ("Miejsce", "Place"),
    ("Nie powtarza się", "Does not repeat"), ("Codziennie", "Every day"), ("Co tydzień", "Every week"), ("Co miesiąc", "Every month"), ("Co rok", "Every year"),
    ("Jak w ustawieniach", "As in settings"), ("W chwili rozpoczęcia", "At the start"), ("5 minut wcześniej", "5 minutes before"), ("15 minut wcześniej", "15 minutes before"),
    ("30 minut wcześniej", "30 minutes before"), ("Godzinę wcześniej", "1 hour before"), ("Dzień wcześniej", "1 day before"),
    ("Bez przypomnienia", "No reminder"), ("Tego dnia o 9:00", "That day at 9:00"), ("Dzień wcześniej o 9:00", "The day before at 9:00"),
    ("Podaj dzień, na przykład {}", "Enter a day, for example {}"), ("Zapis dokończysz na stronie Google w przeglądarce.", "You finish saving on the Google page in the browser."),
    ("Zmiana obejmie wszystkie powtórzenia.", "The change applies to every occurrence."), ("Usunąć wydarzenie „{}”?", "Delete the event “{}”?"),
    ("To wydarzenie się powtarza. Usunąć tylko ten jeden termin?\n\nTak: tylko ten termin. Nie: wszystkie powtórzenia.", "This event repeats. Delete only this one date?\n\nYes: only this date. No: every occurrence."),
    ("Usunąć kalendarz „{}” razem z jego wydarzeniami?\n\nSą tylko na tym komputerze. Tego nie da się cofnąć.", "Delete the calendar “{}” together with its events?\n\nThey are only on this computer. This can't be undone."),
    ("Docko zapisuje tylko na tym komputerze.", "Docko saves only on this computer."), ("Podepnij konto iCloud…", "Connect an iCloud account…"),
    ("Kalendarz .ics: zostaje na swoim miejscu, a Docko", "Calendar .ics: the file stays where it is, and Docko"), ("odczytuje go od nowa co 5 minut, tylko do podglądu.", "reads it again every 5 minutes, for viewing only."),
    ("Zapisane logowanie iCloud .xml: podpina całe konto.", "Saved iCloud login .xml: connects the whole account."), ("To konto iCloud jest już podpięte", "This iCloud account is already connected"),
    ("W tym pliku nie ma logowania, które da się odczytać na tym komputerze", "This file has no login that can be read on this computer"),
    ("Większy", "Larger"), ("Mniejszy", "Smaller"), ("Zwykły rozmiar", "Normal size"), ("Usuń z pulpitu", "Remove from desktop"), ("Ustawienia", "Settings"), ("Ustawienia Docko", "Docko settings"),
    ("Ustawienia Windows", "Windows settings"), ("O tym komputerze", "About this PC"), ("Zakończ Docko", "Quit Docko"), ("Otwórz nowe okno", "Open new window"),
    ("Zamknij wszystkie okna", "Close all windows"), ("Zamknij okno", "Close window"), ("Schowaj pasek Windows", "Hide Windows taskbar"), ("Pokaż pasek Windows", "Show Windows taskbar"),
    ("Folder jest pusty", "Folder is empty"), ("Otwórz folder", "Open folder"), ("Otwórz kosz", "Open Recycle Bin"), ("Kosz jest pusty", "Recycle Bin is empty"), ("Opróżnij kosz ({})", "Empty Recycle Bin ({})"),
    ("Błąd w dock.toml: {}", "Error in dock.toml: {}"), ("Pulpit", "Desktop"), ("Kosz", "Recycle Bin"), ("Ikony obok zegara", "Tray icons"),
    // widgets
    ("Kalendarz", "Calendar"), ("Miesiąc i wydarzenia z podpiętych kalendarzy", "Month and events from your calendars"), ("Duży zegar", "Large clock"), ("Godzina i data", "Time and date"),
    ("Komputer", "Computer"), ("Procesor, pamięć i dysk", "CPU, memory and disk"), ("Procesor", "CPU"), ("Pamięć", "Memory"), ("Dysk C", "Disk C"),
    ("wolne na C", "free on C"), ("Bateria", "Battery"), ("Tydzień", "Week"), ("tydzień {week}", "week {week}"), ("Do Nowego Roku", "New Year countdown"),
    ("{days_until:01-01} dni", "{days_until:01-01} days"), ("do Nowego Roku", "until New Year"), ("Czas pracy", "Uptime"), ("od włączenia", "since startup"), ("brak", "none"), ("cisza", "muted"),
    ("Nic nie gra", "Nothing playing"), ("Brak wydarzeń", "No events"), ("Brak", "None"), ("Muzyka", "Music"), ("Głośność", "Volume"), ("Pogoda", "Weather"), ("Najbliższe wydarzenie", "Next event"),
    ("wpisz miasto", "enter a city"), ("pobieram", "loading"), ("nie znam tego miasta", "city not found"), ("brak danych o pogodzie", "no weather data"),
    ("bezchmurnie", "clear"), ("częściowe chmury", "partly cloudy"), ("pochmurno", "cloudy"), ("mgła", "fog"), ("mżawka", "drizzle"), ("deszcz", "rain"), ("śnieg", "snow"), ("burza", "thunderstorm"),
    ("Pamięć %", "RAM %"), ("Pamięć GB", "RAM GB"), ("Wolne GB", "Free GB"), ("Bateria %", "Battery %"), ("Godzina", "Time"), ("Dzień", "Day"), ("Od startu", "Uptime"), ("Dni do", "Days until"), ("Sieć ↓", "Net ↓"), ("Sieć ↑", "Net ↑"), ("Dysk", "Disk"),
    ("Wpisz nazwę widżetu", "Enter a widget name"), ("Wpisz tekst albo podpis", "Enter some text or a caption"), ("Odnośnik musi zaczynać się od https:// albo ms-settings:", "The link must start with https:// or ms-settings:"), ("zła nazwa", "invalid name"),
    // settings: tabs
    ("Wygląd", "Appearance"), ("Elementy", "Elements"), ("Widżety", "Widgets"), ("Kalendarze", "Calendars"), ("Programy", "Apps"), ("Szablony", "Themes"), ("Dodatki", "Extras"),
    ("Krycie tła", "Opacity"), ("Zaokrąglenie", "Rounding"), ("Rozmiar ikon", "Icon size"), ("Odstęp ikon", "Icon spacing"), ("Margines", "Padding"), ("Od dołu ekranu", "Edge distance"), ("Powiększenie", "Hover zoom"),
    ("Akcent", "Accent"), ("Tło", "Background"), ("Obwódka", "Border"), ("Tekst", "Text"),
    ("Wyspa", "Island"), ("Nad dolną krawędzią", "Floats above the edge"), ("Przy krawędzi", "Docked"), ("Niski, bez odstępu", "Low, no gap"), ("Szkło", "Glass"), ("Duży i przezroczysty", "Large and see-through"), ("Pasek u góry, dock na dole", "Top bar, dock below"),
    ("Styl", "Style"), ("Kolory i szkło", "Colors and glass"), ("Układ", "Layout"), ("Położenie", "Position"), ("Lewo", "Left"), ("Środek", "Center"), ("Prawo", "Right"), ("Dół", "Bottom"), ("Lewa", "Left"), ("Prawa", "Right"),
    ("Elementy docka", "Dock elements"), ("Chowaj pasek Windows", "Hide the Windows taskbar"), ("Wraca po zamknięciu docka", "It comes back when Docko is closed"),
    ("Zwijaj dock przy oknie na cały pulpit", "Tuck away behind maximized windows"), ("Wraca po najechaniu myszą na dół ekranu", "Move the mouse to the screen edge to bring it back"),
    ("Pokazuj otwarte programy", "Show open apps"), ("Także te, które nie są przypięte", "Including apps that aren't pinned"), ("Górny pasek", "Top bar"),
    ("Jak w macOS: nazwa programu, wyszukiwanie, szybkie ustawienia i zegar", "Like macOS: app name, search, quick settings and clock"), ("Widżety na górnym pasku", "Widgets on the top bar"),
    ("Zamiast na docku; działa, gdy górny pasek jest włączony", "Instead of the dock; needs the top bar turned on"), ("Fala ikon", "Icon wave"), ("Pod kursorem rosną też sąsiednie ikony", "Neighboring icons grow under the cursor too"),
    ("Zegar", "Clock"), ("Godzina po prawej stronie docka", "Time at the end of the dock"), ("Data", "Date"), ("Dzień tygodnia i data pod zegarem", "Weekday and date below the clock"),
    // settings: extras
    ("Zachowanie", "Behavior"), ("Na docku", "On the dock"), ("Uruchamiaj razem z Windows", "Start with Windows"), ("Docko startuje po zalogowaniu", "Docko starts when you sign in"),
    ("Podgląd okien", "Window previews"), ("Miniatury po najechaniu na ikonę", "Thumbnails when you hover an icon"), ("Przeciąganie ikon", "Drag icons"), ("Zmienia kolejność i przypina programy", "Reorder icons and pin apps"),
    ("Lista plików folderu", "Folder file list"), ("Klik w folder na docku rozwija pliki", "Click a folder on the dock to see its files"), ("Skrót Ctrl+Alt+D", "Ctrl+Alt+D shortcut"), ("Wysuwa zwinięty dock", "Brings out the tucked dock"),
    ("Przypomnienia", "Reminders"), ("Przed wydarzeniem z podpiętych kalendarzy", "Before events from your calendars"), ("Dock na każdym monitorze", "Dock on every monitor"), ("Każdy dodatkowy zajmuje osobno pamięć", "Each extra one uses its own memory"),
    ("Przycisk pokazuje na chwilę pasek Windows", "Button that briefly shows the taskbar"), ("Prawy przycisk myszy opróżnia", "Right-click to empty it"), ("Tytuł, pauza i następny utwór", "Title, pause and next track"),
    ("Kółko zmienia, klik wycisza", "Scroll to change, click to mute"), ("Z podpiętych kalendarzy", "From your calendars"), ("Wpisane miasto trafia do Open-Meteo.com", "The city is sent to Open-Meteo.com"),
    ("Miasto", "City"), ("Krawędź ekranu", "Screen edge"), ("Przypomnienia są domyślnie 10 minut wcześniej;", "Reminders appear 10 minutes before by default;"), ("czas zmienisz w pliku ustawień: przypomnienie_min.", "change it in the settings file: przypomnienie_min."),
    // settings: calendars
    ("Podepnij kalendarz", "Connect a calendar"), ("Podpięte", "Connected"), ("Nie masz jeszcze podpiętych kalendarzy", "No calendars connected yet"), ("Hasła i linki trzyma Windows, nie plik ustawień.", "Passwords and links are kept by Windows, not in a file."),
    ("Hasło", "Password"), ("Serwer", "Server"), ("Login", "User name"), ("Nazwa", "Name"), ("Inny link", "Other link"), ("Plik", "File"),
    ("Potrzebne jest hasło do aplikacji, nie zwykłe hasło Apple ID.", "Use an app-specific password, not your Apple ID password."), ("Na stronie Apple: Logowanie i ochrona, potem", "On Apple's page: Sign-In and Security, then"), ("Hasła do aplikacji.", "App-Specific Passwords."),
    ("W ustawieniach Kalendarza Google wybierz swój kalendarz,", "In Google Calendar settings choose your calendar,"), ("potem Integrowanie kalendarza i skopiuj", "then Integrate calendar and copy the"), ("Tajny adres w formacie iCal.", "Secret address in iCal format."),
    ("W ustawieniach Outlooka: Kalendarz, Udostępnione kalendarze,", "In Outlook settings: Calendar, Shared calendars,"), ("Opublikuj kalendarz. Skopiuj link ICS.", "Publish a calendar. Copy the ICS link."), ("Każdy, kto zna ten link, widzi kalendarz.", "Anyone with this link can see the calendar."),
    ("Dowolny serwer CalDAV: Nextcloud, Fastmail, Synology i inne.", "Any CalDAV server: Nextcloud, Fastmail, Synology and others."), ("Najlepiej utwórz na nim osobne hasło do aplikacji.", "It's best to create a separate app password there."),
    ("Link do pliku .ics, zaczyna się od https:// albo webcal://", "Link to an .ics file, starts with https:// or webcal://"), ("Na przykład plan zajęć, mecze albo święta.", "For example a timetable, matches or holidays."),
    ("Uzupełnij pole {}", "Fill in the field: {}"), ("Podpięto, pobieram wydarzenia. Wynik zobaczysz na liście", "Connected, loading events. See the list for the result"), ("Pobieram wydarzenia", "Loading events"),
    ("Pobieram wydarzenia…", "Loading events…"), ("Jeszcze nie pobrano", "Not loaded yet"), ("Wydarzenia: {} • {}", "Events: {} • {}"),
    ("Nie udało się zaszyfrować wydarzeń", "Couldn't encrypt the events"), ("Windows nie zapisał hasła w Menedżerze poświadczeń", "Windows didn't save the password in Credential Manager"),
    ("Serwer odrzucił login lub hasło", "The server rejected the user name or password"), ("Adres musi zaczynać się od https:// albo webcal://", "The address must start with https:// or webcal://"), ("Zły adres serwera", "Invalid server address"),
    ("Ten adres nie jest szyfrowany. Użyj https://", "This address isn't encrypted. Use https://"), ("Brak połączenia. Sprawdź internet i adres", "No connection. Check the internet and the address"), ("Brak połączenia z serwerem", "Can't connect to the server"),
    ("Połączenie zostało przerwane", "The connection was interrupted"), ("Plik jest za duży", "The file is too large"), ("Obce przekierowanie, nie wysłano tam hasła", "Unexpected redirect, password not sent"), ("Za dużo przekierowań", "Too many redirects"),
    ("To zwykła strona, nie link do kalendarza", "This is a web page, not a calendar link"), ("Pod tym adresem nie ma kalendarza (kod 404)", "No calendar at this address (code 404)"), ("Serwer nie oddał kalendarza (kod {})", "The server didn't return the calendar (code {})"),
    ("Nie znaleziono kalendarzy na tym serwerze", "No calendars found on this server"), ("Na tym koncie nie ma kalendarzy", "This account has no calendars"), ("Niezrozumiała odpowiedź serwera (kod {})", "Unexpected server response (code {})"),
    ("Niezrozumiała odpowiedź serwera", "Unexpected server response"), ("Konto nie ma kalendarzy z wydarzeniami", "The account has no event calendars"), ("Serwer nie oddał wydarzeń (kod {})", "The server didn't return events (code {})"),
    ("Brak zapisanego hasła. Podepnij jeszcze raz", "No saved password. Connect again"), ("Nie znaleziono pliku", "File not found"), ("To nie jest plik kalendarza .ics", "This isn't an .ics calendar file"), ("Błąd odczytu kalendarza", "Couldn't read the calendar"),
    // settings: widgets, apps, themes
    ("Zmień widżet", "Edit widget"), ("Nowy widżet", "New widget"), ("Podpis", "Caption"), ("Odnośnik", "Link"), ("Pasek", "Bar"), ("Wstaw dane, które same się odświeżają", "Insert live data"), ("Tak będzie wyglądał", "Preview"), ("Ikona", "Icon"),
    ("Odnośnik jest opcjonalny: https:// albo ms-settings:", "The link is optional: https:// or ms-settings:"), ("Data: {days_until:12-24} (co roku) albo {days_until:2027-06-30}", "Dates: {days_until:12-24} (every year) or {days_until:2027-06-30}"),
    ("W użyciu", "In use"), ("Dostępne", "Available"), ("Dodaj coś z listy obok albo stwórz własny", "Add one from the list or create your own"), ("Wszystkie widżety są już w użyciu", "All widgets are already in use"), ("brak pliku widżetu", "widget file missing"),
    ("Na pasku", "On the bar"), ("Na pulpicie", "On the desktop"), ("Zapisz obecny wygląd", "Save the current look"), ("Moje szablony", "My themes"), ("Nie masz jeszcze szablonów", "No themes yet"),
    ("Szablon to jeden plik: kolory, rozmiary, elementy i widżety docka.", "A theme is one file: colors, sizes, elements and widgets."), ("Wyślij go komuś albo wczytaj plik od kogoś.", "Send it to someone or import one you received."),
    ("Przypięte programy i układ pulpitu nie trafiają do pliku.", "Pinned apps and the desktop layout aren't included."), ("Wczytany szablon najpierw pojawia się na liście obok.", "An imported theme first appears in the list."), ("Dock zmieni się dopiero po kliknięciu Zastosuj.", "The dock changes only when you click Apply."),
    ("Przypięte", "Pinned"), ("Otwarte teraz", "Open now"), ("Nic nie jest przypięte", "Nothing is pinned"), ("Wszystkie otwarte programy są już przypięte", "All open apps are already pinned"),
    ("Przypnij", "Pin"), ("Dodaj program", "Add app"), ("Dodaj folder", "Add folder"), ("Zapisz", "Save"), ("Dodaj", "Add"), ("Stwórz własny widżet", "Create a widget"), ("Otwórz folder z widżetami", "Open widgets folder"), ("Anuluj", "Cancel"),
    ("Wybierz plik i podepnij", "Choose a file and connect"), ("Podepnij", "Connect"), ("Otwórz stronę", "Open page"), ("Odśwież teraz", "Refresh now"), ("Pokaż kalendarz na pulpicie", "Show calendar on desktop"),
    ("Zastosuj", "Apply"), ("Udostępnij wszystkie w jednym pliku", "Share all in one file"), ("Wczytaj z pliku", "Import from file"),
    // settings: tools
    ("Narzędzia", "Tools"), ("Narzędzia pod skrótem klawiszowym", "Tools with a keyboard shortcut"), ("Kliknij skrót, żeby go zmienić. Wyłączone narzędzie zwalnia swój skrót.", "Click a shortcut to change it. A tool that's off frees its shortcut."),
    ("Szukajka programów", "App search"), ("Wpisz początek nazwy i naciśnij Enter", "Type the start of a name and press Enter"), ("Próbnik kolorów", "Color picker"), ("Kliknij punkt na ekranie, a kod koloru trafi do schowka", "Click any point on the screen to copy its color code"),
    ("Tekst z ekranu", "Text from screen"), ("Zaznacz fragment, a tekst trafi do schowka. Czyta go Windows, bez internetu", "Select an area to copy its text. Windows reads it, with no internet"), ("Okno zawsze na wierzchu", "Window always on top"), ("Przypina aktywne okno, a drugi raz odpina", "Pins the active window; press again to unpin"),
    ("Nie usypiaj", "Keep awake"), ("Komputer nie zasypia, a ekran nie gaśnie, dopóki to włączone", "The computer and screen stay on while this is on"), ("Naciśnij skrót", "Press a shortcut"), ("Ten skrót jest zajęty przez inny program. Kliknij go i wybierz inny", "Another app uses this shortcut. Click it and choose another"),
    ("Użyj Ctrl, Alt lub Win razem z literą, cyfrą, spacją albo F1-F24", "Use Ctrl, Alt or Win with a letter, digit, Space or F1-F24"), ("Ten skrót wpisuje na Twojej klawiaturze znak {}. Wybierz inny", "On your keyboard this shortcut types {}. Choose another"),
    // tool windows
    ("Wystarczy początek albo pierwsze litery słów", "The start or the words' first letters are enough"), ("Wczytuję listę programów", "Loading apps"), ("Spróbuj krótszego fragmentu nazwy", "Try a shorter part of the name"),
    ("Strzałki: wybór   •   Enter: uruchom   •   Esc: zamknij", "Arrows: select   •   Enter: open   •   Esc: close"), ("Klik kopiuje, Esc anuluje", "Click copies, Esc cancels"), ("Zaznacz fragment z tekstem   •   Enter: cały ekran   •   Esc: anuluj", "Select an area with text   •   Enter: whole screen   •   Esc: cancel"),
    ("Skopiowano {}", "Copied {}"), ("Skopiowano tekst", "Text copied"), ("Nie znaleziono tekstu", "No text found"), ("Zaznacz większy fragment albo powiększ tekst", "Select a larger area or zoom in"), ("Nie udało się rozpoznać tekstu", "Couldn't read the text"), ("Sprawdź języki w Ustawieniach Windows", "Check languages in Windows Settings"), ("Schowek jest zajęty, spróbuj jeszcze raz", "The clipboard is busy, try again"),
    ("Okno jest zawsze na wierzchu", "Window is always on top"), ("Okno nie jest już na wierzchu", "Window is no longer on top"), ("Najpierw kliknij okno, które chcesz przypiąć", "First click the window you want to pin"), ("Windows nie pozwala przypiąć tego okna", "Windows won't let this window be pinned"),
    // search, zones and profiles
    ("Wpisz nazwę programu", "Type to search"), ("Nic nie znaleziono", "Nothing found"), ("Szukam plików", "Looking for files"), ("Polecenie", "Command"), ("Enter kopiuje wynik", "Enter copies the result"), ("Przełącz profil", "Switch profile"),
    ("Zablokuj komputer", "Lock computer"), ("Uśpij komputer", "Put computer to sleep"), ("Uruchom ponownie komputer", "Restart computer"), ("Wyłącz komputer", "Shut down computer"), ("Uruchomić komputer ponownie?", "Restart the computer?"), ("Wyłączyć komputer?", "Shut down the computer?"),
    ("Strefy okien", "Window zones"), ("Przeciągnij okno z klawiszem Shift, a wskoczy w wybraną część ekranu", "Hold Shift while dragging a window to snap it into a zone"), ("Szukajka pokazuje też:", "App search also shows:"), ("Obliczenia", "Calculations"), ("Pliki", "Files"), ("Polecenia", "Commands"),
    ("Profil", "Profile"), ("Profile", "Profiles"), ("Profil: {}", "Profile: {}"), ("Zapisz obecny układ jako profil", "Save the current layout as a profile"), ("Moje profile", "My profiles"), ("Nie masz jeszcze profili", "No profiles yet"), ("Włączony", "Active"), ("Przełącz", "Switch"),
    ("Profil to osobny dock: własny wygląd, programy i widżety.", "A profile is its own dock: look, apps and widgets."), ("Na przykład jeden do pracy, a drugi do gier.", "For example, one for work and one for games."), ("Zmiany zapisują się w profilu, który jest włączony.", "Changes are saved in the active profile."),
    ("Przełączysz go tutaj, w menu docka albo w szukajce.", "Switch here, in the dock's menu or in app search."), ("Język, dodatki, narzędzia i kalendarze są wspólne.", "Language, extras, tools and calendars are shared."),
    ("Wpisz nazwę profilu", "Enter a profile name"), ("Profil „{}” już istnieje", "Profile “{}” already exists"), ("Nie ma profilu „{}”", "There is no profile “{}”"), ("Profil „{}” jest zapisany i włączony", "Profile “{}” is saved and active"), ("Usunąć profil „{}”?\n\nJego układ docka zniknie. Tego nie da się cofnąć.", "Delete the profile “{}”?\n\nIts dock layout will be gone. This can't be undone."),
    ("Ikona Docko", "Docko icon"), ("Otwiera ustawienia; prawy przycisk pokazuje menu", "Opens settings; right-click for the menu"), ("Ikona Windows", "Windows icon"), ("Zablokuj, uśpij, zamknij, uruchom ponownie; prawy przycisk otwiera menu Start", "Lock, sleep, shut down, restart; right-click opens Start"), ("Zablokuj", "Lock"), ("Uśpij", "Sleep"), ("Zamknij", "Shut down"), ("Uruchom ponownie", "Restart"),
    // settings: settings tab
    ("Ustawienia programu", "App settings"), ("Język", "Language"), ("Zmienia się od razu, w całym programie", "Changes right away, everywhere in the app"), ("Domyślny wygląd", "Default look"), ("Przywraca kolory, rozmiary i elementy. Programy i widżety zostają", "Resets colors, sizes and elements. Apps and widgets stay"), ("Przywróć", "Reset"),
    ("Pliki użytkownika", "Your files"), ("Folder z ustawieniami, widżetami i szablonami albo sam dock.toml do edycji", "The folder with settings, widgets and themes, or just dock.toml to edit"), ("Otwórz plik", "Open file"), ("Wyłącz Docko", "Quit Docko"), ("Pasek Windows wróci na miejsce", "The Windows taskbar comes back"), ("Zakończ", "Quit"),
    // messages and questions
    ("Nie udało się zapisać: {}", "Couldn't save: {}"), ("Docko uruchomi się po zalogowaniu", "Docko will start when you sign in"), ("Docko nie uruchomi się samo", "Docko won't start on its own"), ("Najpierw wpisz miasto", "Enter a city first"),
    ("Najpierw zapisz jakiś szablon", "Save a theme first"), ("Gotowe, możesz wysłać plik: {}", "Done, you can send the file: {}"), ("Dodano szablon do listy", "Theme added to the list"), ("Dodano szablony: {}", "Themes added: {}"), ("Zapisano szablon „{}”", "Theme “{}” saved"),
    ("To nie jest plik z szablonem docka", "This isn't a Docko theme file"), ("Plik nie zawiera szablonów", "The file contains no themes"), ("Bez nazwy", "Untitled"), ("Plik jest za duży na szablon", "The file is too large for a theme"), ("Nie udało się odczytać pliku", "Couldn't read the file"), ("Wpisz nazwę szablonu", "Enter a theme name"), ("szablony-docka", "dock-themes"),
    ("Przywrócić domyślne kolory, rozmiary i elementy docka?\n\nPrzypięte programy i widżety zostaną.", "Reset the dock's colors, sizes and elements?\n\nPinned apps and widgets will stay."),
    ("Usunąć widżet „{}”?\n\nTego nie da się cofnąć.", "Delete the widget “{}”?\n\nThis can't be undone."),
    ("Usunąć szablon „{}”?\n\nObecny wygląd docka się nie zmieni. Usunięcia nie da się cofnąć.", "Delete the theme “{}”?\n\nThe dock's current look won't change. This can't be undone."),
    ("Odpiąć kalendarz „{}”?\n\nWydarzenia zostaną na koncie lub w pliku. Docko usunie tylko swoją kopię i zapisane hasło lub link.", "Disconnect the calendar “{}”?\n\nEvents stay in your account or file. Docko only removes its own copy and the saved password or link."),
    ("Szablon docka", "Docko theme"), ("Zapisz szablon do wysłania", "Save a theme to share"), ("Wczytaj szablon", "Import a theme"), ("Programy i skróty", "Apps and shortcuts"), ("Wybierz program", "Choose an app"), ("Wybierz plik kalendarza", "Choose a calendar file"),
    ("W pliku ustawień jest błąd. Zmiana tutaj go naprawi, a stary plik zostanie jako dock-bledny.toml.", "The settings file has an error. A change here fixes it; the old file is kept as dock-bledny.toml."), ("błąd szablonu", "template error"),
    // installer
    ("Nie znaleziono folderu programów", "Programs folder not found"), ("Zamknij działające Docko i spróbuj jeszcze raz.", "Close the running Docko and try again."), ("Nie udało się zapisać plików: {}", "Couldn't write the files: {}"), ("Nie udało się dodać skrótu: {}", "Couldn't add the shortcut: {}"), ("zły folder", "invalid folder"),
    ("Odinstaluj Docko", "Uninstall Docko"),
    ("Odinstaluj", "Uninstall"),
    ("Docko odinstalowane", "Docko uninstalled"),
    ("Ustawienia, widżety, profile i podpięte kalendarze", "Settings, widgets, profiles and connected calendars"),
    ("Zostaw", "Keep"),
    ("Usuń", "Delete"),
    ("Zostaną usunięte na zawsze.", "They will be deleted forever."),
    ("Zostaną i wrócą po ponownej instalacji.", "They stay and come back after reinstalling."),
    ("Wydarzenia na kontach kalendarzy zostaną.", "Events in your calendar accounts stay."),
    ("Pasek Windows wróci na miejsce.", "The Windows taskbar will come back."),
    ("Ustawienia też zostały usunięte.", "Your settings were deleted too."),
    ("Ustawienia zostały na tym komputerze.", "Your settings are still on this computer."),
    ("Zainstaluj Docko", "Install Docko"), ("Zainstaluj", "Install"), ("Bez zmian", "No change"), ("Skrót pojawi się w menu Start.", "A shortcut will appear in the Start menu."),
    ("Windows poprosi o zgodę administratora.", "Windows will ask for administrator permission."), ("Nie udało się zapisać języka: {}", "Couldn't save the language: {}"),
    ("Windows nie dostał zgody administratora. Nic nie zmieniono.", "Windows didn't get administrator permission. Nothing was changed."),
    ("Docko instaluje się teraz w folderze Program Files, a ustawienia trzyma osobno. Przenieść je tam?\n\nWindows poprosi o zgodę administratora. Ustawienia, widżety i profile zostaną.", "Docko is now installed in Program Files and keeps its settings separately. Move it there?\n\nWindows will ask for administrator permission. Your settings, widgets and profiles will stay."),
    ("Nie udało się przenieść ustawień: {}\n\nStare zostały na swoim miejscu.", "Couldn't move the settings: {}\n\nThe old ones are still in their place."),
    ("Ta kopia programu nie jest zainstalowana, więc nie ma czego odinstalować.", "This copy isn't installed, so there is nothing to uninstall."),
    // clipboard
    ("Historia schowka", "Clipboard history"), ("Skopiuj tekst lub obraz, a pojawi się tutaj", "Copy text or an image and it shows up here"), ("Wyczyść", "Clear"), ("Wiersze: {}", "Lines: {}"), ("Znaki: {}", "Characters: {}"), ("Obraz", "Image"),
    ("Enter wkleja   •   Delete usuwa   •   Esc zamyka", "Enter pastes   •   Delete removes   •   Esc closes"), ("Ostatnio skopiowane teksty i obrazy. Tylko w pamięci, bez haseł z menedżerów", "Recently copied text and images. In memory only, skips password managers"),
    // automation
    ("Automatyka", "Automation"), ("Dock", "Dock"), ("Automatyczne profile", "Automatic profiles"),
    ("Jasny i ciemny motyw", "Light and dark theme"), ("Kolory docka zmieniają się razem z Windows", "Dock colors change along with Windows"), ("Motyw jak w Windows", "Match Windows theme"), ("Start z Windows", "Start with Windows"),
    ("Liczniki na ikonach", "Badges on icons"), ("Liczba z tytułu okna albo kropka, gdy program woła", "Number from the window title, or a dot when an app calls"),
    ("Minutnik", "Timer"), ("Ikona na docku; kółko myszy zmienia minuty", "Icon on the dock; the mouse wheel changes minutes"), ("Zatrzymaj", "Stop"), ("Dodaj 5 min", "Add 5 min"), ("Minęło {} min", "{} min are up"),
    ("Układ okien", "Window layout"), ("Ikona otwiera i rozstawia zapamiętane programy", "Icon opens and arranges your saved apps"), ("Układ okien razem z profilem", "Window layout with profile"), ("Zmiana profilu rozstawia jego okna", "Switching profiles arranges its windows"),
    ("Rozstaw okna", "Arrange windows"), ("Zapamiętaj ten układ", "Save this layout"), ("Zapamiętano układ, okna: {}", "Layout saved, windows: {}"), ("Rozstawiono okna: {}, nie udało się: {}", "Windows arranged: {}, failed: {}"), ("Rozstawiono okna: {}", "Windows arranged: {}"),
    ("Najpierw ustaw okna i zapamiętaj ich układ", "Arrange your windows and save the layout first"), ("Nie ma okien do zapamiętania", "There are no windows to save"), ("Układ okien zapamiętasz prawym przyciskiem na jego ikonie.", "Right-click the layout icon to save a window layout."),
    ("Profil w czasie gry", "Profile while gaming"), ("Gry ze Steam, Epic, Xbox, GOG i pełnoekranowe", "Steam, Epic, Xbox, GOG and full-screen games"), ("Profil o wybranej porze", "Profile at set hours"), ("Na przykład praca od 8:00 do 16:00", "For example work from 8:00 to 16:00"),
    ("Dodatkowy monitor", "Extra monitor"), ("Włącz profil", "Switch to"), ("Taki sam", "Same"), ("Zegar i muzyka", "Clock and music"), ("Wybierz", "Choose"), ("Od – do", "From – to"), ("Zwykły", "Regular"),
    ("Potem Docko samo wraca do poprzedniego profilu.", "Afterwards Docko returns to the previous profile."), ("Gra jest ważniejsza niż pora dnia.", "A game takes priority over the time of day."), ("Najpierw zapisz profil na karcie Profile", "Save a profile on the Profiles tab first"),
    // suggesting an idea
    ("Zgłoś pomysł", "Suggest an idea"), ("Tytuł", "Title"), ("Co ma robić Docko i kiedy się przyda", "What should Docko do, and when would it help"), ("Dalej na GitHubie", "Continue on GitHub"),
    ("Otworzy się GitHub z gotowym zgłoszeniem.", "GitHub will open with your idea filled in."), ("Zatwierdzisz je tam zielonym przyciskiem.", "Submit it there with the green button."), ("Potrzebne jest konto GitHub, a zgłoszenie zobaczy każdy.", "You need a GitHub account, and anyone can see the idea."),
    ("Wpisz tytuł pomysłu", "Enter a title for your idea"), ("Opis jest za długi. Skróć go, a resztę dopiszesz na GitHubie", "The description is too long. Shorten it and add the rest on GitHub"), ("Zatwierdź zgłoszenie w przeglądarce", "Submit the idea in your browser"),
    // updates
    ("Wersja {}", "Version {}"), ("Dostępna {}", "{} available"), ("Masz najnowszą", "Up to date"),
    ("Aktualizacje", "Updates"), ("Raz dziennie sprawdza i pyta przed instalacją", "Checks once a day and asks before installing"), ("Sprawdź aktualizacje", "Check for updates"), ("Sprawdzam, czy jest nowa wersja", "Checking for a new version"),
    ("Ta wersja nie ma jeszcze adresu aktualizacji", "This version has no update address yet"), ("Masz najnowszą wersję Docko.", "You have the latest version of Docko."), ("Zły opis wersji", "Invalid version file"), ("Nie udało się sprawdzić aktualizacji: {}", "Couldn't check for updates: {}"),
    ("Jest nowa wersja Docko: {}\n\n{}Pobrać ją i zainstalować? Windows poprosi o zgodę administratora, Docko uruchomi się ponownie, a ustawienia zostaną.", "A new version of Docko is available: {}\n\n{}Download and install it? Windows will ask for administrator permission, Docko will restart and your settings will stay."), ("Pobrany plik jest uszkodzony albo podmieniony. Nic nie zmieniono.", "The downloaded file is damaged or was tampered with. Nothing was changed."),
    // gallery, undo, publishing, backup
    ("Galeria stylów od innych", "Styles from others"), ("Style od innych", "Styles from others"), ("Odśwież", "Refresh"), ("Cofnij styl", "Undo style"), ("Autor: {}", "By {}"), ("Pobieram style", "Loading styles"),
    ("Nie ma tu jeszcze stylów. Opublikuj swój na karcie Szablony", "No styles here yet. Publish yours on the Themes tab"), ("Dodano do Twoich szablonów: {}", "Added to your themes: {}"), ("Nie ma już czego cofnąć", "There's nothing left to undo"),
    ("GitHub odpowiedział inaczej niż zwykle. Spróbuj później", "GitHub sent an unexpected answer. Try again later"), ("GitHub ogranicza pobieranie. Spróbuj za godzinę", "GitHub is limiting downloads. Try again in an hour"), ("Nie udało się pobrać galerii. Sprawdź internet", "Couldn't load the gallery. Check your internet"),
    ("Opublikuj w galerii", "Publish in the gallery"), ("Zapisz jako plik", "Save as a file"), ("Schowek jest zajęty. Spróbuj jeszcze raz", "The clipboard is busy. Try again"), ("Styl jest w schowku. Wklej go w formularzu i zatwierdź", "The style is on the clipboard. Paste it into the form and submit"),
    ("Opublikować styl „{}” w galerii?\n\nOtworzy się formularz na GitHubie. Potrzebne jest konto, a styl, teksty widżetów i nazwa konta będą publiczne. Odnośniki do stron znikną z widżetów.\n\nStyl wyślesz dopiero w przeglądarce.", "Publish the style “{}” in the gallery?\n\nA form on GitHub will open. You need an account, and the style, widget texts and account name will be public. Links to websites will be removed from widgets.\n\nNothing is sent until you submit it in the browser."),
    ("Kopia ustawień", "Settings backup"), ("Wygląd, programy, widżety i profile w jednym pliku, bez kalendarzy", "Look, apps, widgets and profiles in one file, without calendars"), ("Wczytaj", "Restore"), ("kopia", "backup"), ("Kopia ustawień Docko", "Docko settings backup"), ("Zapisz kopię ustawień", "Save settings backup"), ("Wczytaj kopię ustawień", "Restore settings backup"),
    ("Zapisano kopię, plików: {}. Nie udostępniaj jej, bo zawiera listę programów", "Backup saved, files: {}. Don't share it, it lists your apps"), ("Przywrócono ustawienia z kopii", "Settings restored from the backup"),
    ("Przywrócić ustawienia z tej kopii?\n\nZastąpi wygląd, programy, widżety, szablony, profile i układy okien. Obecne zapisze obok jako kopia-przed-przywroceniem.toml. Kalendarze zostaną.\n\nWczytuj tylko własne kopie.", "Restore settings from this backup?\n\nIt will replace the look, apps, widgets, themes, profiles and window layouts. The current ones will be saved next to Docko as kopia-przed-przywroceniem.toml. Calendars will stay.\n\nOnly restore your own backups."),
    ("Plik jest za duży na kopię ustawień", "This file is too large to be a settings backup"), ("Najpierw popraw błąd w pliku ustawień", "Fix the error in the settings file first"), ("To nie jest kopia ustawień Docko albo plik jest uszkodzony. Nic nie zmieniono", "This isn't a Docko settings backup, or the file is damaged. Nothing was changed"),
    // groups
    ("Rozdziel grupę", "Split group"), ("Połącz w grupę", "Group"), ("Nazwa grupy. Programy zaznacz kliknięciem po lewej", "Group name. Click apps on the left to select them"), ("Zaznacz po lewej co najmniej dwa programy", "Select at least two apps on the left"), ("Wpisz nazwę grupy", "Enter a group name"),
    ("Folder nie może być w grupie. Odznacz go", "A folder can't be in a group. Deselect it"), ("Grupa „{}” jest na docku", "Group “{}” is on the dock"), ("Grupa jest rozdzielona, programy wróciły na listę", "Group split, its apps are back on the list"),
    // welcome screen
    ("Witaj w Docko", "Welcome to Docko"), ("Bez paska Windows", "Hide taskbar"), ("Wybierz język, wygląd", "Choose a language, look"), ("i programy. Zmiany widać", "and apps. Changes show"), ("od razu na podglądzie.", "in the preview right away."), ("Resztę ustawisz potem:", "Set up the rest later:"), ("kliknij ikonę Docko", "click the Docko icon"), ("na docku.", "on the dock."),
    ("Programy na docku", "Apps on the dock"), ("Dodasz je później na karcie Programy", "You can add them later on the Apps tab"), ("Gotowe", "Done"),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every Polish text in the program has a translation
    #[test]
    fn everything_is_translated() {
        let mut missing = vec![];
        for e in std::fs::read_dir("src").unwrap().flatten().filter(|e| e.file_name() != "lang.rs") {
            let text = std::fs::read_to_string(e.path()).unwrap();
            for l in text.split("#[cfg(test)]").next().unwrap().lines().map(str::trim).filter(|l| !l.starts_with("//") && !l.contains("expect(")) {
                let l = l.split(" // ").next().unwrap();
                for s in l.replace("\\\"", "'").split('"').skip(1).step_by(2) {
                    let s = s.replace("\\n", "\n").trim_end_matches('\0').replace("\\0", "");
                    // {n} from format! is {} in the table
                    let any: String = s.split_inclusive('}').map(|p| p.rfind('{').map_or(p.to_string(), |i| format!("{}{{}}", &p[..i]))).collect();
                    if s.chars().any(|c| "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ".contains(c)) && exact(&s).is_none() && exact(&any).is_none() && s != "eksplorator plików" {
                        missing.push(format!("{:?}: {s}", e.file_name()));
                    }
                }
            }
        }
        assert!(missing.is_empty(), "{missing:#?}");
        for (i, e) in EN.iter().enumerate() {
            assert!(!EN[..i].iter().any(|o| o.0 == e.0), "powtórzone: {}", e.0);
            assert_eq!(e.0.matches("{}").count(), e.1.matches("{}").count(), "{}", e.0);
        }
    }

    #[test]
    fn a_language_from_a_file() {
        assert!(valid(&template()) && read(&template()).unwrap().1.is_empty());
        // every text is in the template and comes back under its own key
        let full = template().replace(" = \"\"\n", " = \"X\"\n");
        let plain = EN.iter().filter(|e| !e.1.contains("{}")).count();
        assert_eq!(read(&full).unwrap().1.len(), plain);
        let (name, t) = read("name = 'Deutsch'\n[texts]\n\"Settings\" = \"Einstellungen\"\n\"Unknown\" = \"x\"\n\"Events: {}\" = \"kaputt\"").unwrap();
        assert_eq!((name.as_str(), t.get("Ustawienia"), t.len()), ("Deutsch", Some(&"Einstellungen"), 1));
        assert!(read("name = ''\n[texts]").is_none() && path("../dock").is_none());
    }

    #[test]
    fn messages_with_inserted_text() {
        let m = |s: &str| EN.iter().find_map(|e| fill(e.0, e.1, s).filter(|_| e.0.contains("{}")));
        assert_eq!(m("Zapisano szablon „Mój {1}”").as_deref(), Some("Theme “Mój {1}” saved"));
        assert_eq!(m("Wydarzenia: 12 • 10:30").as_deref(), Some("Events: 12 • 10:30"));
        assert_eq!(m("Uzupełnij pole Hasło").as_deref(), Some("Fill in the field: Password"));
        assert_eq!(m("coś innego"), None);
    }
}

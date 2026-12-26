//! Język programu. Teksty w kodzie są polskie; angielskie zamienniki wstawia tabela, dopiero przy pokazywaniu.
//! W plikach i w pamięci podręcznej zostają polskie, więc zmiana języka działa od razu.
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::HSTRING;

static POLISH: AtomicBool = AtomicBool::new(false);

pub fn set(code: &str) {
    POLISH.store(code == "pl", Ordering::Relaxed);
}

pub fn polish() -> bool {
    POLISH.load(Ordering::Relaxed)
}

/// Język z pliku ustawień, dla procesów bez docka
pub fn init() {
    let c = std::fs::read_to_string(crate::config::path()).ok().and_then(|t| crate::config::parse(&t).ok()).unwrap_or_default();
    set(&c.jezyk);
}

/// Stały tekst z programu. Nieznany (np. nazwa od użytkownika) wraca bez zmian.
pub fn tr(s: &str) -> &str {
    if polish() { s } else { exact(s).unwrap_or(s) }
}

fn exact(s: &str) -> Option<&'static str> {
    EN.iter().find(|e| e.0 == s).map(|e| e.1)
}

/// Komunikat, w który wstawiono już nazwę albo liczbę
pub fn message(s: &str) -> String {
    if polish() {
        return s.into();
    }
    exact(s).map(String::from).or_else(|| EN.iter().filter(|e| e.0.contains("{}")).find_map(|e| fill(e.0, e.1, s))).unwrap_or_else(|| s.into())
}

/// Dopasowuje tekst do wzoru z {} i przenosi wstawki do tłumaczenia (też tłumaczone, bo bywają opisem błędu)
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

/// Dla menu i okien systemowych
pub fn wide(s: &str) -> HSTRING {
    HSTRING::from(message(s))
}

const EN: &[(&str, &str)] = &[
    // kalendarz i zegar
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
    // menu
    ("Większy", "Larger"), ("Mniejszy", "Smaller"), ("Usuń z pulpitu", "Remove from desktop"), ("Ustawienia", "Settings"), ("Ustawienia Docko", "Docko settings"),
    ("Ustawienia Windows", "Windows settings"), ("O tym komputerze", "About this PC"), ("Zakończ Docko", "Quit Docko"), ("Otwórz nowe okno", "Open new window"),
    ("Zamknij wszystkie okna", "Close all windows"), ("Zamknij okno", "Close window"), ("Schowaj pasek Windows", "Hide Windows taskbar"), ("Pokaż pasek Windows", "Show Windows taskbar"),
    ("Folder jest pusty", "Folder is empty"), ("Otwórz folder", "Open folder"), ("Otwórz kosz", "Open Recycle Bin"), ("Kosz jest pusty", "Recycle Bin is empty"), ("Opróżnij kosz ({})", "Empty Recycle Bin ({})"),
    ("Błąd w dock.toml: {}", "Error in dock.toml: {}"), ("Pulpit", "Desktop"), ("Kosz", "Recycle Bin"), ("Ikony obok zegara", "Tray icons"),
    // widżety
    ("Kalendarz", "Calendar"), ("Miesiąc i wydarzenia z podpiętych kalendarzy", "Month and events from your calendars"), ("Duży zegar", "Large clock"), ("Godzina i data", "Time and date"),
    ("Komputer", "Computer"), ("Procesor, pamięć i dysk", "CPU, memory and disk"), ("Procesor", "CPU"), ("Pamięć", "Memory"), ("Dysk C", "Disk C"),
    ("wolne na C", "free on C"), ("Bateria", "Battery"), ("Tydzień", "Week"), ("tydzień {week}", "week {week}"), ("Do Nowego Roku", "New Year countdown"),
    ("{days_until:01-01} dni", "{days_until:01-01} days"), ("do Nowego Roku", "until New Year"), ("Czas pracy", "Uptime"), ("od włączenia", "since startup"), ("brak", "none"), ("cisza", "muted"),
    ("Nic nie gra", "Nothing playing"), ("Brak wydarzeń", "No events"), ("Brak", "None"), ("Muzyka", "Music"), ("Głośność", "Volume"), ("Pogoda", "Weather"), ("Najbliższe wydarzenie", "Next event"),
    ("wpisz miasto", "enter a city"), ("pobieram", "loading"), ("nie znam tego miasta", "city not found"), ("brak danych o pogodzie", "no weather data"),
    ("bezchmurnie", "clear"), ("częściowe chmury", "partly cloudy"), ("pochmurno", "cloudy"), ("mgła", "fog"), ("mżawka", "drizzle"), ("deszcz", "rain"), ("śnieg", "snow"), ("burza", "thunderstorm"),
    ("Procesor %", "CPU %"), ("Pamięć %", "Memory %"), ("Pamięć GB", "Memory GB"), ("Wolne GB", "Free GB"), ("Bateria %", "Battery %"), ("Godzina", "Time"), ("Dzień", "Day"), ("Od startu", "Uptime"), ("Dni do daty", "Days until"), ("Dysk", "Disk"),
    ("Wpisz nazwę widżetu", "Enter a widget name"), ("Wpisz tekst albo podpis", "Enter some text or a caption"), ("Odnośnik musi zaczynać się od https:// albo ms-settings:", "The link must start with https:// or ms-settings:"), ("zła nazwa", "invalid name"),
    // panel: karty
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
    // panel: dodatki
    ("Zachowanie", "Behavior"), ("Na docku", "On the dock"), ("Uruchamiaj razem z Windows", "Start with Windows"), ("Docko startuje po zalogowaniu", "Docko starts when you sign in"),
    ("Podgląd okien", "Window previews"), ("Miniatury po najechaniu na ikonę", "Thumbnails when you hover an icon"), ("Przeciąganie ikon", "Drag icons"), ("Zmienia kolejność i przypina programy", "Reorder icons and pin apps"),
    ("Lista plików folderu", "Folder file list"), ("Klik w folder na docku rozwija pliki", "Click a folder on the dock to see its files"), ("Skrót Ctrl+Alt+D", "Ctrl+Alt+D shortcut"), ("Wysuwa zwinięty dock", "Brings out the tucked dock"),
    ("Przypomnienia", "Reminders"), ("Przed wydarzeniem z podpiętych kalendarzy", "Before events from your calendars"), ("Dock na każdym monitorze", "Dock on every monitor"), ("Każdy dodatkowy zajmuje osobno pamięć", "Each extra one uses its own memory"),
    ("Przycisk pokazuje na chwilę pasek Windows", "Button that briefly shows the taskbar"), ("Prawy przycisk myszy opróżnia", "Right-click to empty it"), ("Tytuł, pauza i następny utwór", "Title, pause and next track"),
    ("Kółko zmienia, klik wycisza", "Scroll to change, click to mute"), ("Z podpiętych kalendarzy", "From your calendars"), ("Wpisane miasto trafia do Open-Meteo.com", "The city is sent to Open-Meteo.com"),
    ("Miasto", "City"), ("Krawędź ekranu", "Screen edge"), ("Przypomnienia są domyślnie 10 minut wcześniej;", "Reminders appear 10 minutes before by default;"), ("czas zmienisz w pliku ustawień: przypomnienie_min.", "change it in the settings file: przypomnienie_min."),
    // panel: kalendarze
    ("Podepnij kalendarz", "Connect a calendar"), ("Podpięte", "Connected"), ("Nie masz jeszcze podpiętych kalendarzy", "No calendars connected yet"), ("Hasła i linki trzyma Windows, nie plik ustawień.", "Passwords and links are kept by Windows, not in a file."),
    ("Hasło", "Password"), ("Serwer", "Server"), ("Login", "User name"), ("Nazwa", "Name"), ("Nextcloud, inne", "Nextcloud, other"), ("Inny link", "Other link"), ("Plik", "File"),
    ("Potrzebne jest hasło do aplikacji, nie zwykłe hasło Apple ID.", "Use an app-specific password, not your Apple ID password."), ("Na stronie Apple: Logowanie i ochrona, potem", "On Apple's page: Sign-In and Security, then"), ("Hasła do aplikacji.", "App-Specific Passwords."),
    ("W ustawieniach Kalendarza Google wybierz swój kalendarz,", "In Google Calendar settings choose your calendar,"), ("potem Integrowanie kalendarza i skopiuj", "then Integrate calendar and copy the"), ("Tajny adres w formacie iCal.", "Secret address in iCal format."),
    ("W ustawieniach Outlooka: Kalendarz, Udostępnione kalendarze,", "In Outlook settings: Calendar, Shared calendars,"), ("Opublikuj kalendarz. Skopiuj link ICS.", "Publish a calendar. Copy the ICS link."), ("Każdy, kto zna ten link, widzi kalendarz.", "Anyone with this link can see the calendar."),
    ("Dowolny serwer CalDAV: Nextcloud, Fastmail, Synology i inne.", "Any CalDAV server: Nextcloud, Fastmail, Synology and others."), ("Najlepiej utwórz na nim osobne hasło do aplikacji.", "It's best to create a separate app password there."),
    ("Link do pliku .ics, zaczyna się od https:// albo webcal://", "Link to an .ics file, starts with https:// or webcal://"), ("Na przykład plan zajęć, mecze albo święta.", "For example a timetable, matches or holidays."),
    ("Plik .ics z dysku. Zostaje na swoim miejscu,", "An .ics file on your disk. It stays where it is"), ("a dock odczytuje go od nowa co 15 minut.", "and Docko reads it again every 15 minutes."),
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
    // panel: widżety, programy, szablony
    ("Zmień widżet", "Edit widget"), ("Nowy widżet", "New widget"), ("Podpis", "Caption"), ("Odnośnik", "Link"), ("Pasek", "Bar"), ("Wstaw dane, które same się odświeżają", "Insert live data"), ("Tak będzie wyglądał", "Preview"), ("Ikona", "Icon"),
    ("Odnośnik jest opcjonalny: https:// albo ms-settings:", "The link is optional: https:// or ms-settings:"), ("Datę wpisz jako {days_until:12-24} (co roku) albo {days_until:2027-06-30}", "Dates: {days_until:12-24} (every year) or {days_until:2027-06-30}"),
    ("W użyciu", "In use"), ("Dostępne", "Available"), ("Dodaj coś z listy obok albo stwórz własny", "Add one from the list or create your own"), ("Wszystkie widżety są już w użyciu", "All widgets are already in use"), ("brak pliku widżetu", "widget file missing"),
    ("Na pasku", "On the bar"), ("Na pulpicie", "On the desktop"), ("Zapisz obecny wygląd", "Save the current look"), ("Moje szablony", "My themes"), ("Nie masz jeszcze szablonów", "No themes yet"),
    ("Szablon to jeden plik: kolory, rozmiary, elementy i widżety docka.", "A theme is one file: colors, sizes, elements and widgets."), ("Wyślij go komuś albo wczytaj plik od kogoś.", "Send it to someone or import one you received."),
    ("Przypięte programy i układ pulpitu nie trafiają do pliku.", "Pinned apps and the desktop layout aren't included."), ("Wczytany szablon najpierw pojawia się na liście obok.", "An imported theme first appears in the list."), ("Dock zmieni się dopiero po kliknięciu Zastosuj.", "The dock changes only when you click Apply."),
    ("Przypięte", "Pinned"), ("Otwarte teraz", "Open now"), ("Nic nie jest przypięte", "Nothing is pinned"), ("Wszystkie otwarte programy są już przypięte", "All open apps are already pinned"),
    ("Przypnij", "Pin"), ("Dodaj program", "Add app"), ("Dodaj folder", "Add folder"), ("Zapisz", "Save"), ("Dodaj", "Add"), ("Stwórz własny widżet", "Create a widget"), ("Otwórz folder z widżetami", "Open widgets folder"), ("Anuluj", "Cancel"),
    ("Wybierz plik i podepnij", "Choose a file and connect"), ("Podepnij", "Connect"), ("Otwórz stronę", "Open page"), ("Odśwież teraz", "Refresh now"), ("Pokaż kalendarz na pulpicie", "Show calendar on desktop"),
    ("Zastosuj", "Apply"), ("Udostępnij wszystkie w jednym pliku", "Share all in one file"), ("Wczytaj z pliku", "Import from file"),
    // panel: narzędzia
    ("Narzędzia", "Tools"), ("Narzędzia pod skrótem klawiszowym", "Tools with a keyboard shortcut"), ("Kliknij skrót, żeby go zmienić. Wyłączone narzędzie zwalnia swój skrót.", "Click a shortcut to change it. A tool that's off frees its shortcut."),
    ("Szukajka programów", "App search"), ("Wpisz początek nazwy i naciśnij Enter", "Type the start of a name and press Enter"), ("Próbnik kolorów", "Color picker"), ("Kliknij punkt na ekranie, a kod koloru trafi do schowka", "Click any point on the screen to copy its color code"),
    ("Tekst z ekranu", "Text from screen"), ("Zaznacz fragment, a tekst trafi do schowka. Czyta go Windows, bez internetu", "Select an area to copy its text. Windows reads it, with no internet"), ("Okno zawsze na wierzchu", "Window always on top"), ("Przypina aktywne okno, a drugi raz odpina", "Pins the active window; press again to unpin"),
    ("Nie usypiaj", "Keep awake"), ("Komputer nie zasypia, a ekran nie gaśnie, dopóki to włączone", "The computer and screen stay on while this is on"), ("Naciśnij skrót", "Press a shortcut"), ("Ten skrót jest zajęty przez inny program. Kliknij go i wybierz inny", "Another app uses this shortcut. Click it and choose another"),
    ("Użyj Ctrl, Alt lub Win razem z literą, cyfrą, spacją albo F1-F24", "Use Ctrl, Alt or Win with a letter, digit, Space or F1-F24"), ("Ten skrót wpisuje na Twojej klawiaturze znak {}. Wybierz inny", "On your keyboard this shortcut types {}. Choose another"),
    // okna narzędzi
    ("Wystarczy początek albo pierwsze litery słów", "The start or the words' first letters are enough"), ("Wczytuję listę programów", "Loading apps"), ("Spróbuj krótszego fragmentu nazwy", "Try a shorter part of the name"),
    ("Strzałki: wybór   •   Enter: uruchom   •   Esc: zamknij", "Arrows: select   •   Enter: open   •   Esc: close"), ("Klik kopiuje, Esc anuluje", "Click copies, Esc cancels"), ("Zaznacz fragment z tekstem   •   Enter: cały ekran   •   Esc: anuluj", "Select an area with text   •   Enter: whole screen   •   Esc: cancel"),
    ("Skopiowano {}", "Copied {}"), ("Skopiowano tekst", "Text copied"), ("Nie znaleziono tekstu", "No text found"), ("Zaznacz większy fragment albo powiększ tekst", "Select a larger area or zoom in"), ("Nie udało się rozpoznać tekstu", "Couldn't read the text"), ("Sprawdź języki w Ustawieniach Windows", "Check languages in Windows Settings"), ("Schowek jest zajęty, spróbuj jeszcze raz", "The clipboard is busy, try again"),
    ("Okno jest zawsze na wierzchu", "Window is always on top"), ("Okno nie jest już na wierzchu", "Window is no longer on top"), ("Najpierw kliknij okno, które chcesz przypiąć", "First click the window you want to pin"), ("Windows nie pozwala przypiąć tego okna", "Windows won't let this window be pinned"),
    // szukajka, strefy i profile
    ("Wpisz nazwę programu", "Type to search"), ("Nic nie znaleziono", "Nothing found"), ("Szukam plików", "Looking for files"), ("Polecenie", "Command"), ("Enter kopiuje wynik", "Enter copies the result"), ("Przełącz profil", "Switch profile"),
    ("Zablokuj komputer", "Lock computer"), ("Uśpij komputer", "Put computer to sleep"), ("Uruchom ponownie komputer", "Restart computer"), ("Wyłącz komputer", "Shut down computer"), ("Uruchomić komputer ponownie?", "Restart the computer?"), ("Wyłączyć komputer?", "Shut down the computer?"),
    ("Strefy okien", "Window zones"), ("Przeciągnij okno z klawiszem Shift, a wskoczy w wybraną część ekranu", "Hold Shift while dragging a window to snap it into a zone"), ("Szukajka pokazuje też:", "App search also shows:"), ("Obliczenia", "Calculations"), ("Pliki", "Files"), ("Polecenia", "Commands"),
    ("Profil", "Profile"), ("Profile", "Profiles"), ("Profil: {}", "Profile: {}"), ("Zapisz obecny układ jako profil", "Save the current layout as a profile"), ("Moje profile", "My profiles"), ("Nie masz jeszcze profili", "No profiles yet"), ("Włączony", "Active"), ("Przełącz", "Switch"),
    ("Profil to osobny dock: własny wygląd, programy i widżety.", "A profile is its own dock: look, apps and widgets."), ("Na przykład jeden do pracy, a drugi do gier.", "For example, one for work and one for games."), ("Zmiany zapisują się w profilu, który jest włączony.", "Changes are saved in the active profile."),
    ("Przełączysz go tutaj, w menu docka albo w szukajce.", "Switch here, in the dock's menu or in app search."), ("Język, dodatki, narzędzia i kalendarze są wspólne.", "Language, extras, tools and calendars are shared."),
    ("Wpisz nazwę profilu", "Enter a profile name"), ("Profil „{}” już istnieje", "Profile “{}” already exists"), ("Nie ma profilu „{}”", "There is no profile “{}”"), ("Profil „{}” jest zapisany i włączony", "Profile “{}” is saved and active"), ("Usunąć profil „{}”?\n\nJego układ docka zniknie. Tego nie da się cofnąć.", "Delete the profile “{}”?\n\nIts dock layout will be gone. This can't be undone."),
    ("Ikona Docko", "Docko icon"), ("Otwiera ustawienia; prawy przycisk pokazuje menu", "Opens settings; right-click for the menu"), ("Ikona Windows", "Windows icon"), ("Zablokuj, uśpij, zamknij, uruchom ponownie; prawy przycisk otwiera menu Start", "Lock, sleep, shut down, restart; right-click opens Start"), ("Zablokuj", "Lock"), ("Uśpij", "Sleep"), ("Zamknij", "Shut down"), ("Uruchom ponownie", "Restart"),
    // panel: ustawienia
    ("Ustawienia programu", "App settings"), ("Język", "Language"), ("Zmienia się od razu, w całym programie", "Changes right away, everywhere in the app"), ("Domyślny wygląd", "Default look"), ("Przywraca kolory, rozmiary i elementy. Programy i widżety zostają", "Resets colors, sizes and elements. Apps and widgets stay"), ("Przywróć", "Reset"),
    ("Plik ustawień", "Settings file"), ("dock.toml, dla osób, które wolą edytować tekst", "dock.toml, if you prefer editing text"), ("Otwórz", "Open"), ("Wyłącz Docko", "Quit Docko"), ("Pasek Windows wróci na miejsce", "The Windows taskbar comes back"), ("Zakończ", "Quit"),
    // komunikaty i pytania
    ("Nie udało się zapisać: {}", "Couldn't save: {}"), ("Docko uruchomi się po zalogowaniu", "Docko will start when you sign in"), ("Docko nie uruchomi się samo", "Docko won't start on its own"), ("Najpierw wpisz miasto", "Enter a city first"),
    ("Najpierw zapisz jakiś szablon", "Save a theme first"), ("Gotowe, możesz wysłać plik: {}", "Done, you can send the file: {}"), ("Dodano szablon do listy", "Theme added to the list"), ("Dodano szablony: {}", "Themes added: {}"), ("Zapisano szablon „{}”", "Theme “{}” saved"),
    ("To nie jest plik z szablonem docka", "This isn't a Docko theme file"), ("Plik nie zawiera szablonów", "The file contains no themes"), ("Bez nazwy", "Untitled"), ("Plik jest za duży na szablon", "The file is too large for a theme"), ("Nie udało się odczytać pliku", "Couldn't read the file"), ("Wpisz nazwę szablonu", "Enter a theme name"), ("szablony-docka", "dock-themes"),
    ("Przywrócić domyślne kolory, rozmiary i elementy docka?\n\nPrzypięte programy i widżety zostaną.", "Reset the dock's colors, sizes and elements?\n\nPinned apps and widgets will stay."),
    ("Usunąć widżet „{}”?\n\nTego nie da się cofnąć.", "Delete the widget “{}”?\n\nThis can't be undone."),
    ("Usunąć szablon „{}”?\n\nObecny wygląd docka się nie zmieni. Usunięcia nie da się cofnąć.", "Delete the theme “{}”?\n\nThe dock's current look won't change. This can't be undone."),
    ("Odpiąć kalendarz „{}”?\n\nWydarzenia zostaną na koncie lub w pliku. Docko usunie tylko swoją kopię i zapisane hasło lub link.", "Disconnect the calendar “{}”?\n\nEvents stay in your account or file. Docko only removes its own copy and the saved password or link."),
    ("Szablon docka", "Docko theme"), ("Zapisz szablon do wysłania", "Save a theme to share"), ("Wczytaj szablon", "Import a theme"), ("Programy i skróty", "Apps and shortcuts"), ("Wybierz program", "Choose an app"), ("Wybierz plik kalendarza", "Choose a calendar file"),
    ("W pliku ustawień jest błąd. Zmiana tutaj go naprawi, a stary plik zostanie jako dock-bledny.toml.", "The settings file has an error. A change here fixes it; the old file is kept as dock-bledny.toml."), ("błąd szablonu", "template error"),
    // instalator
    ("Nie znaleziono folderu programów", "Programs folder not found"), ("Zamknij działające Docko i spróbuj jeszcze raz.", "Close the running Docko and try again."), ("Nie udało się zapisać plików: {}", "Couldn't write the files: {}"), ("Nie udało się dodać skrótu: {}", "Couldn't add the shortcut: {}"), ("zły folder", "invalid folder"),
    ("Zainstalować Docko?\n\nFolder: {}\n\nProgram doda skrót do menu Start. Odinstalujesz go w Ustawieniach Windows, w Zainstalowanych aplikacjach.", "Install Docko?\n\nFolder: {}\n\nA Start menu shortcut will be added. You can uninstall it in Windows Settings, under Installed apps."),
    ("Ta kopia programu nie jest zainstalowana, więc nie ma czego odinstalować.", "This copy isn't installed, so there is nothing to uninstall."), ("Odinstalować Docko?\n\nPasek Windows wróci na miejsce.", "Uninstall Docko?\n\nThe Windows taskbar will come back."),
    ("Usunąć też ustawienia, profile, układy okien, widżety, szablony i podpięte kalendarze?\n\nWydarzenia na kontach zostaną. Tego nie da się cofnąć.", "Also delete settings, profiles, window layouts, widgets, themes and connected calendars?\n\nEvents in your accounts stay. This can't be undone."), ("Docko zostało odinstalowane.", "Docko has been uninstalled."),
    // schowek
    ("Historia schowka", "Clipboard history"), ("Skopiuj tekst lub obraz, a pojawi się tutaj", "Copy text or an image and it shows up here"), ("Wyczyść", "Clear"), ("Wiersze: {}", "Lines: {}"), ("Znaki: {}", "Characters: {}"), ("Obraz", "Image"),
    ("Enter wkleja   •   Delete usuwa   •   Esc zamyka", "Enter pastes   •   Delete removes   •   Esc closes"), ("Ostatnio skopiowane teksty i obrazy. Tylko w pamięci, bez haseł z menedżerów", "Recently copied text and images. In memory only, skips password managers"),
    // automatyka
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
    // zgłaszanie pomysłu
    ("Zgłoś pomysł", "Suggest an idea"), ("Tytuł", "Title"), ("Co ma robić Docko i kiedy się przyda", "What should Docko do, and when would it help"), ("Dalej na GitHubie", "Continue on GitHub"),
    ("Otworzy się GitHub z gotowym zgłoszeniem.", "GitHub will open with your idea filled in."), ("Zatwierdzisz je tam zielonym przyciskiem.", "Submit it there with the green button."), ("Potrzebne jest konto GitHub, a zgłoszenie zobaczy każdy.", "You need a GitHub account, and anyone can see the idea."),
    ("Wpisz tytuł pomysłu", "Enter a title for your idea"), ("Opis jest za długi. Skróć go, a resztę dopiszesz na GitHubie", "The description is too long. Shorten it and add the rest on GitHub"), ("Zatwierdź zgłoszenie w przeglądarce", "Submit the idea in your browser"),
    // aktualizacje
    ("Wersja {}", "Version {}"), ("Dostępna {}", "{} available"), ("Masz najnowszą", "Up to date"),
    ("Aktualizacje", "Updates"), ("Raz dziennie sprawdza i pyta przed instalacją", "Checks once a day and asks before installing"), ("Sprawdź aktualizacje", "Check for updates"), ("Sprawdzam, czy jest nowa wersja", "Checking for a new version"),
    ("Ta wersja nie ma jeszcze adresu aktualizacji", "This version has no update address yet"), ("Masz najnowszą wersję Docko.", "You have the latest version of Docko."), ("Zły opis wersji", "Invalid version file"), ("Nie udało się sprawdzić aktualizacji: {}", "Couldn't check for updates: {}"),
    ("Jest nowa wersja Docko: {}\n\n{}Pobrać ją i zainstalować? Docko uruchomi się ponownie, a ustawienia zostaną.", "A new version of Docko is available: {}\n\n{}Download and install it? Docko will restart and your settings will stay."), ("Pobrany plik jest uszkodzony albo podmieniony. Nic nie zmieniono.", "The downloaded file is damaged or was tampered with. Nothing was changed."),
    // grupy
    ("Rozdziel grupę", "Split group"), ("Połącz w grupę", "Group"), ("Nazwa grupy. Programy zaznacz kliknięciem po lewej", "Group name. Click apps on the left to select them"), ("Zaznacz po lewej co najmniej dwa programy", "Select at least two apps on the left"), ("Wpisz nazwę grupy", "Enter a group name"),
    ("Folder nie może być w grupie. Odznacz go", "A folder can't be in a group. Deselect it"), ("Grupa „{}” jest na docku", "Group “{}” is on the dock"), ("Grupa jest rozdzielona, programy wróciły na listę", "Group split, its apps are back on the list"),
    // ekran powitalny
    ("Witaj w Docko", "Welcome to Docko"), ("Bez paska Windows", "Hide taskbar"), ("Wybierz język, wygląd", "Choose a language, look"), ("i programy. Zmiany widać", "and apps. Changes show"), ("od razu na podglądzie.", "in the preview right away."), ("Resztę ustawisz potem:", "Set up the rest later:"), ("kliknij ikonę Docko", "click the Docko icon"), ("na docku.", "on the dock."),
    ("Programy na docku", "Apps on the dock"), ("Dodasz je później na karcie Programy", "You can add them later on the Apps tab"), ("Gotowe", "Done"),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Każdy polski napis z programu ma tłumaczenie
    #[test]
    fn everything_is_translated() {
        let mut missing = vec![];
        for e in std::fs::read_dir("src").unwrap().flatten().filter(|e| e.file_name() != "lang.rs") {
            let text = std::fs::read_to_string(e.path()).unwrap();
            for l in text.split("#[cfg(test)]").next().unwrap().lines().map(str::trim).filter(|l| !l.starts_with("//") && !l.contains("expect(")) {
                let l = l.split(" // ").next().unwrap();
                for s in l.replace("\\\"", "'").split('"').skip(1).step_by(2) {
                    let s = s.replace("\\n", "\n").trim_end_matches('\0').replace("\\0", "");
                    // {n} z format! to w tabeli {}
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
    fn messages_with_inserted_text() {
        let m = |s: &str| EN.iter().find_map(|e| fill(e.0, e.1, s).filter(|_| e.0.contains("{}")));
        assert_eq!(m("Zapisano szablon „Mój {1}”").as_deref(), Some("Theme “Mój {1}” saved"));
        assert_eq!(m("Wydarzenia: 12 • 10:30").as_deref(), Some("Events: 12 • 10:30"));
        assert_eq!(m("Uzupełnij pole Hasło").as_deref(), Some("Fill in the field: Password"));
        assert_eq!(m("coś innego"), None);
    }
}

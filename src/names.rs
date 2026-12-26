//! Pliki Docko mają angielskie nazwy. Do wersji 0.3.2 były polskie: nadal się wczytują, a przy zapisie zmieniają się na angielskie.
//! Nazwy pól każdej struktury są przy niej (`rename` i `alias`); tutaj są wartości i zmiana w istniejącym dock.toml.
use serde::{Deserialize, Deserializer};
use toml_edit::{InlineTable, Item, Key, Table, Value};

/// Klucze z dock.toml
const KEYS: &[(&str, &str)] = &[
    ("jezyk", "language"),
    ("profil", "profile"),
    ("wielkosc_ikon", "icon_size"),
    ("odstep", "spacing"),
    ("margines", "padding"),
    ("od_dolu", "edge_distance"),
    ("zaokraglenie", "corner_radius"),
    ("powiekszenie", "magnification"),
    ("pozycja", "position"),
    ("krawedz", "edge"),
    ("tlo", "background"),
    ("krycie", "opacity"),
    ("obwodka", "border"),
    ("akcent", "accent"),
    ("tekst", "text"),
    ("otwarte_okna", "open_windows"),
    ("ikona_docko", "docko_icon"),
    ("ikona_windows", "windows_icon"),
    ("chowaj_pasek", "hide_taskbar"),
    ("chowaj_dock", "auto_hide"),
    ("gorny_pasek", "top_bar"),
    ("widzety_u_gory", "widgets_on_top_bar"),
    ("fala", "wave"),
    ("zegar", "clock"),
    ("data", "date"),
    ("widzety", "widgets"),
    ("pulpit", "desktop"),
    ("przypiete", "pinned"),
    ("dodatki", "extras"),
    ("narzedzia", "tools"),
    ("widzet", "widget"),
    ("skala", "scale"),
    ("podglad_okien", "window_previews"),
    ("przeciaganie", "drag_and_drop"),
    ("lista_folderu", "folder_list"),
    ("skrot", "hotkey"),
    ("przypomnienia", "reminders"),
    ("przypomnienie_min", "reminder_minutes"),
    ("drugi_monitor", "second_monitor"),
    ("ikony_zegara", "tray_button"),
    ("kosz", "recycle_bin"),
    ("muzyka", "music"),
    ("glosnosc", "volume"),
    ("wydarzenie", "event"),
    ("pogoda", "weather"),
    ("miasto", "city"),
    ("motyw", "follow_windows_theme"),
    ("liczniki", "badges"),
    ("minutnik", "timer"),
    ("uklad_okien", "window_layout"),
    ("uklad_z_profilem", "layout_with_profile"),
    ("drugi_uklad", "second_monitor_layout"),
    ("aktualizacje", "updates"),
    ("auto_gry", "auto_games"),
    ("profil_gry", "games_profile"),
    ("auto_godziny", "auto_hours"),
    ("profil_godziny", "hours_profile"),
    ("godzina_od", "hours_from"),
    ("godzina_do", "hours_to"),
    ("profil_przed", "previous_profile"),
    ("szukajka", "search"),
    ("kolory", "colors"),
    ("na_wierzchu", "always_on_top"),
    ("schowek", "clipboard"),
    ("nie_usypiaj", "keep_awake"),
    ("strefy", "zones"),
    ("uklad_stref", "zone_layout"),
    ("szukaj_obliczen", "search_math"),
    ("szukaj_plikow", "search_files"),
    ("szukaj_polecen", "search_commands"),
    ("skrot_szukajka", "hotkey_search"),
    ("skrot_kolory", "hotkey_colors"),
    ("skrot_tekst", "hotkey_text"),
    ("skrot_na_wierzchu", "hotkey_always_on_top"),
    ("skrot_schowek", "hotkey_clipboard"),
];
const CHOICES: &[(&str, &str)] = &[
    ("lewo", "left"), ("srodek", "center"), ("prawo", "right"), ("dol", "bottom"), ("lewa", "left"), ("prawa", "right"),
    ("polowy", "halves"), ("kolumny", "columns"), ("cwiartki", "quarters"), ("glowne", "main"), ("dysk", "disk"), ("bateria", "battery"),
];
const BUILTIN: &[(&str, &str)] = &[("@zegar", "@clock"), ("@kalendarz", "@calendar"), ("@komputer", "@computer")];
/// Dane w tekście widżetu
const DATA: &[(&str, &str)] = &[
    ("dysk", "disk"), ("dysk_wolne", "disk_free"), ("bateria", "battery"), ("godzina", "time"), ("data", "date"), ("dzien", "day"), ("tydzien", "week"), ("dziala", "uptime"),
    ("utwor", "track"), ("wykonawca", "artist"), ("glosnosc", "volume"), ("pogoda", "weather"), ("pogoda_opis", "weather_text"), ("wydarzenie", "event"), ("kiedy", "when"),
];

fn find(list: &[(&str, &'static str)], old: &str) -> Option<&'static str> {
    list.iter().find(|p| p.0 == old).map(|p| p.1)
}

/// Położenie, krawędź, układ stref, pasek postępu
pub fn choice<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    String::deserialize(d).map(|s| find(CHOICES, &s).map_or(s, String::from))
}

/// Wbudowane widżety pulpitu i układ z zegarem; własne nazwy zostają, nawet gdy brzmią jak stare słowo z pliku
pub fn builtin<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    String::deserialize(d).map(|s| find(BUILTIN, &s).map_or(s, String::from))
}

/// {bateria} -> {battery}
pub fn data(text: &str) -> String {
    crate::widgets::replace(text, |n| match n.strip_prefix("dni_do:") {
        Some(date) => Some(format!("{{days_until:{date}}}")),
        None => find(DATA, n).map(|e| format!("{{{e}}}")),
    })
}

fn value(key: &str, v: &mut Value) {
    let list = match key {
        "position" | "edge" | "zone_layout" => CHOICES,
        "widget" | "second_monitor_layout" => BUILTIN,
        _ => return,
    };
    if let Some(new) = v.as_str().and_then(|s| find(list, s)) {
        let decor = v.decor().clone();
        *v = new.into();
        *v.decor_mut() = decor;
    }
}

fn renamed(key: &Key) -> Key {
    let name = find(KEYS, key.get()).unwrap_or(key.get());
    Key::new(name).with_leaf_decor(key.leaf_decor().clone()).with_dotted_decor(key.dotted_decor().clone())
}

/// Zmienia nazwy w miejscu: kolejność i komentarze zostają
pub fn modernize(t: &mut Table) {
    for old in t.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>() {
        let Some((key, mut item)) = t.remove_entry(&old) else { continue };
        let key = renamed(&key);
        match &mut item {
            Item::Table(t) => modernize(t),
            Item::ArrayOfTables(a) => a.iter_mut().for_each(modernize),
            Item::Value(Value::InlineTable(t)) => inline(t),
            Item::Value(Value::Array(a)) => a.iter_mut().filter_map(Value::as_inline_table_mut).for_each(inline),
            Item::Value(v) => value(key.get(), v),
            Item::None => {}
        }
        t.insert_formatted(&key, item);
    }
}

fn inline(t: &mut InlineTable) {
    for old in t.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>() {
        let Some((key, mut v)) = t.remove_entry(&old) else { continue };
        let key = renamed(&key);
        value(key.get(), &mut v);
        t.insert_formatted(&key, v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{self, Config, Desk};
    use crate::widgets::Widget;

    /// Ustawienia, w których każde pole ma inną wartość niż domyślna
    fn full() -> Config {
        let mut c = Config {
            jezyk: "pl".into(), profil: "Praca".into(), pozycja: "right".into(), krawedz: "left".into(), widzety: vec!["dysk".into(), "srodek".into()],
            pulpit: vec![Desk { widzet: "@calendar".into(), x: 1, y: 2, skala: 1.5 }, Desk { widzet: "dysk".into(), x: 3, y: 4, skala: 1.0 }], przypiete: vec!["C:\\a.lnk".into()], ..Default::default()
        };
        c.dodatki.drugi_uklad = "@clock".into();
        c.dodatki.profil_gry = "srodek".into();
        c.narzedzia.uklad_stref = "quarters".into();
        c
    }

    #[test]
    fn old_settings_load_and_become_english() {
        let c = full();
        let english = toml::to_string(&c).unwrap();
        let polish: String = english
            .lines()
            .map(|l| {
                let (head, rest) = l.split_once(" = ").map_or((l, String::new()), |(k, v)| (k, format!(" = {v}")));
                let name = head.trim_matches(['[', ']']);
                let old = KEYS.iter().find(|p| p.1 == name).map(|p| p.0);
                assert!(old.is_some() || ["x", "y"].contains(&name) || name.is_empty(), "brak starej nazwy: {name}");
                head.replace(name, old.unwrap_or(name)) + &rest.replace("\"left\"", "\"lewa\"").replace("\"right\"", "\"prawo\"").replace("quarters", "cwiartki").replace("@calendar", "@kalendarz").replace("@clock", "@zegar") + "\n"
            })
            .collect();
        assert!(polish.contains("krawedz = \"lewa\"") && polish.contains("[narzedzia]") && !polish.contains("icon_size"));
        assert_eq!(config::parse(&polish).unwrap(), c);
        let mut doc: toml_edit::DocumentMut = polish.parse().unwrap();
        modernize(doc.as_table_mut());
        assert_eq!(doc.to_string(), english);
    }

    #[test]
    fn comments_and_order_stay() {
        let mut doc: toml_edit::DocumentMut = "# góra\n\nzegar = true   # godzina\npozycja = 'srodek'  # lewo, srodek\n# środek\npulpit = [{ widzet = \"@zegar\", x = 1, y = 2, skala = 1.0 }]\n\n# dodatki\n[dodatki]\nkosz = true # tak\n# dół\n".parse().unwrap();
        modernize(doc.as_table_mut());
        assert_eq!(doc.to_string(), "# góra\n\nclock = true   # godzina\nposition = \"center\"  # lewo, srodek\n# środek\ndesktop = [{ widget = \"@clock\", x = 1, y = 2, scale = 1.0 }]\n\n# dodatki\n[extras]\nrecycle_bin = true # tak\n# dół\n");
    }

    #[test]
    fn old_widgets_load_and_become_english() {
        let w: Widget = toml::from_str("nazwa = 'a'\nikona = 'E950'\ntekst = '{dysk_wolne} {dni_do:12-24} {cpu} {moje} {'\nopis = '{bateria}%'\npasek = 'dysk'\nklik = ''").unwrap();
        let w = w.checked().unwrap();
        assert_eq!((w.tekst.as_str(), w.opis.as_str(), w.pasek.as_str()), ("{disk_free} {days_until:12-24} {cpu} {moje} {", "{battery}%", "disk"));
        assert_eq!(w.clone().checked().unwrap(), w);
        let text = toml::to_string(&w).unwrap();
        assert!(["name", "icon", "text", "caption", "bar", "link"].iter().all(|k| text.contains(&format!("{k} = "))), "{text}");
    }
}

//! Plik dock.toml obok programu. Zmiany działają od razu po zapisaniu.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// 1.4 zamiast 1.399999976
fn short<S: serde::Serializer>(v: &f32, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_f64((*v as f64 * 100.0).round() / 100.0)
}

/// Widżet na pulpicie
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Desk {
    #[serde(rename = "widget", alias = "widzet", deserialize_with = "crate::names::builtin")]
    pub widzet: String,
    pub x: i32,
    pub y: i32,
    #[serde(default = "one")]
    #[serde(rename = "scale", alias = "skala")]
    pub skala: f32,
}
fn one() -> f32 {
    1.0
}

/// Karta Dodatki. Należą do użytkownika, więc nie trafiają do szablonów.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Extras {
    #[serde(rename = "window_previews", alias = "podglad_okien")]
    pub podglad_okien: bool,
    #[serde(rename = "drag_and_drop", alias = "przeciaganie")]
    pub przeciaganie: bool,
    /// klik w folder rozwija listę plików
    #[serde(rename = "folder_list", alias = "lista_folderu")]
    pub lista_folderu: bool,
    /// Ctrl+Alt+D wysuwa zwinięty dock
    #[serde(rename = "hotkey", alias = "skrot")]
    pub skrot: bool,
    #[serde(rename = "reminders", alias = "przypomnienia")]
    pub przypomnienia: bool,
    #[serde(rename = "reminder_minutes", alias = "przypomnienie_min")]
    pub przypomnienie_min: u32,
    #[serde(rename = "second_monitor", alias = "drugi_monitor")]
    pub drugi_monitor: bool,
    /// przycisk, który pokazuje na chwilę pasek Windows
    #[serde(rename = "tray_button", alias = "ikony_zegara")]
    pub ikony_zegara: bool,
    #[serde(rename = "recycle_bin", alias = "kosz")]
    pub kosz: bool,
    #[serde(rename = "music", alias = "muzyka")]
    pub muzyka: bool,
    #[serde(rename = "volume", alias = "glosnosc")]
    pub glosnosc: bool,
    #[serde(rename = "event", alias = "wydarzenie")]
    pub wydarzenie: bool,
    #[serde(rename = "weather", alias = "pogoda")]
    pub pogoda: bool,
    #[serde(rename = "city", alias = "miasto")]
    pub miasto: String,
    /// kolory zmieniają się razem z trybem Windows
    #[serde(rename = "follow_windows_theme", alias = "motyw")]
    pub motyw: bool,
    #[serde(rename = "badges", alias = "liczniki")]
    pub liczniki: bool,
    #[serde(rename = "timer", alias = "minutnik")]
    pub minutnik: bool,
    /// ikona, która rozstawia zapamiętane okna
    #[serde(rename = "window_layout", alias = "uklad_okien")]
    pub uklad_okien: bool,
    #[serde(rename = "layout_with_profile", alias = "uklad_z_profilem")]
    pub uklad_z_profilem: bool,
    /// dodatkowy monitor: "" = taki sam, "@clock" = zegar i muzyka, inaczej nazwa profilu
    #[serde(rename = "second_monitor_layout", alias = "drugi_uklad", deserialize_with = "crate::names::builtin")]
    pub drugi_uklad: String,
    #[serde(rename = "updates", alias = "aktualizacje")]
    pub aktualizacje: bool,
    #[serde(rename = "auto_games", alias = "auto_gry")]
    pub auto_gry: bool,
    #[serde(rename = "games_profile", alias = "profil_gry")]
    pub profil_gry: String,
    #[serde(rename = "auto_hours", alias = "auto_godziny")]
    pub auto_godziny: bool,
    #[serde(rename = "hours_profile", alias = "profil_godziny")]
    pub profil_godziny: String,
    /// minuty od północy
    #[serde(rename = "hours_from", alias = "godzina_od")]
    pub godzina_od: u32,
    #[serde(rename = "hours_to", alias = "godzina_do")]
    pub godzina_do: u32,
    /// profil, który wróci po automatycznym
    #[serde(rename = "previous_profile", alias = "profil_przed")]
    pub profil_przed: String,
}

impl Default for Extras {
    fn default() -> Self {
        Self {
            podglad_okien: true, przeciaganie: true, lista_folderu: true, skrot: true, przypomnienia: true, przypomnienie_min: 10, drugi_monitor: false,
            ikony_zegara: true, kosz: false, muzyka: false, glosnosc: false, wydarzenie: false, pogoda: false, miasto: String::new(),
            motyw: false, liczniki: true, minutnik: false, uklad_okien: false, uklad_z_profilem: false, drugi_uklad: String::new(), aktualizacje: false,
            auto_gry: false, profil_gry: String::new(), auto_godziny: false, profil_godziny: String::new(), godzina_od: 480, godzina_do: 960, profil_przed: String::new(),
        }
    }
}

/// Karta Narzędzia, też własność użytkownika
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Tools {
    #[serde(rename = "search", alias = "szukajka")]
    pub szukajka: bool,
    #[serde(rename = "colors", alias = "kolory")]
    pub kolory: bool,
    #[serde(rename = "text", alias = "tekst")]
    pub tekst: bool,
    #[serde(rename = "always_on_top", alias = "na_wierzchu")]
    pub na_wierzchu: bool,
    #[serde(rename = "clipboard", alias = "schowek")]
    pub schowek: bool,
    #[serde(rename = "keep_awake", alias = "nie_usypiaj")]
    pub nie_usypiaj: bool,
    /// okno przeciągane z Shiftem wskakuje w część ekranu
    #[serde(rename = "zones", alias = "strefy")]
    pub strefy: bool,
    #[serde(rename = "zone_layout", alias = "uklad_stref", deserialize_with = "crate::names::choice")]
    pub uklad_stref: String,
    /// co pokazuje szukajka oprócz programów
    #[serde(rename = "search_math", alias = "szukaj_obliczen")]
    pub szukaj_obliczen: bool,
    #[serde(rename = "search_files", alias = "szukaj_plikow")]
    pub szukaj_plikow: bool,
    #[serde(rename = "search_commands", alias = "szukaj_polecen")]
    pub szukaj_polecen: bool,
    #[serde(rename = "hotkey_search", alias = "skrot_szukajka")]
    pub skrot_szukajka: String,
    #[serde(rename = "hotkey_colors", alias = "skrot_kolory")]
    pub skrot_kolory: String,
    #[serde(rename = "hotkey_text", alias = "skrot_tekst")]
    pub skrot_tekst: String,
    #[serde(rename = "hotkey_always_on_top", alias = "skrot_na_wierzchu")]
    pub skrot_na_wierzchu: String,
    #[serde(rename = "hotkey_clipboard", alias = "skrot_schowek")]
    pub skrot_schowek: String,
}

impl Default for Tools {
    fn default() -> Self {
        // AltGr to Ctrl+Alt, więc żaden z tych skrótów nie może zabierać polskiej litery
        let k = |c: &str| format!("Ctrl+Alt+{c}");
        Self { szukajka: true, kolory: true, tekst: true, na_wierzchu: true, schowek: true, nie_usypiaj: false, strefy: true, uklad_stref: "halves".into(), szukaj_obliczen: true, szukaj_plikow: true, szukaj_polecen: true, skrot_szukajka: k("F"), skrot_kolory: k("K"), skrot_tekst: k("T"), skrot_na_wierzchu: k("P"), skrot_schowek: k("V") }
    }
}

/// tyle pierwszych narzędzi ma skrót
pub const KEYS: usize = 5;

impl Tools {
    pub fn on(&mut self, i: usize) -> &mut bool {
        [&mut self.szukajka, &mut self.kolory, &mut self.tekst, &mut self.na_wierzchu, &mut self.schowek, &mut self.nie_usypiaj, &mut self.strefy].into_iter().nth(i).expect("narzędzie")
    }
    pub fn finds(&mut self, i: usize) -> &mut bool {
        [&mut self.szukaj_obliczen, &mut self.szukaj_plikow, &mut self.szukaj_polecen].into_iter().nth(i).expect("rodzaj wyników")
    }
    pub fn keys(&self) -> [&String; KEYS] {
        [&self.skrot_szukajka, &self.skrot_kolory, &self.skrot_tekst, &self.skrot_na_wierzchu, &self.skrot_schowek]
    }
    pub fn key(&mut self, i: usize) -> &mut String {
        [&mut self.skrot_szukajka, &mut self.skrot_kolory, &mut self.skrot_tekst, &mut self.skrot_na_wierzchu, &mut self.skrot_schowek].into_iter().nth(i).expect("skrót")
    }
}

fn usual(t: &Tools) -> bool {
    *t == Tools::default()
}

fn plain(e: &Extras) -> bool {
    *e == Extras::default()
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// en, pl
    #[serde(rename = "language", alias = "jezyk")]
    pub jezyk: String,
    /// nazwa bieżącego profilu; pusta = bez profili
    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(rename = "profile", alias = "profil")]
    pub profil: String,
    #[serde(serialize_with = "short")]
    #[serde(rename = "icon_size", alias = "wielkosc_ikon")]
    pub wielkosc_ikon: f32,
    #[serde(serialize_with = "short")]
    #[serde(rename = "spacing", alias = "odstep")]
    pub odstep: f32,
    #[serde(serialize_with = "short")]
    #[serde(rename = "padding", alias = "margines")]
    pub margines: f32,
    #[serde(rename = "edge_distance", alias = "od_dolu")]
    pub od_dolu: i32,
    #[serde(serialize_with = "short")]
    #[serde(rename = "corner_radius", alias = "zaokraglenie")]
    pub zaokraglenie: f32,
    #[serde(serialize_with = "short")]
    #[serde(rename = "magnification", alias = "powiekszenie")]
    pub powiekszenie: f32,
    #[serde(rename = "position", alias = "pozycja", deserialize_with = "crate::names::choice")]
    pub pozycja: String,
    /// bottom, left, right
    #[serde(rename = "edge", alias = "krawedz", deserialize_with = "crate::names::choice")]
    pub krawedz: String,
    #[serde(rename = "background", alias = "tlo")]
    pub tlo: String,
    #[serde(rename = "opacity", alias = "krycie")]
    pub krycie: u32,
    #[serde(rename = "border", alias = "obwodka")]
    pub obwodka: String,
    #[serde(rename = "accent", alias = "akcent")]
    pub akcent: String,
    #[serde(rename = "text", alias = "tekst")]
    pub tekst: String,
    #[serde(rename = "open_windows", alias = "otwarte_okna")]
    pub otwarte_okna: bool,
    /// pierwsze ikony: ustawienia Docko i menu Start
    #[serde(rename = "docko_icon", alias = "ikona_docko")]
    pub ikona_docko: bool,
    #[serde(rename = "windows_icon", alias = "ikona_windows")]
    pub ikona_windows: bool,
    #[serde(rename = "hide_taskbar", alias = "chowaj_pasek")]
    pub chowaj_pasek: bool,
    /// zwija dock, gdy na głównym ekranie jest zmaksymalizowane okno
    #[serde(rename = "auto_hide", alias = "chowaj_dock")]
    pub chowaj_dock: bool,
    #[serde(rename = "top_bar", alias = "gorny_pasek")]
    pub gorny_pasek: bool,
    /// widżety na górnym pasku zamiast na docku
    #[serde(rename = "widgets_on_top_bar", alias = "widzety_u_gory")]
    pub widzety_u_gory: bool,
    /// sąsiednie ikony też rosną pod kursorem
    #[serde(rename = "wave", alias = "fala")]
    pub fala: bool,
    #[serde(rename = "clock", alias = "zegar")]
    pub zegar: bool,
    #[serde(rename = "date", alias = "data")]
    pub data: bool,
    /// nazwy plików z folderu widzety
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(rename = "widgets", alias = "widzety")]
    pub widzety: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(rename = "desktop", alias = "pulpit")]
    pub pulpit: Vec<Desk>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(rename = "pinned", alias = "przypiete")]
    pub przypiete: Vec<String>,
    #[serde(skip_serializing_if = "plain")]
    #[serde(rename = "extras", alias = "dodatki")]
    pub dodatki: Extras,
    #[serde(skip_serializing_if = "usual")]
    #[serde(rename = "tools", alias = "narzedzia")]
    pub narzedzia: Tools,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            jezyk: "en".into(), profil: String::new(), wielkosc_ikon: 40.0, odstep: 12.0, margines: 10.0, od_dolu: 8, zaokraglenie: 18.0, powiekszenie: 1.25,
            pozycja: "center".into(), krawedz: "bottom".into(), tlo: "#1e2026".into(), krycie: 84, obwodka: "#4a4e5a".into(), akcent: "#4ca0ff".into(),
            tekst: "#ebeef5".into(), otwarte_okna: true, ikona_docko: true, ikona_windows: true, chowaj_pasek: true, chowaj_dock: true, gorny_pasek: false, widzety_u_gory: false, fala: false, zegar: true, data: true, widzety: vec![], pulpit: vec![], przypiete: vec![], dodatki: Extras::default(), narzedzia: Tools::default(),
        }
    }
}

/// "#rrggbb" -> ARGB
pub fn color(hex: &str, alpha: u32) -> u32 {
    let rgb = hex.strip_prefix('#').filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or(0x808080);
    alpha.min(255) << 24 | rgb
}

/// Czytelny kolor napisu na danym tle
pub fn ink(bg: u32) -> u32 {
    let l = (bg >> 16 & 255) * 299 + (bg >> 8 & 255) * 587 + (bg & 255) * 114;
    if l > 140_000 { 0xff14161a } else { 0xffffffff }
}

pub fn path() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name("dock.toml")
}

pub fn parse(text: &str) -> Result<Config, String> {
    toml::from_str(text).map(limit).map_err(|e| e.message().to_string())
}

pub fn limit(mut c: Config) -> Config {
    c.wielkosc_ikon = c.wielkosc_ikon.clamp(16.0, 128.0);
    c.odstep = c.odstep.clamp(0.0, 64.0);
    c.margines = c.margines.clamp(0.0, 64.0);
    c.zaokraglenie = c.zaokraglenie.clamp(0.0, 100.0);
    c.powiekszenie = c.powiekszenie.clamp(1.0, 2.0);
    c.od_dolu = c.od_dolu.clamp(0, 500);
    c.krycie = c.krycie.min(100);
    c.dodatki.przypomnienie_min = c.dodatki.przypomnienie_min.min(1440);
    c.dodatki.miasto = c.dodatki.miasto.chars().filter(|c| !c.is_control()).take(60).collect::<String>().trim().into();
    (c.dodatki.godzina_od, c.dodatki.godzina_do) = (c.dodatki.godzina_od.min(1439), c.dodatki.godzina_do.min(1439));
    c.pulpit.truncate(30);
    for d in &mut c.pulpit {
        d.skala = if d.skala.is_finite() { d.skala.clamp(0.6, 2.5) } else { 1.0 };
    }
    c
}

pub fn template(pins: &[String]) -> String {
    let list: String = pins.iter().map(|p| format!("  '{p}',\n")).collect();
    format!(
        r##"# Docko settings. Save the file and the changes appear by themselves.

language = "en"              # language: en, pl

icon_size = 40.0
spacing = 12.0               # space between icons
padding = 10.0               # from icons to the dock's edge
edge_distance = 8            # distance from the screen edge or the Windows taskbar
corner_radius = 18.0
magnification = 1.25         # icon under the cursor; 1.0 = no effect
position = "center"          # left, center, right; on a side edge: top, center, bottom
edge = "bottom"              # screen edge: bottom, left, right

background = "#1e2026"
opacity = 84                 # 0-100
border = "#4a4e5a"
accent = "#4ca0ff"
text = "#ebeef5"

open_windows = true          # also show apps that aren't pinned
hide_taskbar = true          # the Windows taskbar comes back when Docko is closed
auto_hide = true             # tucks away behind maximized windows; hover the screen edge to bring it back
top_bar = false              # macOS-like top bar
widgets_on_top_bar = false   # widgets on the top bar instead of the dock
wave = false                 # neighboring icons grow under the cursor too
clock = true
date = true
widgets = []                 # file names from the widzety folder

# .lnk shortcuts, .exe apps or folders, in dock order
pinned = [
{list}]
"##
    )
}

/// Wpisuje ustawienia do istniejącego tekstu; komentarze, układ i niezmienione wartości zostają.
/// None = tekstu nie da się poprawić (błąd składni albo nieznany klucz).
fn merge(text: &str, c: &Config) -> Option<String> {
    use toml_edit::{Array, DocumentMut, Item, Value};
    let old = parse(text).ok()?;
    let mut doc: DocumentMut = text.parse().ok()?;
    crate::names::modernize(doc.as_table_mut());
    let mut set = |key: &str, changed: bool, v: Value| {
        if !changed {
            return;
        }
        let decor = doc.get(key).and_then(Item::as_value).map(|o| o.decor().clone());
        doc[key] = Item::Value(v);
        if let (Some(d), Some(v)) = (decor, doc[key].as_value_mut()) {
            *v.decor_mut() = d;
        }
    };
    let f = |v: f32| Value::from((v as f64 * 100.0).round() / 100.0);
    set("icon_size", c.wielkosc_ikon != old.wielkosc_ikon, f(c.wielkosc_ikon));
    set("spacing", c.odstep != old.odstep, f(c.odstep));
    set("padding", c.margines != old.margines, f(c.margines));
    set("edge_distance", c.od_dolu != old.od_dolu, (c.od_dolu as i64).into());
    set("corner_radius", c.zaokraglenie != old.zaokraglenie, f(c.zaokraglenie));
    set("magnification", c.powiekszenie != old.powiekszenie, f(c.powiekszenie));
    set("opacity", c.krycie != old.krycie, (c.krycie as i64).into());
    for (k, new, old) in [("language", &c.jezyk, &old.jezyk), ("profile", &c.profil, &old.profil), ("position", &c.pozycja, &old.pozycja), ("edge", &c.krawedz, &old.krawedz), ("background", &c.tlo, &old.tlo), ("border", &c.obwodka, &old.obwodka), ("accent", &c.akcent, &old.akcent), ("text", &c.tekst, &old.tekst)] {
        set(k, new != old, new.as_str().into());
    }
    for (k, new, old) in [("open_windows", c.otwarte_okna, old.otwarte_okna), ("docko_icon", c.ikona_docko, old.ikona_docko), ("windows_icon", c.ikona_windows, old.ikona_windows), ("hide_taskbar", c.chowaj_pasek, old.chowaj_pasek), ("auto_hide", c.chowaj_dock, old.chowaj_dock), ("top_bar", c.gorny_pasek, old.gorny_pasek), ("widgets_on_top_bar", c.widzety_u_gory, old.widzety_u_gory), ("wave", c.fala, old.fala), ("clock", c.zegar, old.zegar), ("date", c.data, old.data)] {
        set(k, new != old, new.into());
    }
    let mut list: Array = c.przypiete.iter().map(String::as_str).collect();
    for v in list.iter_mut() {
        v.decor_mut().set_prefix("\n  ");
    }
    if !list.is_empty() {
        list.set_trailing("\n");
        list.set_trailing_comma(true);
    }
    let ids: Array = c.widzety.iter().map(String::as_str).collect();
    set("widgets", c.widzety != old.widzety, ids.into());
    let desk: Array = c
        .pulpit
        .iter()
        .map(|d| {
            let mut t = toml_edit::InlineTable::new();
            t.insert("widget", d.widzet.as_str().into());
            t.insert("x", (d.x as i64).into());
            t.insert("y", (d.y as i64).into());
            t.insert("scale", f(d.skala));
            t
        })
        .collect();
    set("desktop", c.pulpit != old.pulpit, desk.into());
    set("pinned", c.przypiete != old.przypiete, list.into());
    let table = |v: Result<toml::Value, _>| v.ok().and_then(|v: toml::Value| v.as_table().cloned());
    for (name, new, old) in [("extras", table(toml::Value::try_from(&c.dodatki)), table(toml::Value::try_from(&old.dodatki))), ("tools", table(toml::Value::try_from(&c.narzedzia)), table(toml::Value::try_from(&old.narzedzia)))] {
        let (new, old) = (new?, old?);
        for (k, v) in new.iter().filter(|(k, v)| old.get(*k) != Some(v)) {
            doc[name].or_insert(toml_edit::table())[k] = toml_edit::value(match v {
                toml::Value::Boolean(b) => Value::from(*b),
                toml::Value::Integer(i) => (*i).into(),
                v => v.as_str().unwrap_or_default().into(),
            });
        }
    }
    Some(doc.to_string())
}

/// Zapisuje ustawienia. Uszkodzony plik zostaje obok jako dock-bledny.toml.
pub fn save(c: &Config) -> Result<(), String> {
    let old = std::fs::read_to_string(path()).unwrap_or_default();
    let text = match merge(&old, c) {
        Some(t) => t,
        None => {
            std::fs::write(path().with_file_name("dock-bledny.toml"), &old).map_err(|e| e.to_string())?;
            merge(&template(&[]), c).ok_or("błąd szablonu")?
        }
    };
    let tmp = path().with_extension("tmp");
    std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path())).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_keeps_comments_and_untouched_lines() {
        let text = template(&["C:\\a.lnk".into()]) + "# mój komentarz\n";
        let mut c = parse(&text).unwrap();
        assert_eq!(merge(&text, &c).unwrap(), text);
        c.wielkosc_ikon = 52.0;
        c.tlo = "#000000".into();
        c.jezyk = "pl".into();
        c.zegar = false;
        c.gorny_pasek = true;
        c.krawedz = "left".into();
        c.dodatki.kosz = true;
        c.narzedzia.nie_usypiaj = true;
        c.narzedzia.skrot_tekst = "Win+Alt+9".into();
        c.dodatki.miasto = "Łódź".into();
        c.pulpit = vec![Desk { widzet: "@calendar".into(), x: -5, y: 40, skala: 1.2 }];
        c.widzety = vec!["procesor".into(), "żółw".into()];
        c.przypiete = vec!["C:\\b'c.exe".into(), "C:\\a.lnk".into()];
        let out = merge(&text, &c).unwrap();
        assert_eq!(parse(&out).unwrap(), c);
        assert!(out.contains("# mój komentarz") && out.contains("hide_taskbar = true          # the Windows"));
        let mut d = c.clone();
        d.powiekszenie = 1.4;
        d.dodatki.kosz = false;
        d.zegar = true;
        d.przypiete.clear();
        let out = merge(&out, &d).unwrap();
        assert!(out.contains("magnification = 1.4         # icon"), "{out}");
        assert_eq!(parse(&out).unwrap(), d);
        assert!(merge("literowka = 1", &c).is_none() && merge("a = ", &c).is_none());
        assert_eq!(parse(&merge("", &c).unwrap()).unwrap(), c);
    }
    #[test]
    fn template_is_valid_and_limits_work() {
        let c = parse(&template(&[r"C:\A b\x.lnk".into()])).unwrap();
        assert_eq!(c.przypiete, [r"C:\A b\x.lnk"]);
        assert_eq!(parse("wielkosc_ikon = 9000.0").unwrap().wielkosc_ikon, 128.0);
        assert!(parse("tlo = ").is_err() && parse("literowka = 1").is_err());
        assert_eq!((color("#0a0b0c", 255), color("źle", 0)), (0xff0a0b0c, 0x808080));
    }
}

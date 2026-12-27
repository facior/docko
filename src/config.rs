//! The dock.toml file next to the program. Changes work as soon as it is saved.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// 1.4 instead of 1.399999976
fn short<S: serde::Serializer>(v: &f32, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_f64((*v as f64 * 100.0).round() / 100.0)
}

/// A widget on the desktop
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Desk {
    #[serde(alias = "widzet", deserialize_with = "crate::names::builtin")]
    pub widget: String,
    pub x: i32,
    pub y: i32,
    #[serde(default = "one")]
    #[serde(alias = "skala")]
    pub scale: f32,
}
/// What the user changed about one icon, or a custom button ("@button|id"). Paths and commands are private: they never go into a theme.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Own {
    /// an entry of the dock: a path from `pinned`, "@button|id" or a built-in one like "@bin"
    pub item: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// an image file
    #[serde(skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// what a button opens: a path, "path" with arguments, https:// or keys:Ctrl+Shift+S
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub run: Vec<String>,
    /// mouse actions, empty = the usual one; see `ACTIONS` and `WHEEL` in main.rs
    #[serde(skip_serializing_if = "String::is_empty")]
    pub click: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub middle: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub wheel: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub right: String,
}

/// One more dock: the look and contents of a profile at another edge
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct ExtraDock {
    pub profile: String,
    pub edge: String,
    pub position: String,
}

/// Finer look settings. The defaults look exactly like Docko without them.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Style {
    /// empty = Segoe UI
    pub font: String,
    /// percent
    pub text_size: u32,
    pub seconds: bool,
    pub hours_12: bool,
    /// "" = short, full, numbers, iso
    pub date_format: String,
    /// mark of an open app: "" = line, dot, bar, none
    pub mark: String,
    /// empty = the accent
    pub mark_color: String,
    /// the icon jumps when an app starts
    pub bounce: bool,
    /// "" = normal, slow, fast, off
    pub speed: String,
    /// second background color; empty = one color
    pub background_2: String,
    /// "" = down, across
    pub gradient: String,
    pub shadow: bool,
    pub blur: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self { font: String::new(), text_size: 100, seconds: false, hours_12: false, date_format: String::new(), mark: String::new(), mark_color: String::new(), bounce: false, speed: String::new(), background_2: String::new(), gradient: String::new(), shadow: false, blur: false }
    }
}

fn simple(s: &Style) -> bool {
    *s == Style::default()
}

fn checked(mut s: Style) -> Style {
    s.font = tidy(&s.font, 60);
    s.text_size = s.text_size.clamp(80, 130);
    for (v, all) in [(&mut s.date_format, &["full", "numbers", "iso"][..]), (&mut s.mark, &["dot", "bar", "none"]), (&mut s.speed, &["slow", "fast", "off"]), (&mut s.gradient, &["across"])] {
        if !all.contains(&v.as_str()) {
            v.clear();
        }
    }
    for v in [&mut s.mark_color, &mut s.background_2] {
        if !is_color(v) {
            v.clear();
        }
    }
    s
}

pub fn is_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

fn tidy(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(n).collect::<String>().trim().into()
}

fn one() -> f32 {
    1.0
}

/// The Extras tab. These belong to the user, so they never go into themes.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Extras {
    #[serde(alias = "podglad_okien")]
    pub window_previews: bool,
    #[serde(alias = "przeciaganie")]
    pub drag_and_drop: bool,
    /// clicking a folder opens a list of its files
    #[serde(alias = "lista_folderu")]
    pub folder_list: bool,
    /// Ctrl+Alt+D brings out a hidden dock
    #[serde(alias = "skrot")]
    pub hotkey: bool,
    #[serde(alias = "przypomnienia")]
    pub reminders: bool,
    #[serde(alias = "przypomnienie_min")]
    pub reminder_minutes: u32,
    #[serde(alias = "drugi_monitor")]
    pub second_monitor: bool,
    /// a button that shows the Windows taskbar for a moment
    #[serde(alias = "ikony_zegara")]
    pub tray_button: bool,
    #[serde(alias = "kosz")]
    pub recycle_bin: bool,
    #[serde(alias = "muzyka")]
    pub music: bool,
    #[serde(alias = "glosnosc")]
    pub volume: bool,
    #[serde(alias = "wydarzenie")]
    pub event: bool,
    #[serde(alias = "pogoda")]
    pub weather: bool,
    #[serde(alias = "miasto")]
    pub city: String,
    /// colors change together with the Windows mode
    #[serde(alias = "motyw")]
    pub follow_windows_theme: bool,
    #[serde(alias = "liczniki")]
    pub badges: bool,
    #[serde(alias = "minutnik")]
    pub timer: bool,
    /// an icon that arranges the remembered windows
    #[serde(alias = "uklad_okien")]
    pub window_layout: bool,
    #[serde(alias = "uklad_z_profilem")]
    pub layout_with_profile: bool,
    /// extra monitor: "" = the same, "@clock" = clock and music, otherwise a profile name
    #[serde(alias = "drugi_uklad", deserialize_with = "crate::names::builtin")]
    pub second_monitor_layout: String,
    #[serde(alias = "aktualizacje")]
    pub updates: bool,
    #[serde(alias = "auto_gry")]
    pub auto_games: bool,
    #[serde(alias = "profil_gry")]
    pub games_profile: String,
    #[serde(alias = "auto_godziny")]
    pub auto_hours: bool,
    #[serde(alias = "profil_godziny")]
    pub hours_profile: String,
    /// minutes since midnight
    #[serde(alias = "godzina_od")]
    pub hours_from: u32,
    #[serde(alias = "godzina_do")]
    pub hours_to: u32,
    /// the profile that returns after an automatic one
    #[serde(alias = "profil_przed")]
    pub previous_profile: String,
    /// dock colors picked from the wallpaper
    pub wallpaper_colors: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub docks: Vec<ExtraDock>,
}

impl Default for Extras {
    fn default() -> Self {
        Self {
            window_previews: true, drag_and_drop: true, folder_list: true, hotkey: true, reminders: true, reminder_minutes: 10, second_monitor: true,
            tray_button: true, recycle_bin: false, music: false, volume: false, event: false, weather: false, city: String::new(),
            follow_windows_theme: false, badges: true, timer: false, window_layout: false, layout_with_profile: false, second_monitor_layout: String::new(), updates: false,
            auto_games: false, games_profile: String::new(), auto_hours: false, hours_profile: String::new(), hours_from: 480, hours_to: 960, previous_profile: String::new(), wallpaper_colors: false, docks: vec![],
        }
    }
}

/// The Tools tab, also belongs to the user
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Tools {
    #[serde(alias = "szukajka")]
    pub search: bool,
    #[serde(alias = "kolory")]
    pub colors: bool,
    #[serde(alias = "tekst")]
    pub text: bool,
    #[serde(alias = "na_wierzchu")]
    pub always_on_top: bool,
    #[serde(alias = "schowek")]
    pub clipboard: bool,
    #[serde(alias = "nie_usypiaj")]
    pub keep_awake: bool,
    /// a window dragged with Shift snaps into a part of the screen
    #[serde(alias = "strefy")]
    pub zones: bool,
    #[serde(alias = "uklad_stref", deserialize_with = "crate::names::choice")]
    pub zone_layout: String,
    /// what search shows besides apps
    #[serde(alias = "szukaj_obliczen")]
    pub search_math: bool,
    #[serde(alias = "szukaj_plikow")]
    pub search_files: bool,
    #[serde(alias = "szukaj_polecen")]
    pub search_commands: bool,
    #[serde(alias = "skrot_szukajka")]
    pub hotkey_search: String,
    #[serde(alias = "skrot_kolory")]
    pub hotkey_colors: String,
    #[serde(alias = "skrot_tekst")]
    pub hotkey_text: String,
    #[serde(alias = "skrot_na_wierzchu")]
    pub hotkey_always_on_top: String,
    #[serde(alias = "skrot_schowek")]
    pub hotkey_clipboard: String,
}

impl Default for Tools {
    fn default() -> Self {
        // AltGr is Ctrl+Alt, so none of these hotkeys may take away a Polish letter
        let k = |c: &str| format!("Ctrl+Alt+{c}");
        Self { search: true, colors: true, text: true, always_on_top: true, clipboard: true, keep_awake: false, zones: true, zone_layout: "halves".into(), search_math: true, search_files: true, search_commands: true, hotkey_search: k("F"), hotkey_colors: k("K"), hotkey_text: k("T"), hotkey_always_on_top: k("P"), hotkey_clipboard: k("V") }
    }
}

/// this many of the first tools have a hotkey
pub const KEYS: usize = 5;

impl Tools {
    pub fn on(&mut self, i: usize) -> &mut bool {
        [&mut self.search, &mut self.colors, &mut self.text, &mut self.always_on_top, &mut self.clipboard, &mut self.keep_awake, &mut self.zones].into_iter().nth(i).expect("narzędzie")
    }
    pub fn finds(&mut self, i: usize) -> &mut bool {
        [&mut self.search_math, &mut self.search_files, &mut self.search_commands].into_iter().nth(i).expect("rodzaj wyników")
    }
    pub fn keys(&self) -> [&String; KEYS] {
        [&self.hotkey_search, &self.hotkey_colors, &self.hotkey_text, &self.hotkey_always_on_top, &self.hotkey_clipboard]
    }
    pub fn key(&mut self, i: usize) -> &mut String {
        [&mut self.hotkey_search, &mut self.hotkey_colors, &mut self.hotkey_text, &mut self.hotkey_always_on_top, &mut self.hotkey_clipboard].into_iter().nth(i).expect("skrót")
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
    #[serde(alias = "jezyk")]
    pub language: String,
    /// name of the current profile; empty = no profiles
    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(alias = "profil")]
    pub profile: String,
    #[serde(serialize_with = "short")]
    #[serde(alias = "wielkosc_ikon")]
    pub icon_size: f32,
    #[serde(serialize_with = "short")]
    #[serde(alias = "odstep")]
    pub spacing: f32,
    #[serde(serialize_with = "short")]
    #[serde(alias = "margines")]
    pub padding: f32,
    #[serde(alias = "od_dolu")]
    pub edge_distance: i32,
    #[serde(serialize_with = "short")]
    #[serde(alias = "zaokraglenie")]
    pub corner_radius: f32,
    #[serde(serialize_with = "short")]
    #[serde(alias = "powiekszenie")]
    pub magnification: f32,
    #[serde(alias = "pozycja", deserialize_with = "crate::names::choice")]
    pub position: String,
    /// bottom, left, right
    #[serde(alias = "krawedz", deserialize_with = "crate::names::choice")]
    pub edge: String,
    #[serde(alias = "tlo")]
    pub background: String,
    #[serde(alias = "krycie")]
    pub opacity: u32,
    #[serde(alias = "obwodka")]
    pub border: String,
    #[serde(alias = "akcent")]
    pub accent: String,
    #[serde(alias = "tekst")]
    pub text: String,
    #[serde(alias = "otwarte_okna")]
    pub open_windows: bool,
    /// the first icons: Docko settings and the Start menu
    #[serde(alias = "ikona_docko")]
    pub docko_icon: bool,
    #[serde(alias = "ikona_windows")]
    pub windows_icon: bool,
    #[serde(alias = "chowaj_pasek")]
    pub hide_taskbar: bool,
    /// hides the dock while there is a maximized window on the main screen
    #[serde(alias = "chowaj_dock")]
    pub auto_hide: bool,
    #[serde(alias = "gorny_pasek")]
    pub top_bar: bool,
    /// widgets on the top bar instead of the dock
    #[serde(alias = "widzety_u_gory")]
    pub widgets_on_top_bar: bool,
    /// neighboring icons also grow under the cursor
    #[serde(alias = "fala")]
    pub wave: bool,
    #[serde(alias = "zegar")]
    pub clock: bool,
    #[serde(alias = "data")]
    pub date: bool,
    /// file names from the `widgets` folder
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(alias = "widzety")]
    pub widgets: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(alias = "pulpit")]
    pub desktop: Vec<Desk>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(alias = "przypiete")]
    pub pinned: Vec<String>,
    #[serde(skip_serializing_if = "plain")]
    #[serde(alias = "dodatki")]
    pub extras: Extras,
    #[serde(skip_serializing_if = "usual")]
    #[serde(alias = "narzedzia")]
    pub tools: Tools,
    #[serde(skip_serializing_if = "simple")]
    pub style: Style,
    /// picture on the dock instead of a color; belongs to the user, like the icons
    #[serde(skip_serializing_if = "String::is_empty")]
    pub background_image: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub icons: Vec<Own>,
}

impl Config {
    /// Changes to one icon
    pub fn own(&self, item: &str) -> Option<&Own> {
        self.icons.iter().find(|o| o.item == item)
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: "en".into(), profile: String::new(), icon_size: 40.0, spacing: 12.0, padding: 10.0, edge_distance: 8, corner_radius: 18.0, magnification: 1.25,
            position: "center".into(), edge: "bottom".into(), background: "#1e2026".into(), opacity: 84, border: "#4a4e5a".into(), accent: "#4ca0ff".into(),
            text: "#ebeef5".into(), open_windows: true, docko_icon: true, windows_icon: true, hide_taskbar: true, auto_hide: true, top_bar: false, widgets_on_top_bar: false, wave: false, clock: true, date: true, widgets: vec![], desktop: vec![], pinned: vec![], extras: Extras::default(), tools: Tools::default(), style: Style::default(), background_image: String::new(), icons: vec![],
        }
    }
}

/// "#rrggbb" -> ARGB
pub fn color(hex: &str, alpha: u32) -> u32 {
    let rgb = hex.strip_prefix('#').filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or(0x808080);
    alpha.min(255) << 24 | rgb
}

/// A readable text color for the given background
pub fn ink(bg: u32) -> u32 {
    let l = (bg >> 16 & 255) * 299 + (bg >> 8 & 255) * 587 + (bg & 255) * 114;
    if l > 140_000 { 0xff14161a } else { 0xffffffff }
}

/// Folder with the user's files. The installed program can't write next to itself, so its files are in %APPDATA%\Docko;
/// any other copy keeps them next to the program.
pub fn home() -> PathBuf {
    static HOME: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    HOME.get_or_init(|| {
        let dir = std::env::current_exe().unwrap_or_default().parent().map(PathBuf::from).unwrap_or_default();
        if crate::setup::programs().is_some_and(|p| p == dir) { crate::setup::data().unwrap_or(dir) } else { dir }
    })
    .clone()
}

pub fn path() -> PathBuf {
    home().join("dock.toml")
}

pub fn parse(text: &str) -> Result<Config, String> {
    toml::from_str(text).map(limit).map_err(|e| e.message().to_string())
}

pub fn limit(mut c: Config) -> Config {
    c.icon_size = c.icon_size.clamp(16.0, 128.0);
    c.spacing = c.spacing.clamp(0.0, 64.0);
    c.padding = c.padding.clamp(0.0, 64.0);
    c.corner_radius = c.corner_radius.clamp(0.0, 100.0);
    c.magnification = c.magnification.clamp(1.0, 2.0);
    c.edge_distance = c.edge_distance.clamp(0, 500);
    c.opacity = c.opacity.min(100);
    c.extras.reminder_minutes = c.extras.reminder_minutes.min(1440);
    c.extras.city = c.extras.city.chars().filter(|c| !c.is_control()).take(60).collect::<String>().trim().into();
    (c.extras.hours_from, c.extras.hours_to) = (c.extras.hours_from.min(1439), c.extras.hours_to.min(1439));
    c.style = checked(c.style);
    c.background_image = tidy(&c.background_image, 500);
    c.icons.truncate(200);
    for o in &mut c.icons {
        (o.name, o.icon) = (tidy(&o.name, 60), tidy(&o.icon, 500));
        o.run = o.run.iter().map(|r| tidy(r, 1000)).filter(|r| !r.is_empty()).take(12).collect();
    }
    c.extras.docks.truncate(3);
    c.desktop.truncate(30);
    for d in &mut c.desktop {
        d.scale = if d.scale.is_finite() { d.scale.clamp(crate::desktop::SMALLEST, crate::desktop::LARGEST) } else { 1.0 };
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
widgets = []                 # file names from the widgets folder

# .lnk shortcuts, .exe apps or folders, in dock order
pinned = [
{list}]
"##
    )
}

/// Writes the settings into existing text; comments, layout and unchanged values stay.
/// None = the text can't be fixed (a syntax error or an unknown key).
pub fn merge(text: &str, c: &Config) -> Option<String> {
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
    set("icon_size", c.icon_size != old.icon_size, f(c.icon_size));
    set("spacing", c.spacing != old.spacing, f(c.spacing));
    set("padding", c.padding != old.padding, f(c.padding));
    set("edge_distance", c.edge_distance != old.edge_distance, (c.edge_distance as i64).into());
    set("corner_radius", c.corner_radius != old.corner_radius, f(c.corner_radius));
    set("magnification", c.magnification != old.magnification, f(c.magnification));
    set("opacity", c.opacity != old.opacity, (c.opacity as i64).into());
    for (k, new, old) in [("language", &c.language, &old.language), ("profile", &c.profile, &old.profile), ("position", &c.position, &old.position), ("edge", &c.edge, &old.edge), ("background", &c.background, &old.background), ("border", &c.border, &old.border), ("accent", &c.accent, &old.accent), ("text", &c.text, &old.text), ("background_image", &c.background_image, &old.background_image)] {
        set(k, new != old, new.as_str().into());
    }
    for (k, new, old) in [("open_windows", c.open_windows, old.open_windows), ("docko_icon", c.docko_icon, old.docko_icon), ("windows_icon", c.windows_icon, old.windows_icon), ("hide_taskbar", c.hide_taskbar, old.hide_taskbar), ("auto_hide", c.auto_hide, old.auto_hide), ("top_bar", c.top_bar, old.top_bar), ("widgets_on_top_bar", c.widgets_on_top_bar, old.widgets_on_top_bar), ("wave", c.wave, old.wave), ("clock", c.clock, old.clock), ("date", c.date, old.date)] {
        set(k, new != old, new.into());
    }
    let mut list: Array = c.pinned.iter().map(String::as_str).collect();
    for v in list.iter_mut() {
        v.decor_mut().set_prefix("\n  ");
    }
    if !list.is_empty() {
        list.set_trailing("\n");
        list.set_trailing_comma(true);
    }
    let ids: Array = c.widgets.iter().map(String::as_str).collect();
    set("widgets", c.widgets != old.widgets, ids.into());
    let desk: Array = c
        .desktop
        .iter()
        .map(|d| {
            let mut t = toml_edit::InlineTable::new();
            t.insert("widget", d.widget.as_str().into());
            t.insert("x", (d.x as i64).into());
            t.insert("y", (d.y as i64).into());
            t.insert("scale", f(d.scale));
            t
        })
        .collect();
    set("desktop", c.desktop != old.desktop, desk.into());
    set("pinned", c.pinned != old.pinned, list.into());
    let table = |v: Result<toml::Value, _>| v.ok().and_then(|v: toml::Value| v.as_table().cloned());
    for (name, new, old) in [("extras", table(toml::Value::try_from(&c.extras)), table(toml::Value::try_from(&old.extras))), ("tools", table(toml::Value::try_from(&c.tools)), table(toml::Value::try_from(&old.tools))), ("style", table(toml::Value::try_from(&c.style)), table(toml::Value::try_from(&old.style)))] {
        let (new, old) = (new?, old?);
        for (k, v) in new.iter().filter(|(k, v)| old.get(*k) != Some(v)) {
            doc[name].or_insert(toml_edit::table())[k] = toml_edit::value(edit(v));
        }
        // empty lists aren't written, so the old ones have to go
        for k in old.keys().filter(|k| !new.contains_key(*k)) {
            if let Some(t) = doc.get_mut(name).and_then(Item::as_table_like_mut) {
                t.remove(k);
            }
        }
    }
    if c.icons != old.icons {
        let mut list = toml_edit::ArrayOfTables::new();
        for o in &c.icons {
            list.push(table(toml::Value::try_from(o))?.iter().map(|(k, v)| (k.as_str(), Item::Value(edit(v)))).collect());
        }
        if list.is_empty() { doc.remove("icons"); } else { doc["icons"] = Item::ArrayOfTables(list); }
    }
    Some(doc.to_string())
}

fn edit(v: &toml::Value) -> toml_edit::Value {
    match v {
        toml::Value::Boolean(b) => (*b).into(),
        toml::Value::Integer(i) => (*i).into(),
        toml::Value::Array(a) => a.iter().map(edit).collect::<toml_edit::Array>().into(),
        toml::Value::Table(t) => toml_edit::Value::InlineTable(t.iter().map(|(k, v)| (k.as_str(), edit(v))).collect()),
        v => v.as_str().unwrap_or_default().into(),
    }
}

/// Saves the settings. A damaged file stays next to it as dock-damaged.toml.
pub fn save(c: &Config) -> Result<(), String> {
    let old = std::fs::read_to_string(path()).unwrap_or_default();
    let text = match merge(&old, c) {
        Some(t) => t,
        None => {
            std::fs::write(path().with_file_name("dock-damaged.toml"), &old).map_err(|e| e.to_string())?;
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
        c.icon_size = 52.0;
        c.background = "#000000".into();
        c.language = "pl".into();
        c.clock = false;
        c.top_bar = true;
        c.edge = "left".into();
        c.extras.recycle_bin = true;
        c.tools.keep_awake = true;
        c.tools.hotkey_text = "Win+Alt+9".into();
        c.extras.city = "Łódź".into();
        c.desktop = vec![Desk { widget: "@calendar".into(), x: -5, y: 40, scale: 1.2 }];
        c.widgets = vec!["procesor".into(), "żółw".into()];
        c.style = Style { font: "Consolas".into(), text_size: 120, seconds: true, mark: "dot".into(), background_2: "#112233".into(), shadow: true, ..Default::default() };
        c.background_image = "C:\\a'b.png".into();
        c.icons = vec![Own { item: "@button|praca".into(), name: "Praca".into(), run: vec!["https://example.com".into(), "\"C:\\a b.exe\" --x".into()], wheel: "volume".into(), ..Default::default() }];
        c.extras.docks = vec![ExtraDock { profile: "Boczny".into(), edge: "left".into(), position: "center".into() }];
        c.pinned = vec!["C:\\b'c.exe".into(), "C:\\a.lnk".into()];
        let out = merge(&text, &c).unwrap();
        assert_eq!(parse(&out).unwrap(), c);
        assert!(out.contains("# mój komentarz") && out.contains("hide_taskbar = true          # the Windows"));
        let mut d = c.clone();
        d.magnification = 1.4;
        d.extras.recycle_bin = false;
        d.clock = true;
        d.pinned.clear();
        d.icons.clear();
        d.extras.docks.clear();
        d.style.seconds = false;
        let out = merge(&out, &d).unwrap();
        assert!(out.contains("magnification = 1.4         # icon"), "{out}");
        assert_eq!(parse(&out).unwrap(), d);
        assert!(merge("literowka = 1", &c).is_none() && merge("a = ", &c).is_none());
        assert_eq!(parse(&merge("", &c).unwrap()).unwrap(), c);
    }
    #[test]
    fn template_is_valid_and_limits_work() {
        let c = parse(&template(&[r"C:\A b\x.lnk".into()])).unwrap();
        assert_eq!(c.pinned, [r"C:\A b\x.lnk"]);
        assert_eq!(parse("wielkosc_ikon = 9000.0").unwrap().icon_size, 128.0);
        assert!(parse("tlo = ").is_err() && parse("literowka = 1").is_err());
        assert_eq!((color("#0a0b0c", 255), color("źle", 0)), (0xff0a0b0c, 0x808080));
    }
}

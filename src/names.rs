//! Docko's files use English names. Up to version 0.3.2 they were Polish: those still load and become English when saved.
//! The files and folders themselves got English names in 0.4.0 and are renamed when the dock starts.
//! Each struct field is named as in the file and carries its old name in `alias`; this file has the values and the conversion of an existing dock.toml.
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;
use std::path::Path;
use toml_edit::{InlineTable, Item, Key, Table, Value};

/// Keys from dock.toml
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
/// Data in a widget's text
const DATA: &[(&str, &str)] = &[
    ("dysk", "disk"), ("dysk_wolne", "disk_free"), ("bateria", "battery"), ("godzina", "time"), ("data", "date"), ("dzien", "day"), ("tydzien", "week"), ("dziala", "uptime"),
    ("utwor", "track"), ("wykonawca", "artist"), ("glosnosc", "volume"), ("pogoda", "weather"), ("pogoda_opis", "weather_text"), ("wydarzenie", "event"), ("kiedy", "when"),
];

fn find(list: &[(&str, &'static str)], old: &str) -> Option<&'static str> {
    list.iter().find(|p| p.0 == old).map(|p| p.1)
}

/// Position, edge, zone layout, progress bar
pub fn choice<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    String::deserialize(d).map(|s| find(CHOICES, &s).map_or(s, String::from))
}

/// Built-in desktop widgets and the clock layout; custom names stay, even if they sound like an old word from the file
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

/// Changes the names in place: order and comments stay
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

/// Files and folders next to dock.toml
pub const OLD_FILES: [(&str, &str); 15] = [
    ("widzety", "widgets"), ("szablony", "themes"), ("profile", "profiles"), ("uklady", "layouts"), ("kalendarze", "calendars"), ("cofanie", "undo"), ("jezyki", "languages"),
    ("dock-bledny.toml", "dock-damaged.toml"), ("pogoda.txt", "weather.txt"), ("minutnik.txt", "timer.txt"), ("galeria.toml", "gallery.toml"), ("aktualizacja.txt", "update.txt"),
    ("po-aktualizacji.txt", "updated.txt"), ("pasek-przed-ukryciem.txt", "taskbar-state.txt"), ("kopia-przed-przywroceniem.toml", "backup-before-restore.toml"),
];
/// Files in those folders, already under their new names
const INSIDE: [(&str, &str, &str); 4] = [
    ("layouts", "_bez-profilu.toml", "_no-profile.toml"), ("undo", "_bez-profilu.toml", "_no-profile.toml"), ("calendars", "konta.toml", "accounts.toml"), ("calendars", "wydarzenia.dat", "events.dat"),
];
/// Sample widgets. The settings point to them by file name.
const SAMPLES: [(&str, &str); 8] = [
    ("procesor", "cpu"), ("pamiec", "memory"), ("dysk", "disk"), ("bateria", "battery"), ("tydzien", "week"), ("nowy-rok", "new-year"), ("siec", "network"), ("od-wlaczenia", "uptime"),
];
type Ids = Vec<(&'static str, &'static str)>;

/// Renames without ever overwriting: when both exist, the old one stays. A folder in use is moved file by file.
fn shift(old: &Path, new: &Path) {
    if !old.exists() || (!new.exists() && std::fs::rename(old, new).is_ok()) || !old.is_dir() {
        return;
    }
    let _ = std::fs::create_dir_all(new);
    for f in std::fs::read_dir(old).into_iter().flatten().flatten() {
        let to = new.join(f.file_name());
        if !to.exists() {
            let _ = std::fs::rename(f.path(), to);
        }
    }
    // only an empty one goes away
    let _ = std::fs::remove_dir(old);
}

/// Gives the user's files from older versions their English names. Without dock.toml it does nothing, because then this
/// may be any folder, e.g. Downloads.
pub fn rename_files(home: &Path) {
    let main = home.join("dock.toml");
    if !main.exists() {
        return;
    }
    for (old, new) in OLD_FILES {
        shift(&home.join(old), &home.join(new));
    }
    for (dir, old, new) in INSIDE {
        shift(&home.join(dir).join(old), &home.join(dir).join(new));
    }
    let _ = rename_samples(home, &main);
}

/// The old files go away last, so an interrupted change is finished at the next start
fn rename_samples(home: &Path, main: &Path) -> std::io::Result<()> {
    let file = |id: &str| home.join("widgets").join(format!("{id}.toml"));
    let mut ids = Ids::new();
    for (old, new) in SAMPLES {
        let Ok(b) = std::fs::read(file(old)) else { continue };
        // someone else's widget under the new name: both stay as they are
        if !file(new).exists() || std::fs::read(file(new))? == b {
            ids.push((old, new));
        }
    }
    if ids.is_empty() {
        return Ok(());
    }
    // a damaged file has to be repaired by the user first
    let Some(settings) = point(&std::fs::read_to_string(main)?, &ids) else { return Ok(()) };
    for (old, new) in &ids {
        std::fs::copy(file(old), file(new))?;
    }
    let swap = |path: &Path, text: String| {
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path))
    };
    for p in std::fs::read_dir(home.join("profiles")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "toml")) {
        if let Some(t) = std::fs::read_to_string(&p).ok().and_then(|t| point(&t, &ids)) {
            swap(&p, t)?;
        }
    }
    swap(main, settings)?;
    for (old, new) in ids {
        std::fs::remove_file(file(old))?;
        crate::widgets::refresh(&file(new));
    }
    Ok(())
}

/// Settings or a profile with the new file names of widgets
fn point(text: &str, ids: &Ids) -> Option<String> {
    let mut doc: toml_edit::DocumentMut = text.parse().ok()?;
    modernize(doc.as_table_mut());
    let profile = ["layout", "uklad"].into_iter().find(|k| doc.get(k).is_some_and(Item::is_table));
    let t = match profile {
        Some(k) => doc[k].as_table_mut()?,
        None => doc.as_table_mut(),
    };
    let change = |v: &mut Value| {
        let Some(s) = v.as_str() else { return };
        let (head, id) = s.strip_prefix("@widget|").map_or(("", s), |id| ("@widget|", id));
        if let Some((_, new)) = ids.iter().find(|i| i.0 == id) {
            let decor = v.decor().clone();
            *v = format!("{head}{new}").into();
            *v.decor_mut() = decor;
        }
    };
    if let Some(a) = t.get_mut("widgets").and_then(Item::as_array_mut) {
        a.iter_mut().for_each(change);
    }
    // in the order of the dock a plain name is a program
    if let Some(a) = t.get_mut("pinned").and_then(Item::as_array_mut) {
        a.iter_mut().filter(|v| v.as_str().is_some_and(|s| s.starts_with("@widget|"))).for_each(change);
    }
    for (list, key) in [("desktop", "widget"), ("icons", "item")] {
        match t.get_mut(list) {
            Some(Item::Value(Value::Array(a))) => a.iter_mut().filter_map(|v| v.as_inline_table_mut()?.get_mut(key)).for_each(change),
            Some(Item::ArrayOfTables(a)) => a.iter_mut().filter_map(|t| t.get_mut(key)?.as_value_mut()).for_each(change),
            _ => {}
        }
    }
    Some(doc.to_string().replace("from the widzety folder", "from the widgets folder"))
}

/// A backup from an older version, with the new names
pub fn backup(files: BTreeMap<String, String>) -> BTreeMap<String, String> {
    let rename = |name: &str| {
        let Some((dir, file)) = name.split_once('/') else { return name.to_string() };
        let dir = find(&OLD_FILES, dir).unwrap_or(dir);
        let file = INSIDE.iter().find(|i| i.0 == dir && i.1 == file).map_or(file, |i| i.2);
        format!("{dir}/{file}")
    };
    let mut out: BTreeMap<String, String> = files.into_iter().map(|(n, t)| (rename(&n), t)).collect();
    let key = |id: &str| format!("widgets/{id}.toml");
    let ids: Ids = SAMPLES.into_iter().filter(|(old, new)| out.get(&key(old)).is_some_and(|t| out.get(&key(new)).is_none_or(|n| n == t))).collect();
    if ids.is_empty() {
        return out;
    }
    for (old, new) in &ids {
        if let Some(t) = out.remove(&key(old)) {
            out.insert(key(new), t);
        }
    }
    for (n, t) in &mut out {
        if n == "dock.toml" || n.starts_with("profiles/") {
            if let Some(new) = point(t, &ids) {
                *t = new;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: &str = "# moje\nwidzety = [\"dysk\", \"moj\"]  # file names from the widzety folder\npulpit = [{ widzet = \"bateria\", x = 1, y = 2, skala = 1.0 }]\npinned = [\"dysk\", \"@widget|dysk\"]\n\n[[icons]]\nitem = \"@widget|procesor\"\nname = \"x\"\n";

    fn check(c: &Config) {
        assert_eq!((c.widgets.clone(), c.desktop[0].widget.as_str(), c.pinned.clone(), c.icons[0].item.as_str()), (vec!["disk".to_string(), "moj".into()], "battery", vec!["dysk".into(), "@widget|disk".into()], "@widget|procesor"));
    }

    #[test]
    fn files_get_english_names() {
        let d = std::env::temp_dir().join(format!("docko-nazwy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let put = |n: &str, t: &str| {
            std::fs::create_dir_all(d.join(n).parent().unwrap()).unwrap();
            std::fs::write(d.join(n), t).unwrap();
        };
        let get = |n: &str| std::fs::read_to_string(d.join(n)).ok();
        let sample = "nazwa = 'Dysk C'\nikona = 'EDA2'\ntekst = '{dysk_wolne} GB'\nopis = 'wolne na C'\npasek = 'dysk'\nklik = 'ms-settings:storagesense'";
        for (n, t) in [("widzety/dysk.toml", sample), ("widzety/bateria.toml", "nazwa = 'Moja'\ntekst = 'b'"), ("widzety/moj.toml", "nazwa = 'm'\ntekst = 'm'"), ("widzety/procesor.toml", "nazwa = 'stary'\ntekst = '1'"), ("widzety/cpu.toml", "nazwa = 'inny'\ntekst = '2'"),
            ("uklady/_bez-profilu.toml", ""), ("cofanie/_bez-profilu.toml", "u"), ("kalendarze/konta.toml", "k"), ("kalendarze/wydarzenia.dat", "w"), ("jezyki/de.toml", "j"), ("pogoda.txt", "stara"), ("weather.txt", "nowa"), ("pasek-przed-ukryciem.txt", "2"), ("notatki.txt", "n")] {
            put(n, t);
        }
        put("profile/praca.toml", &format!("nazwa = \"Praca\"\n\n[uklad]\nwidzety = [\"dysk\"]\n"));
        // any folder without settings is left alone
        rename_files(&d);
        assert!(get("widzety/dysk.toml").is_some() && get("widgets/disk.toml").is_none());
        put("dock.toml", SETTINGS);
        rename_files(&d);
        check(&config::parse(&get("dock.toml").unwrap()).unwrap());
        assert!(get("dock.toml").unwrap().starts_with("# moje\n") && get("dock.toml").unwrap().contains("from the widgets folder"));
        assert!(get("profiles/praca.toml").unwrap().contains("\"disk\""));
        // the sample is English in the file and Polish inside the program; a changed one stays as the user made it
        let disk = get("widgets/disk.toml").unwrap();
        assert!(disk.contains("name = \"Disk C\"") && disk.contains("free on C") && crate::widgets::parse(&disk).unwrap().name == "Dysk C", "{disk}");
        assert_eq!(get("widgets/battery.toml").as_deref(), Some("nazwa = 'Moja'\ntekst = 'b'"));
        // both names taken: nothing is overwritten
        assert!(get("widgets/cpu.toml").unwrap().contains("inny") && get("widgets/procesor.toml").unwrap().contains("stary") && get("widgets/moj.toml").is_some());
        assert_eq!((get("weather.txt").as_deref(), get("pogoda.txt").as_deref()), (Some("nowa"), Some("stara")));
        for (n, t) in [("layouts/_no-profile.toml", ""), ("undo/_no-profile.toml", "u"), ("calendars/accounts.toml", "k"), ("calendars/events.dat", "w"), ("languages/de.toml", "j"), ("taskbar-state.txt", "2"), ("notatki.txt", "n")] {
            assert_eq!(get(n).as_deref(), Some(t), "{n}");
        }
        assert!(OLD_FILES.iter().filter(|n| n.0 != "pogoda.txt").all(|n| !d.join(n.0).exists()));
        // the second start changes nothing
        let before = get("dock.toml");
        rename_files(&d);
        assert_eq!(get("dock.toml"), before);
        // a folder that already exists under the new name gets the missing files
        put("jezyki/fr.toml", "f");
        put("jezyki/de.toml", "inny");
        rename_files(&d);
        assert_eq!((get("languages/fr.toml").as_deref(), get("languages/de.toml").as_deref(), get("jezyki/de.toml").as_deref()), (Some("f"), Some("j"), Some("inny")));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn old_backups_get_english_names() {
        let f = |n: &str, t: &str| (n.to_string(), t.to_string());
        let b = backup(BTreeMap::from([f("dock.toml", SETTINGS), f("widzety/dysk.toml", "d"), f("widzety/bateria.toml", "b"), f("uklady/_bez-profilu.toml", "u"), f("profile/a.toml", "[layout]\nwidgets = ['dysk']"), f("../x.toml", "zly")]));
        check(&config::parse(&b["dock.toml"]).unwrap());
        assert_eq!(b.keys().map(String::as_str).collect::<Vec<_>>(), ["../x.toml", "dock.toml", "layouts/_no-profile.toml", "profiles/a.toml", "widgets/battery.toml", "widgets/disk.toml"]);
        assert!(b["profiles/a.toml"].contains("disk") && backup(b.clone()) == b);
    }
    use crate::config::{self, Config, Desk};
    use crate::widgets::Widget;

    /// Settings where every field has a value other than the default
    fn full() -> Config {
        let mut c = Config {
            language: "pl".into(), profile: "Praca".into(), position: "right".into(), edge: "left".into(), widgets: vec!["dysk".into(), "srodek".into()],
            desktop: vec![Desk { widget: "@calendar".into(), x: 1, y: 2, scale: 1.5 }, Desk { widget: "dysk".into(), x: 3, y: 4, scale: 1.0 }], pinned: vec!["C:\\a.lnk".into()], ..Default::default()
        };
        c.extras.second_monitor_layout = "@clock".into();
        c.extras.games_profile = "srodek".into();
        c.tools.zone_layout = "quarters".into();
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
                assert!(old.is_some() || ["x", "y", "wallpaper_colors"].contains(&name) || name.is_empty(), "brak starej nazwy: {name}");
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
        assert_eq!((w.text.as_str(), w.caption.as_str(), w.bar.as_str()), ("{disk_free} {days_until:12-24} {cpu} {moje} {", "{battery}%", "disk"));
        assert_eq!(w.clone().checked().unwrap(), w);
        let text = toml::to_string(&w).unwrap();
        assert!(["name", "icon", "text", "caption", "bar", "link"].iter().all(|k| text.contains(&format!("{k} = "))), "{text}");
    }
}

//! Szablony wyglądu: kolory, rozmiary, elementy i użyte widżety w jednym pliku .toml, który można komuś wysłać.
//! Przypięte programy nie trafiają do pliku (ścieżki zdradzają nazwę użytkownika) ani nie są z niego czytane.
use crate::config::{self, Config};
use crate::widgets::{self, Widget};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    #[serde(rename = "name", alias = "nazwa")]
    pub nazwa: String,
    #[serde(rename = "look", alias = "wyglad")]
    pub wyglad: Config,
    #[serde(default)]
    #[serde(rename = "widget", alias = "widzet")]
    pub widzet: Vec<Widget>,
}

/// Jeden plik może zawierać wiele szablonów
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(rename = "theme", alias = "szablon")]
    szablon: Vec<Theme>,
}

fn dir() -> PathBuf {
    widgets::folder("szablony")
}

fn capture(name: &str, c: &Config, all: &[(String, Widget)]) -> Theme {
    let widzet = c.widzety.iter().filter_map(|id| all.iter().find(|(i, _)| i == id).map(|(_, w)| w.clone())).collect();
    Theme { nazwa: name.into(), wyglad: Config { przypiete: vec![], widzety: vec![], pulpit: vec![], dodatki: Default::default(), narzedzia: Default::default(), jezyk: Config::default().jezyk, profil: String::new(), ..c.clone() }, widzet }
}

fn write(themes: &[Theme]) -> Result<String, String> {
    let body = toml::to_string(&File { szablon: themes.to_vec() }).map_err(|e| e.to_string())?;
    Ok(format!("# Docko theme. In Docko: Settings > Themes > Import from file\n\n{body}"))
}

/// Nie ufa plikowi: przycina wartości, odrzuca programy i niebezpieczne odnośniki.
fn read(text: &str) -> Result<Vec<Theme>, String> {
    let f: File = toml::from_str(text).map_err(|_| "To nie jest plik z szablonem docka".to_string())?;
    if f.szablon.is_empty() || f.szablon.len() > 200 {
        return Err("Plik nie zawiera szablonów".into());
    }
    f.szablon
        .into_iter()
        .map(|t| {
            let nazwa: String = t.nazwa.chars().filter(|c| !c.is_control()).take(40).collect::<String>().trim().into();
            let widzet = t.widzet.into_iter().take(20).map(Widget::checked).collect::<Result<_, _>>()?;
            let wyglad = Config { przypiete: vec![], widzety: vec![], pulpit: vec![], dodatki: Default::default(), narzedzia: Default::default(), jezyk: Config::default().jezyk, profil: String::new(), ..config::limit(t.wyglad) };
            Ok(Theme { nazwa: if nazwa.is_empty() { crate::lang::tr("Bez nazwy").into() } else { nazwa }, wyglad, widzet })
        })
        .collect()
}

fn read_file(p: &Path) -> Result<Vec<Theme>, String> {
    if std::fs::metadata(p).map_err(|e| e.to_string())?.len() > 1 << 20 {
        return Err("Plik jest za duży na szablon".into());
    }
    read(&std::fs::read_to_string(p).map_err(|_| "Nie udało się odczytać pliku".to_string())?)
}

pub fn list() -> Vec<(PathBuf, Theme)> {
    let mut v: Vec<_> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .filter_map(|p| read_file(&p).ok()?.into_iter().next().map(|t| (p, t)))
        .collect();
    v.sort_by_key(|(_, t)| t.nazwa.to_lowercase());
    v
}

fn store(mut t: Theme) -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let names: Vec<String> = list().into_iter().map(|(_, t)| t.nazwa).collect();
    if names.contains(&t.nazwa) {
        t.nazwa = (2..).map(|i| format!("{} {i}", t.nazwa)).find(|n| !names.contains(n)).unwrap();
    }
    let path = dir().join(format!("{}.toml", widgets::free(&dir(), &t.nazwa)));
    std::fs::write(path, write(&[t])?).map_err(|e| e.to_string())
}

pub fn save(name: &str, c: &Config) -> Result<(), String> {
    let name: String = name.trim().chars().take(40).collect();
    if name.is_empty() {
        return Err("Wpisz nazwę szablonu".into());
    }
    store(capture(&name, c, &widgets::all()))
}

pub fn export(path: &Path, themes: &[Theme]) -> Result<(), String> {
    std::fs::write(path, write(themes)?).map_err(|e| format!("Nie udało się zapisać: {e}"))
}

/// Dodaje szablony z pliku do listy; sam wygląd docka się nie zmienia.
pub fn import(path: &Path) -> Result<usize, String> {
    let v = read_file(path)?;
    let n = v.len();
    v.into_iter().try_for_each(store)?;
    Ok(n)
}

/// Wygląd z szablonu, a programy, pulpit i chowanie paska Windows zostają użytkownika.
pub fn apply(t: &Theme, c: &Config) -> Result<Config, String> {
    let widzety = t.widzet.iter().map(widgets::adopt).collect::<Result<_, _>>()?;
    Ok(Config { przypiete: c.przypiete.clone(), chowaj_pasek: c.chowaj_pasek, chowaj_dock: c.chowaj_dock, pulpit: c.pulpit.clone(), dodatki: c.dodatki.clone(), narzedzia: c.narzedzia.clone(), jezyk: c.jezyk.clone(), profil: c.profil.clone(), widzety, ..t.wyglad.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_and_read_back() {
        let w = Widget { nazwa: "X".into(), tekst: "{cpu}".into(), ..Default::default() };
        let c = Config { powiekszenie: 1.4, tlo: "#123456".into(), przypiete: vec!["C:\\Users\\ktos\\a.lnk".into()], widzety: vec!["x".into(), "brak".into()], ..Default::default() };
        let t = capture("Mój", &c, &[("x".into(), w.clone())]);
        let text = write(&[t.clone(), Theme { nazwa: "Drugi".into(), ..t.clone() }]).unwrap();
        assert!(!text.contains("Users") && text.contains("magnification = 1.4\n"), "{text}");
        let back = read(&text).unwrap();
        assert_eq!((back.len(), &back[0]), (2, &t));
        assert_eq!(back[0].widzet, [w]);
    }

    #[test]
    fn foreign_files_are_not_trusted() {
        let t = |look: &str, w: &str| read(&format!("[[szablon]]\nnazwa = 'a'\n[szablon.wyglad]\n{look}\n{w}"));
        let got = t("wielkosc_ikon = 99999.0\nod_dolu = -9999\nprzypiete = ['C:\\zly.exe']\nwidzety = ['../x']", "").unwrap();
        assert!(got[0].wyglad.przypiete.is_empty() && got[0].wyglad.widzety.is_empty());
        assert_eq!((got[0].wyglad.wielkosc_ikon, got[0].wyglad.od_dolu), (128.0, 0));
        assert!(t("", "[[szablon.widzet]]\nnazwa='z'\ntekst='z'\nklik='C:\\zly.exe'").is_err());
        assert!(t("", "[[szablon.widzet]]\nnazwa='z'\ntekst='z'\npolecenie='x'").is_err());
        assert!(read("cokolwiek").is_err() && read("szablon = []").is_err());
    }
}

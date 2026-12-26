//! Profile: osobne układy docka, np. do pracy i do gier. Każdy ma swój wygląd, programy i widżety;
//! język, dodatki, narzędzia i kalendarze są wspólne. Pliki zostają na tym komputerze.
use crate::config::{self, Config};
use crate::widgets;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(rename = "name", alias = "nazwa")]
    nazwa: String,
    #[serde(rename = "layout", alias = "uklad")]
    uklad: Config,
}

fn dir() -> PathBuf {
    widgets::folder("profile")
}

fn read(p: &Path) -> Option<File> {
    toml::from_str::<File>(&std::fs::read_to_string(p).ok()?).ok().map(|f| File { uklad: config::limit(f.uklad), ..f })
}

/// (plik, nazwa) według nazw
fn files(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut v: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "toml")).filter_map(|p| read(&p).map(|f| (p, f.nazwa))).collect();
    v.sort_by_key(|f| f.1.to_lowercase());
    v
}

pub fn list() -> Vec<String> {
    files(&dir()).into_iter().map(|f| f.1).collect()
}

fn store(dir: &Path, name: &str, c: &Config) -> Result<(), String> {
    let err = |e: std::io::Error| format!("Nie udało się zapisać: {e}");
    std::fs::create_dir_all(dir).map_err(err)?;
    let path = files(dir).into_iter().find(|f| f.1 == name).map_or_else(|| dir.join(format!("{}.toml", widgets::free(dir, name))), |f| f.0);
    let own = Config { jezyk: Config::default().jezyk, dodatki: Default::default(), narzedzia: Default::default(), profil: String::new(), ..c.clone() };
    let text = toml::to_string(&File { nazwa: name.into(), uklad: own }).map_err(|e| e.to_string())?;
    // zapis obok i podmiana, żeby przerwany nie zniszczył profilu
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &path)).map_err(err)
}

fn load(dir: &Path, name: &str, c: &Config) -> Result<Config, String> {
    let f = files(dir).into_iter().find(|f| f.1 == name).and_then(|f| read(&f.0)).ok_or_else(|| format!("Nie ma profilu „{name}”"))?;
    Ok(Config { jezyk: c.jezyk.clone(), dodatki: c.dodatki.clone(), narzedzia: c.narzedzia.clone(), profil: name.into(), ..f.uklad })
}

/// Układ profilu bez przełączania
pub fn peek(name: &str, c: &Config) -> Option<Config> {
    load(&dir(), name, c).ok()
}

fn create_in(dir: &Path, name: &str, c: &Config) -> Result<Config, String> {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(30).collect();
    if name.is_empty() {
        return Err("Wpisz nazwę profilu".into());
    }
    if files(dir).iter().any(|f| f.1.to_lowercase() == name.to_lowercase()) {
        return Err(format!("Profil „{name}” już istnieje"));
    }
    // dotychczasowy profil zachowuje to, co w nim ostatnio zmieniono
    if !c.profil.is_empty() {
        store(dir, &c.profil, c)?;
    }
    store(dir, &name, c)?;
    Ok(Config { profil: name, ..c.clone() })
}

/// Nowy profil z obecnego układu; od razu staje się bieżącym
pub fn create(name: &str, c: &Config) -> Result<Config, String> {
    create_in(&dir(), name, c)
}

fn switch_in(dir: &Path, name: &str, c: &Config) -> Result<Config, String> {
    let new = load(dir, name, c)?;
    if c.profil == name {
        return Ok(c.clone());
    }
    if !c.profil.is_empty() {
        store(dir, &c.profil, c)?;
    }
    Ok(new)
}

/// Zapisuje bieżący profil i zwraca ustawienia z wybranego
pub fn switch(name: &str, c: &Config) -> Result<Config, String> {
    switch_in(&dir(), name, c)
}

pub fn remove(name: &str) {
    crate::places::forget(name);
    if let Some(f) = files(&dir()).into_iter().find(|f| f.1 == name) {
        let _ = std::fs::remove_file(f.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polish_profile_still_loads() {
        let f: File = toml::from_str("nazwa = 'Praca'\n[uklad]\nkrawedz = 'prawa'\nprzypiete = ['C:\\a.lnk']\n[[uklad.pulpit]]\nwidzet = '@zegar'\nx = 1\ny = 2\nskala = 1.0").unwrap();
        assert_eq!((f.nazwa.as_str(), f.uklad.krawedz.as_str(), f.uklad.pulpit[0].widzet.as_str(), f.uklad.przypiete.len()), ("Praca", "right", "@clock", 1));
        let t = toml::to_string(&f).unwrap();
        assert!(t.contains("name = \"Praca\"") && t.contains("[layout]") && t.contains("edge = \"right\""), "{t}");
    }


    #[test]
    fn each_profile_keeps_its_own_layout() {
        let d = std::env::temp_dir().join(format!("docko-profile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let mut c = Config { jezyk: "pl".into(), przypiete: vec!["C:\\praca.lnk".into()], ..Default::default() };
        c.dodatki.kosz = true;
        let mut work = create_in(&d, " Praca ", &c).unwrap();
        assert_eq!(work.profil, "Praca");
        assert!(create_in(&d, "praca", &work).is_err() && create_in(&d, "  ", &work).is_err());
        // zmiana w profilu, potem drugi profil z innym układem
        work.tlo = "#112233".into();
        let mut games = create_in(&d, "Gry", &work).unwrap();
        games.przypiete = vec!["C:\\gra.lnk".into()];
        games.tlo = "#000000".into();
        games.dodatki.kosz = false;
        let back = switch_in(&d, "Praca", &games).unwrap();
        assert_eq!((back.tlo.as_str(), back.przypiete[0].as_str(), back.profil.as_str(), back.jezyk.as_str()), ("#112233", "C:\\praca.lnk", "Praca", "pl"));
        // dodatki są wspólne
        assert!(!back.dodatki.kosz);
        let again = switch_in(&d, "Gry", &back).unwrap();
        assert_eq!((again.tlo.as_str(), again.przypiete[0].as_str()), ("#000000", "C:\\gra.lnk"));
        assert!(switch_in(&d, "Brak", &back).is_err());
        assert_eq!(files(&d).into_iter().map(|f| f.1).collect::<Vec<_>>(), ["Gry", "Praca"]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}

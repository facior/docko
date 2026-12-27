//! Profiles: separate dock layouts, e.g. for work and for games. Each has its own look, apps and widgets;
//! the language, extras, tools and calendars are shared. The files stay on this computer.
use crate::config::{self, Config};
use crate::widgets;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(alias = "nazwa")]
    name: String,
    #[serde(alias = "uklad")]
    layout: Config,
}

fn dir() -> PathBuf {
    widgets::folder("profiles")
}

fn read(p: &Path) -> Option<File> {
    toml::from_str::<File>(&std::fs::read_to_string(p).ok()?).ok().map(|f| File { layout: config::limit(f.layout), ..f })
}

pub fn valid(text: &str) -> bool {
    toml::from_str::<File>(text).is_ok()
}

/// (file, name) sorted by name
fn files(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut v: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "toml")).filter_map(|p| read(&p).map(|f| (p, f.name))).collect();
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
    let own = Config { language: Config::default().language, extras: Default::default(), tools: Default::default(), profile: String::new(), ..c.clone() };
    let text = toml::to_string(&File { name: name.into(), layout: own }).map_err(|e| e.to_string())?;
    // written next to it and swapped, so that an interrupted write doesn't destroy the profile
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &path)).map_err(err)
}

fn load(dir: &Path, name: &str, c: &Config) -> Result<Config, String> {
    let f = files(dir).into_iter().find(|f| f.1 == name).and_then(|f| read(&f.0)).ok_or_else(|| format!("Nie ma profilu „{name}”"))?;
    Ok(Config { language: c.language.clone(), extras: c.extras.clone(), tools: c.tools.clone(), profile: name.into(), ..f.layout })
}

/// A profile's layout without switching to it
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
    // the current profile keeps whatever was changed in it last
    if !c.profile.is_empty() {
        store(dir, &c.profile, c)?;
    }
    store(dir, &name, c)?;
    Ok(Config { profile: name, ..c.clone() })
}

/// A new profile from the current layout; it becomes the current one at once
pub fn create(name: &str, c: &Config) -> Result<Config, String> {
    create_in(&dir(), name, c)
}

/// A new profile that doesn't become the current one; returns its name
pub fn add(name: &str, c: &Config) -> Result<String, String> {
    let names = list();
    let name = (1..).map(|i| if i == 1 { name.to_string() } else { format!("{name} {i}") }).find(|n| !names.contains(n)).unwrap();
    store(&dir(), &name, c).map(|_| name)
}

fn switch_in(dir: &Path, name: &str, c: &Config) -> Result<Config, String> {
    let new = load(dir, name, c)?;
    if c.profile == name {
        return Ok(c.clone());
    }
    if !c.profile.is_empty() {
        store(dir, &c.profile, c)?;
    }
    Ok(new)
}

/// Saves the current profile and returns the settings from the chosen one
pub fn switch(name: &str, c: &Config) -> Result<Config, String> {
    switch_in(&dir(), name, c)
}

pub fn remove(name: &str) {
    crate::places::forget(name);
    crate::themes::forget(name);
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
        assert_eq!((f.name.as_str(), f.layout.edge.as_str(), f.layout.desktop[0].widget.as_str(), f.layout.pinned.len()), ("Praca", "right", "@clock", 1));
        let t = toml::to_string(&f).unwrap();
        assert!(t.contains("name = \"Praca\"") && t.contains("[layout]") && t.contains("edge = \"right\""), "{t}");
    }


    #[test]
    fn each_profile_keeps_its_own_layout() {
        let d = std::env::temp_dir().join(format!("docko-profile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let mut c = Config { language: "pl".into(), pinned: vec!["C:\\praca.lnk".into()], ..Default::default() };
        c.extras.recycle_bin = true;
        let mut work = create_in(&d, " Praca ", &c).unwrap();
        assert_eq!(work.profile, "Praca");
        assert!(create_in(&d, "praca", &work).is_err() && create_in(&d, "  ", &work).is_err());
        // a change in the profile, then a second profile with a different layout
        work.background = "#112233".into();
        let mut games = create_in(&d, "Gry", &work).unwrap();
        games.pinned = vec!["C:\\gra.lnk".into()];
        games.background = "#000000".into();
        games.extras.recycle_bin = false;
        let back = switch_in(&d, "Praca", &games).unwrap();
        assert_eq!((back.background.as_str(), back.pinned[0].as_str(), back.profile.as_str(), back.language.as_str()), ("#112233", "C:\\praca.lnk", "Praca", "pl"));
        // extras are shared
        assert!(!back.extras.recycle_bin);
        let again = switch_in(&d, "Gry", &back).unwrap();
        assert_eq!((again.background.as_str(), again.pinned[0].as_str()), ("#000000", "C:\\gra.lnk"));
        assert!(switch_in(&d, "Brak", &back).is_err());
        assert_eq!(files(&d).into_iter().map(|f| f.1).collect::<Vec<_>>(), ["Gry", "Praca"]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}

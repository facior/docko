//! Lista zmian z pliku zmiany.toml, wbudowana w program. Czytana dopiero przy pokazywaniu.
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Version {
    pub numer: String,
    pub data: String,
    pl: Vec<String>,
    en: Vec<String>,
}

impl Version {
    pub fn notes(&self) -> &[String] {
        if crate::lang::polish() { &self.pl } else { &self.en }
    }
}

pub fn all() -> Vec<Version> {
    #[derive(Deserialize)]
    struct File {
        wersja: Vec<Version>,
    }
    toml::from_str::<File>(include_str!("../zmiany.toml")).map(|f| f.wersja).unwrap_or_default()
}

/// Wiersze karty: nagłówek wersji albo punkt pod nim
pub fn rows() -> Vec<(bool, String)> {
    all().iter().flat_map(|v| std::iter::once((true, format!("{}  •  {}", v.numer, v.data))).chain(v.notes().iter().map(|n| (false, n.clone())))).collect()
}

/// Po aktualizacji obok programu zostaje poprzednia wersja. Usuwa ją i odpowiada, czy była, więc lista zmian
/// otwiera się raz. Dopóki kończy się proces aktualizacji, plik jest zajęty i trzeba spróbować później.
pub fn updated() -> bool {
    std::env::current_exe().is_ok_and(|e| std::fs::remove_file(e.with_file_name("docko-poprzednie.exe")).is_ok())
}

#[cfg(test)]
mod tests {
    #[test]
    fn notes_for_this_version() {
        let v = super::all();
        assert_eq!(v[0].numer, env!("CARGO_PKG_VERSION"), "dopisz wersję w zmiany.toml");
        assert!(v.iter().all(|v| v.pl.len() == v.en.len() && !v.pl.is_empty()));
    }
}

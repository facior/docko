//! Patch notes from zmiany.toml, built into the program. Read only when they are shown.
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Version {
    pub number: String,
    pub date: String,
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
        version: Vec<Version>,
    }
    toml::from_str::<File>(include_str!("../zmiany.toml")).map(|f| f.version).unwrap_or_default()
}

/// Rows of the tab: a version header or a point below it
pub fn rows() -> Vec<(bool, String)> {
    all().iter().flat_map(|v| std::iter::once((true, format!("{}  •  {}", v.number, v.date))).chain(v.notes().iter().map(|n| (false, n.clone())))).collect()
}

/// left by an update, so that the patch notes open once
pub const UPDATED: &str = "updated.txt";

/// Was the program just updated. A copy that isn't installed has its previous version next to it instead; while the
/// update process is ending that file is busy and has to be tried again later.
pub fn updated() -> bool {
    std::fs::remove_file(crate::config::home().join(UPDATED)).is_ok() | std::env::current_exe().is_ok_and(|e| crate::setup::OLD.iter().any(|n| std::fs::remove_file(e.with_file_name(format!("{n}.exe"))).is_ok()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn notes_for_this_version() {
        let v = super::all();
        assert_eq!(v[0].number, env!("CARGO_PKG_VERSION"), "dopisz wersję w zmiany.toml");
        assert!(v.iter().all(|v| v.pl.len() == v.en.len() && !v.pl.is_empty()));
    }
}

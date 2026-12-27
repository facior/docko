//! Settings backup in one file: dock.toml, widgets, themes, profiles and window layouts. Without calendars, because
//! their passwords are encrypted for this Windows account and would be useless on another computer.
use crate::config::{self, Config};
use crate::{places, profiles, themes, widgets};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const FOLDERS: [&str; 5] = ["widgets", "themes", "profiles", "layouts", "languages"];
const HOME: &str = "%USERPROFILE%";
/// Settings from before a backup was restored
pub const BEFORE: &str = "backup-before-restore.toml";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    docko: String,
    files: BTreeMap<String, String>,
}

fn root() -> PathBuf {
    widgets::folder("")
}

/// The user folder as a placeholder, so shortcuts also work on a computer with a different account name
fn portable(text: &str, home: &str) -> String {
    text.replace(&format!("{}\\\\", home.replace('\\', "\\\\")), &format!("{HOME}\\\\")).replace(&format!("{home}\\"), &format!("{HOME}\\"))
}

fn local(text: &str, home: &str) -> String {
    text.replace(&format!("{HOME}\\\\"), &format!("{}\\\\", home.replace('\\', "\\\\"))).replace(&format!("{HOME}\\"), &format!("{home}\\"))
}

fn home() -> String {
    std::env::var("USERPROFILE").unwrap_or_else(|_| HOME.into())
}

/// A file that Docko itself writes, with valid content. Nothing else goes into a backup or comes out of it.
fn valid(name: &str, text: &str) -> bool {
    if name == "dock.toml" {
        return config::parse(text).is_ok();
    }
    let Some((folder, file)) = name.split_once('/') else { return false };
    let Some(id) = file.strip_suffix(".toml") else { return false };
    (id == widgets::slug(id) || (folder == "layouts" && id == widgets::NO_PROFILE))
        && match folder {
            "widgets" => widgets::parse(text).is_some(),
            "themes" => themes::read(text).is_ok(),
            "profiles" => profiles::valid(text),
            "layouts" => places::valid(text),
            "languages" => crate::lang::valid(text),
            _ => false,
        }
}

fn names(root: &Path) -> Vec<String> {
    FOLDERS.iter().flat_map(|d| std::fs::read_dir(root.join(d)).into_iter().flatten().flatten().filter_map(move |e| e.file_name().to_str().filter(|n| n.ends_with(".toml")).map(|n| format!("{d}/{n}")))).collect()
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| format!("Nie udało się zapisać: {e}"))
}

fn save_from(root: &Path, to: &Path, home: &str) -> Result<usize, String> {
    let read = |n: &str| std::fs::read_to_string(root.join(n)).ok().filter(|t| valid(n, t)).map(|t| portable(&t, home));
    let mut files = BTreeMap::from([("dock.toml".to_string(), read("dock.toml").ok_or("Najpierw popraw błąd w pliku ustawień")?)]);
    files.extend(names(root).into_iter().filter_map(|n| read(&n).map(|t| (n, t))));
    let n = files.len();
    let body = toml::to_string(&File { docko: crate::update::NOW.into(), files }).map_err(|e| e.to_string())?;
    write(to, &format!("# Docko backup. In Docko: Settings > Settings > Restore\n# It lists your apps and window layouts, so keep it to yourself.\n\n{body}"))?;
    Ok(n)
}

pub fn save(to: &Path) -> Result<usize, String> {
    save_from(&root(), to, &home())
}

/// First checks the whole backup, then saves the current state next to it, and only then changes anything
fn restore_to(root: &Path, from: &Path, home: &str) -> Result<Config, String> {
    if std::fs::metadata(from).map_err(|e| e.to_string())?.len() > 10 << 20 {
        return Err("Plik jest za duży na kopię ustawień".into());
    }
    let bad = || "To nie jest kopia ustawień Docko albo plik jest uszkodzony. Nic nie zmieniono".to_string();
    let f: File = toml::from_str(&std::fs::read_to_string(from).map_err(|_| bad())?).map_err(|_| bad())?;
    let files: BTreeMap<String, String> = crate::names::backup(f.files).into_iter().map(|(n, t)| (n, local(&t, home))).collect();
    if !files.iter().all(|(n, t)| valid(n, t)) {
        return Err(bad());
    }
    let c = files.get("dock.toml").and_then(|t| config::parse(t).ok()).ok_or_else(bad)?;
    // damaged current settings can't be kept as a backup, so they stay next to it unchanged
    if save_from(root, &root.join(BEFORE), home).is_err() {
        let _ = std::fs::copy(root.join("dock.toml"), root.join("dock-damaged.toml"));
    }
    for d in FOLDERS {
        std::fs::create_dir_all(root.join(d)).map_err(|e| format!("Nie udało się zapisać: {e}"))?;
    }
    // dock.toml goes last, because changing it refreshes the dock
    for (n, t) in files.iter().filter(|(n, _)| *n != "dock.toml") {
        write(&root.join(n), t)?;
    }
    // whatever is not in the backup is removed; damaged files stay, because they didn't get into the safety copy
    for n in names(root).iter().filter(|n| !files.contains_key(*n)) {
        if std::fs::read_to_string(root.join(n)).is_ok_and(|t| valid(n, &t)) {
            let _ = std::fs::remove_file(root.join(n));
        }
    }
    write(&root.join("dock.toml"), &files["dock.toml"])?;
    Ok(c)
}

pub fn restore(from: &Path) -> Result<Config, String> {
    restore_to(&root(), from, &home())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_to_another_computer_and_back() {
        let base = std::env::temp_dir().join(format!("docko-kopia-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (a, b, copy) = (base.join("a"), base.join("b"), base.join("kopia.toml"));
        let put = |r: &Path, n: &str, t: &str| {
            std::fs::create_dir_all(r.join(n).parent().unwrap()).unwrap();
            std::fs::write(r.join(n), t).unwrap();
        };
        put(&a, "dock.toml", "# mój\nicon_size = 50.0\npinned = ['C:\\Users\\anna\\a.lnk', \"C:\\\\Users\\\\anna\\\\b.lnk\", 'C:\\Users\\annamaria\\c.lnk']\n");
        put(&a, "widgets/cpu.toml", "name = 'CPU'\ntext = '{cpu}'");
        put(&a, "widgets/zepsuty.toml", "nic");
        put(&a, "layouts/_no-profile.toml", "[[window]]\nprogram = 'a.exe'\nmonitor = 0\narea = [0.0, 0.0, 1.0, 1.0]\nmaximized = true");
        put(&a, "calendars/accounts.toml", "tajne = 1");
        assert_eq!(save_from(&a, &copy, "C:\\Users\\anna").unwrap(), 3);
        let text = std::fs::read_to_string(&copy).unwrap();
        assert!(!text.contains("tajne") && !text.contains("anna\\") && text.contains("annamaria"), "{text}");

        put(&b, "dock.toml", "icon_size = 20.0");
        put(&b, "widgets/moj.toml", "name = 'Mój'\ntext = 'x'");
        put(&b, "widgets/uszkodzony.toml", "nic");
        let c = restore_to(&b, &copy, "D:\\Jan").unwrap();
        assert_eq!((c.icon_size, c.pinned), (50.0, vec!["D:\\Jan\\a.lnk".to_string(), "D:\\Jan\\b.lnk".into(), "C:\\Users\\annamaria\\c.lnk".into()]));
        assert!(b.join("widgets/cpu.toml").exists() && !b.join("widgets/moj.toml").exists() && b.join("widgets/uszkodzony.toml").exists());
        assert!(std::fs::read_to_string(b.join("dock.toml")).unwrap().starts_with("# mój"));
        // the state from before the restore comes back in full
        let before = base.join("przed.toml");
        std::fs::copy(b.join(BEFORE), &before).unwrap();
        assert_eq!(restore_to(&b, &before, "D:\\Jan").unwrap().icon_size, 20.0);
        assert!(b.join("widgets/moj.toml").exists() && !b.join("widgets/cpu.toml").exists());

        // a foreign or damaged file changes nothing
        let now = std::fs::read_to_string(b.join("dock.toml")).unwrap();
        for bad in ["", "x = 1", "docko = '1'\n[files]", "docko = '1'\n[files]\n'dock.toml' = 'zly klucz'", "docko = '1'\n[files]\n'dock.toml' = ''\n'../x.toml' = ''", "docko = '1'\n[files]\n'dock.toml' = ''\n'widzety/../../x.toml' = \"name='a'\\ntext='b'\"", "docko = '1'\n[files]\n'dock.toml' = ''\n'docko.exe' = 'x'", "docko = '1'\n[files]\n'dock.toml' = ''\n'widzety/a.toml' = \"name='a'\\ntext='b'\\nlink='C:/zly.exe'\""] {
            std::fs::write(&copy, bad).unwrap();
            assert!(restore_to(&b, &copy, "D:\\Jan").is_err(), "{bad}");
        }
        assert_eq!(std::fs::read_to_string(b.join("dock.toml")).unwrap(), now);
        assert!(!base.join("x.toml").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}

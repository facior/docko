//! Themes: colors, sizes, elements and the widgets in use in one .toml file that can be sent to someone.
//! Pinned apps never go into the file (paths reveal the user name) and are never read from it.
use crate::config::{self, Config};
use crate::widgets::{self, Widget};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    #[serde(alias = "nazwa")]
    pub name: String,
    #[serde(alias = "wyglad")]
    pub look: Config,
    #[serde(default)]
    #[serde(alias = "widzet")]
    pub widget: Vec<Widget>,
}

/// One file can contain many themes
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(alias = "szablon")]
    theme: Vec<Theme>,
}

fn dir() -> PathBuf {
    widgets::folder("themes")
}

fn capture(name: &str, c: &Config, all: &[(String, Widget)]) -> Theme {
    let widget = c.widgets.iter().filter_map(|id| all.iter().find(|(i, _)| i == id).map(|(_, w)| w.clone())).collect();
    Theme { name: name.into(), look: shared(c.clone()), widget }
}

/// Only the look: without apps, buttons, icons and pictures from the disk
fn shared(c: Config) -> Config {
    Config { pinned: vec![], widgets: vec![], desktop: vec![], icons: vec![], background_image: String::new(), extras: Default::default(), tools: Default::default(), language: Config::default().language, profile: String::new(), ..c }
}

fn write(themes: &[Theme]) -> Result<String, String> {
    let body = toml::to_string(&File { theme: themes.to_vec() }).map_err(|e| e.to_string())?;
    Ok(format!("# Docko theme. In Docko: Settings > Themes > Import from file\n\n{body}"))
}

/// Invisible characters that can reverse or hide part of a name
fn hidden(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

/// Doesn't trust the file: limits values, rejects programs and unsafe links.
pub fn read(text: &str) -> Result<Vec<Theme>, String> {
    let f: File = toml::from_str(text).map_err(|_| "To nie jest plik z szablonem docka".to_string())?;
    if f.theme.is_empty() || f.theme.len() > 200 {
        return Err("Plik nie zawiera szablonów".into());
    }
    f.theme
        .into_iter()
        .map(|t| {
            let name: String = t.name.chars().filter(|c| !c.is_control() && !hidden(*c)).take(40).collect::<String>().trim().into();
            let widget = t.widget.into_iter().take(20).map(Widget::checked).collect::<Result<_, _>>()?;
            let look = shared(config::limit(t.look));
            Ok(Theme { name: if name.is_empty() { crate::lang::tr("Bez nazwy").into() } else { name }, look, widget })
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
    v.sort_by_key(|(_, t)| t.name.to_lowercase());
    v
}

fn store(mut t: Theme) -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let names: Vec<String> = list().into_iter().map(|(_, t)| t.name).collect();
    if names.contains(&t.name) {
        t.name = (2..).map(|i| format!("{} {i}", t.name)).find(|n| !names.contains(n)).unwrap();
    }
    let path = dir().join(format!("{}.toml", widgets::free(&dir(), &t.name)));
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

/// Adds themes from a file to the list; the dock's look doesn't change yet.
pub fn import(path: &Path) -> Result<usize, String> {
    let v = read_file(path)?;
    let n = v.len();
    v.into_iter().try_for_each(store)?;
    Ok(n)
}

/// The look comes from the theme, while apps, the desktop and hiding the Windows taskbar stay as the user has them.
pub fn apply(t: &Theme, c: &Config) -> Result<Config, String> {
    let widgets = t.widget.iter().map(widgets::adopt).collect::<Result<_, _>>()?;
    // a picture would cover the colors of the style
    Ok(Config { pinned: c.pinned.clone(), icons: c.icons.clone(), background_image: String::new(), hide_taskbar: c.hide_taskbar, auto_hide: c.auto_hide, desktop: c.desktop.clone(), extras: c.extras.clone(), tools: c.tools.clone(), language: c.language.clone(), profile: c.profile.clone(), widgets, ..t.look.clone() })
}

/// This many style changes can be undone
const STEPS: usize = 20;

fn history(profile: &str) -> PathBuf {
    widgets::per_profile("undo", profile)
}

fn same(a: &Theme, b: &Theme) -> bool {
    if a.look.background_image != b.look.background_image {
        return false;
    }
    let look = |t: &Theme| Config { hide_taskbar: true, auto_hide: true, ..t.look.clone() };
    look(a) == look(b) && a.widget == b.widget
}

/// Remembers the look from before a style change
pub fn remember(old: &Config, new: &Config) {
    let all = widgets::all();
    let (mut was, mut now) = (capture("-", old, &all), capture("-", new, &all));
    // the history never leaves this computer, so it also remembers the picture
    (was.look.background_image, now.look.background_image) = (old.background_image.clone(), new.background_image.clone());
    if same(&was, &now) {
        return;
    }
    let path = history(&old.profile);
    let mut v = read_history(&path);
    v.push(was);
    v.drain(..v.len().saturating_sub(STEPS));
    let _ = std::fs::create_dir_all(widgets::folder("undo")).and_then(|_| std::fs::write(&path, write(&v).unwrap_or_default()));
}

/// Like `read`, but the pictures stay
fn read_history(path: &Path) -> Vec<Theme> {
    let mut v = read_file(path).unwrap_or_default();
    let full: Option<File> = std::fs::read_to_string(path).ok().and_then(|t| toml::from_str(&t).ok());
    for (t, f) in v.iter_mut().zip(full.into_iter().flat_map(|f| f.theme)) {
        t.look.background_image = f.look.background_image;
    }
    v
}

pub fn can_undo(profile: &str) -> bool {
    history(profile).exists()
}

/// The look from before the last style change; each use goes one step back
pub fn undo(c: &Config) -> Result<Config, String> {
    let path = history(&c.profile);
    let mut v = read_history(&path);
    let last = v.pop();
    if v.is_empty() { let _ = std::fs::remove_file(&path); } else { let _ = std::fs::write(&path, write(&v)?); }
    let last = last.ok_or("Nie ma już czego cofnąć")?;
    Ok(Config { background_image: last.look.background_image.clone(), ..apply(&last, c)? })
}

pub fn forget(profile: &str) {
    let _ = std::fs::remove_file(history(profile));
}

/// Adds a downloaded style to the "My themes" list
pub fn keep(t: &Theme) -> Result<(), String> {
    store(t.clone())
}

/// Content for publishing: only the look and widgets without website links. A simple format that the website reads too.
fn public(t: &Theme) -> Result<String, String> {
    let quote = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
    let lines = |v: toml::Value| -> String {
        let skip = ["language", "profile", "hide_taskbar", "auto_hide", "widgets", "desktop", "pinned", "extras", "tools", "icons", "background_image", "style"];
        v.as_table().into_iter().flatten().filter(|(k, v)| !skip.contains(&k.as_str()) && v.as_str() != Some("")).map(|(k, v)| format!("{k} = {}\n", v.as_str().map(quote).or(v.as_array().map(|a| format!("[{}]", a.iter().filter_map(|v| v.as_str()).map(quote).collect::<Vec<_>>().join(", ")))).unwrap_or_else(|| v.to_string()))).collect()
    };
    let mut out = format!("[[theme]]\nname = {}\n\n[theme.look]\n{}", quote(&t.name), lines(toml::Value::try_from(&t.look).map_err(|e| e.to_string())?));
    if t.look.style != Default::default() {
        out += &format!("\n[theme.look.style]\n{}", lines(toml::Value::try_from(&t.look.style).map_err(|e| e.to_string())?));
    }
    for w in &t.widget {
        let mut w = w.clone();
        crate::gallery::only_settings(&mut w);
        out += &format!("\n[[theme.widget]]\n{}", lines(toml::Value::try_from(&w).map_err(|e| e.to_string())?));
    }
    Ok(out)
}

/// Address of the form on GitHub; Some = the style didn't fit in the address and has to be pasted
pub fn publish(t: &Theme) -> Result<(String, Option<String>), String> {
    use crate::update::{encode, LONGEST, PAGE};
    let text = public(t)?;
    let form = format!("{PAGE}/issues/new?template=style.yml&title={}", encode(&format!("[Style] {}", t.name)));
    let full = format!("{form}&style={}", encode(text.trim_end()));
    Ok(if full.len() > LONGEST { (form, Some(text)) } else { (full, None) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_and_read_back() {
        let w = Widget { name: "X".into(), text: "{cpu}".into(), ..Default::default() };
        let c = Config { magnification: 1.4, background: "#123456".into(), pinned: vec!["C:\\Users\\ktos\\a.lnk".into()], widgets: vec!["x".into(), "brak".into()], ..Default::default() };
        let t = capture("Mój", &c, &[("x".into(), w.clone())]);
        let text = write(&[t.clone(), Theme { name: "Drugi".into(), ..t.clone() }]).unwrap();
        assert!(!text.contains("Users") && text.contains("magnification = 1.4\n"), "{text}");
        let back = read(&text).unwrap();
        assert_eq!((back.len(), &back[0]), (2, &t));
        assert_eq!(back[0].widget, [w]);
    }

    #[test]
    fn published_style_reads_back() {
        let w = Widget { name: "A \"b\" 'c' \\".into(), text: "{cpu}%".into(), link: "https://example.com".into(), ..Default::default() };
        let style = config::Style { font: "Consolas".into(), mark: "dot".into(), blur: true, ..Default::default() };
        let own = vec![config::Own { item: "@button|tajne".into(), run: vec!["C:\\tajne.exe".into()], ..Default::default() }];
        let c = Config { style, icons: own, background_image: "C:\\tajne.png".into(), icon_size: 47.5, background: "#123456".into(), hide_taskbar: false, edge: "left".into(), ..Default::default() };
        let t = Theme { widget: vec![w], ..capture("Żółw & \"x\"", &c, &[]) };
        let text = public(&t).unwrap();
        assert!(text.contains("icon_size = 47.5\n") && text.contains("spacing = 12.0\n") && !text.contains("example.com") && !text.contains("tajne") && text.contains("[theme.look.style]\nblur = true\n") && !text.contains("hide_") && !text.contains("language"), "{text}");
        let back = read(&text).unwrap().remove(0);
        assert!(same(&back, &Theme { widget: vec![Widget { link: String::new(), ..t.widget[0].clone() }], ..t.clone() }));
        let (u, paste) = publish(&t).unwrap();
        assert!(u.starts_with("https://github.com/facior/docko/issues/new?template=style.yml&title=%5BStyle%5D+%C5%BB") && u.len() < 2000 && paste.is_none(), "{} {u}", u.len());
        let (u, paste) = publish(&Theme { widget: vec![t.widget[0].clone(); 20], ..t }).unwrap();
        assert!(!u.contains("&style=") && paste.is_some());
    }

    #[test]
    fn undo_goes_back_step_by_step() {
        let c = Config { profile: format!("test cofania {}", std::process::id()), hide_taskbar: false, pinned: vec!["a".into()], ..Default::default() };
        let b = Config { background: "#111111".into(), background_image: "C:\\b.png".into(), ..c.clone() };
        let a = Config { background: "#222222".into(), wave: true, ..c.clone() };
        remember(&c, &c);
        assert!(!can_undo(&c.profile));
        remember(&c, &b);
        remember(&b, &a);
        let one = undo(&a).unwrap();
        assert_eq!(one, b);
        assert_eq!(undo(&one).unwrap(), c);
        assert!(!can_undo(&c.profile) && undo(&c).is_err());
    }

    #[test]
    fn foreign_files_are_not_trusted() {
        let t = |look: &str, w: &str| read(&format!("[[szablon]]\nnazwa = 'a'\n[szablon.wyglad]\n{look}\n{w}"));
        let got = t("wielkosc_ikon = 99999.0\nod_dolu = -9999\nprzypiete = ['C:\\zly.exe']\nwidzety = ['../x']", "").unwrap();
        assert!(got[0].look.pinned.is_empty() && got[0].look.widgets.is_empty());
        assert_eq!((got[0].look.icon_size, got[0].look.edge_distance), (128.0, 0));
        assert!(t("", "[[szablon.widzet]]\nnazwa='z'\ntekst='z'\nklik='C:\\zly.exe'").is_err());
        assert!(t("", "[[szablon.widzet]]\nnazwa='z'\ntekst='z'\npolecenie='x'").is_err());
        assert!(read("cokolwiek").is_err() && read("szablon = []").is_err());
    }
}

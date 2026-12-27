//! The gallery of styles from the Docko website. A style is a GitHub issue with the `style` label, which a workflow adds after checking the file.
//! A separate short process downloads it, and only when someone opens the gallery. Docko checks every style once more.
use crate::config::Config;
use crate::themes::{self, Theme};
use crate::{fetch, widgets};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;

const SOURCE: &str = match option_env!("DOCKO_GALLERY") {
    Some(a) => a,
    None => "https://api.github.com/repos/facior/docko/issues?labels=style&state=open&per_page=60",
};
/// GitHub allows 60 requests per hour from one address
const FRESH: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Shared {
    pub author: String,
    pub theme: Theme,
}

#[derive(Default, Deserialize, Serialize)]
pub struct Saved {
    /// empty = the last download succeeded
    pub error: String,
    #[serde(default)]
    pub style: Vec<Shared>,
}

fn file() -> PathBuf {
    widgets::folder("gallery.toml")
}

pub fn read() -> Option<Saved> {
    toml::from_str(&std::fs::read_to_string(file()).ok()?).ok()
}

/// The list is fresh and complete, so there is no need to ask GitHub
fn fresh() -> bool {
    let age = std::fs::metadata(file()).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    age.is_some_and(|a| a < FRESH) && read().is_some_and(|s| s.error.is_empty())
}

/// Starts a download; false = not needed or it failed
pub fn start(again: bool, then: impl FnOnce() + Send + 'static) -> bool {
    if !again && fresh() {
        return false;
    }
    let Some(mut p) = std::env::current_exe().ok().and_then(|e| std::process::Command::new(e).arg("--galeria").spawn().ok()) else { return false };
    std::thread::spawn(move || {
        let _ = p.wait();
        then();
    });
    true
}

/// The `--galeria` process
pub fn run() {
    let new = match fetch::get(SOURCE) {
        Ok(t) => match parse(&t) {
            Some(style) => Saved { error: String::new(), style },
            None => failed("GitHub odpowiedział inaczej niż zwykle. Spróbuj później"),
        },
        Err(e) if e == "kod 403" || e == "kod 429" => failed("GitHub ogranicza pobieranie. Spróbuj za godzinę"),
        Err(_) => failed("Nie udało się pobrać galerii. Sprawdź internet"),
    };
    if let Ok(t) = toml::to_string(&new) {
        let tmp = file().with_extension("tmp");
        let _ = std::fs::write(&tmp, t).and_then(|_| std::fs::rename(&tmp, file()));
    }
}

/// The previous list stays
fn failed(error: &str) -> Saved {
    Saved { error: error.into(), style: read().unwrap_or_default().style }
}

fn parse(text: &str) -> Option<Vec<Shared>> {
    #[derive(Deserialize)]
    struct User {
        login: String,
    }
    #[derive(Deserialize)]
    struct Issue {
        body: Option<String>,
        user: Option<User>,
        pull_request: Option<serde::de::IgnoredAny>,
    }
    let v: Vec<Issue> = serde_json::from_str(text).ok()?;
    // a damaged style disappears from the list, the rest stays
    Some(v.into_iter().filter(|i| i.pull_request.is_none()).filter_map(|i| {
        let author: String = i.user.map(|u| u.login).unwrap_or_default().chars().filter(|c| c.is_ascii_alphanumeric() || "-[]".contains(*c)).take(45).collect();
        Some(Shared { author, theme: style(&i.body?)? })
    }).collect())
}

/// A style from an issue: exactly one code block with exactly one theme in it
fn style(body: &str) -> Option<Theme> {
    let body = body.replace("\r\n", "\n");
    let mut lines = body.lines().skip_while(|l| !matches!(l.trim_end(), "```" | "```toml"));
    lines.next()?;
    let text: Vec<&str> = lines.take_while(|l| *l != "```").collect();
    let mut v = themes::read(&text.join("\n")).ok()?;
    if text.len() > 2000 || v.len() != 1 {
        return None;
    }
    let mut t = v.remove(0);
    let hex = |s: &str| s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit());
    let w = &t.look;
    let ok = [&w.background, &w.border, &w.accent, &w.text].iter().all(|c| hex(c)) && ["left", "center", "right"].contains(&w.position.as_str()) && ["bottom", "left", "right"].contains(&w.edge.as_str());
    let d = Config::default();
    (t.look.hide_taskbar, t.look.auto_hide) = (d.hide_taskbar, d.auto_hide);
    t.widget.iter_mut().for_each(only_settings);
    ok.then_some(t)
}

/// Nobody reviews styles before they are published, so a shared widget may only open Windows settings, never a website
pub fn only_settings(w: &mut widgets::Widget) {
    if !w.link.to_lowercase().starts_with("ms-settings:") {
        w.link.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issues_become_styles() {
        let issue = |body: &str| serde_json::json!({ "body": body, "user": { "login": "anna<b>" }, "number": 1 });
        let good = "### Style file\r\n\r\n```toml\r\n[[theme]]\r\nname = 'Za\u{202e}chód'\r\n[theme.look]\r\nbackground = '#102030'\r\nhide_taskbar = false\r\npinned = ['C:\\zly.exe']\r\n[[theme.widget]]\r\nname = 'a'\r\ntext = '{battery}'\r\nlink = 'https://evil.example'\r\n```\r\n";
        let one = good.split("[theme.look]").next().unwrap().to_string();
        let t = serde_json::json!([
            issue(good), issue("cześć"), { "body": null, "user": null }, { "body": good, "user": null, "pull_request": {} },
            issue(&good.replace("#102030", "red")), issue(&format!("{one}[theme.look]\nedge = 'góra'\n```")), issue(&format!("{one}[theme.look]\n[[theme]]\nname='b'\n[theme.look]\n```")),
        ]);
        let v = parse(&t.to_string()).unwrap();
        assert_eq!(v.len(), 1);
        let (s, t) = (&v[0], &v[0].theme);
        assert_eq!((s.author.as_str(), t.name.as_str(), t.look.background.as_str(), t.widget[0].link.as_str()), ("annab", "Zachód", "#102030", ""));
        assert!(t.look.hide_taskbar && t.look.pinned.is_empty());
        assert!(parse("{\"message\":\"x\"}").is_none() && parse("[]").unwrap().is_empty());
        let text = toml::to_string(&Saved { error: String::new(), style: v.clone() }).unwrap();
        assert_eq!(toml::from_str::<Saved>(&text).unwrap().style, v);
    }
}

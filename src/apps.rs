//! Pinned apps, open windows and their icons.
use std::path::Path;
use windows::core::{Interface, BOOL, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{PropertiesSystem::*, *};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    /// an .exe path or "shell:AppsFolder\<id>"; used both to launch the app and to get its icon
    pub app: String,
}

/// An app on the dock: `launch` is what we run, `target` is what we compare with open windows.
#[derive(Clone, Debug)]
pub struct Pin {
    pub name: String,
    pub launch: String,
    pub target: String,
    /// apps in the group; empty = a normal icon
    pub parts: Vec<Pin>,
}

impl Pin {
    pub fn has(&self, app: &str) -> bool {
        same_app(app, &self.target) || self.parts.iter().any(|p| p.has(app))
    }
}

/// A group is one entry in the pinned list: "@grupa|name|app|app". Paths never contain |.
const GROUP: &str = "@grupa|";

/// Other entries of the pinned list: a custom button, a line and a gap; the part after | tells them apart
pub const BUTTON: &str = "@button|";
pub const LINE: &str = "@line|";
pub const SPACE: &str = "@space|";
/// the place of open apps that aren't pinned
pub const OPEN: &str = "@open";

/// The clock, widgets, the recycle bin... They are on the dock because of their own switch; the pinned list may only give them a place.
pub fn builtin(p: &str) -> bool {
    p.starts_with('@') && ![GROUP, BUTTON, LINE, SPACE].iter().any(|s| p.starts_with(s))
}

/// Everything on the dock from the left. `front` and `back` are the built-in elements that are on, in their usual order;
/// those without a place in the pinned list go to the start and to the end.
pub fn order(pinned: &[String], front: &[String], back: &[String]) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for p in pinned {
        if !v.contains(p) && (!builtin(p) || p == OPEN || front.contains(p) || back.contains(p)) {
            v.push(p.clone());
        }
    }
    let new: Vec<String> = front.iter().filter(|p| !v.contains(p)).cloned().collect();
    let n = new.len();
    v.splice(0..0, new);
    if !v.iter().any(|p| p == OPEN) {
        let at = v.iter().rposition(|p| !builtin(p)).map_or(n, |i| i + 1);
        v.insert(at, OPEN.into());
    }
    for p in back {
        if !v.contains(p) {
            v.push(p.clone());
        }
    }
    v
}

/// The pinned list that gives this order. Built-in elements are written only when they left their usual places.
pub fn stored(new: &[String], old: &[String], front: &[String], back: &[String]) -> Vec<String> {
    let short: Vec<String> = new.iter().filter(|p| !builtin(p)).cloned().collect();
    let mut v = if order(&short, front, back) == new { short } else { new.to_vec() };
    // an element that is off now keeps its place for later
    for (i, p) in old.iter().enumerate().filter(|(_, p)| builtin(p) && *p != OPEN && !new.contains(p)) {
        let at = old[..i].iter().rev().find_map(|o| v.iter().position(|n| n == o)).map_or(0, |i| i + 1);
        v.insert(at, p.clone());
    }
    v
}

/// A new entry like "@line|3"
pub fn fresh(kind: &str, list: &[String]) -> String {
    (1..).map(|i| format!("{kind}{i}")).find(|p| !list.contains(p)).unwrap()
}

/// Splits `"C:\\a b.exe" --x` into the program and its arguments
pub fn command(s: &str) -> (String, String) {
    if let Some((p, a)) = s.strip_prefix('"').and_then(|r| r.split_once('"')) {
        return (p.into(), a.trim().into());
    }
    if !Path::new(s).exists() {
        if let Some(i) = s.to_lowercase().find(".exe ") {
            return (s[..i + 4].into(), s[i + 5..].trim().into());
        }
    }
    (s.into(), String::new())
}

/// (name, apps) of a group
pub fn members(p: &str) -> Option<(&str, Vec<&str>)> {
    let mut v = p.strip_prefix(GROUP)?.split('|');
    Some((v.next()?, v.filter(|m| !m.is_empty() && !m.starts_with('@')).collect()))
}

/// Joins apps; groups in the list dissolve into the new one
pub fn group(name: &str, list: &[String]) -> String {
    let name: String = name.chars().filter(|c| !c.is_control() && *c != '|').take(30).collect();
    let mut all: Vec<&str> = vec![];
    for m in list.iter().flat_map(|p| members(p).map_or(vec![p.as_str()], |g| g.1)) {
        if !all.contains(&m) {
            all.push(m);
        }
    }
    format!("{GROUP}{}|{}", name.trim(), all.join("|"))
}

pub fn wide(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}
fn file_name(p: &str) -> String {
    p.rsplit(['\\', '/']).next().unwrap_or(p).to_lowercase()
}
pub fn stem(p: &str) -> String {
    Path::new(p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}
/// The same path or the same file name (apps that update themselves change folders).
pub fn same_app(a: &str, b: &str) -> bool {
    !a.is_empty() && (a.eq_ignore_ascii_case(b) || (!a.starts_with("shell:") && !b.starts_with("shell:") && file_name(a) == file_name(b)))
}

/// Name shown on the dock; for shortcuts and Store apps the shell knows a better one than the file name.
pub fn name(p: &str) -> String {
    if let Some((n, _)) = members(p) {
        return n.into();
    }
    if p.starts_with('@') {
        return crate::lang::tr(match p {
            "@docko" => "Docko",
            "@start" => "Windows",
            OPEN => "Otwarte programy",
            "@layout" => "Układ okien",
            "@timer" => "Minutnik",
            "@bin" => "Kosz",
            "@tray" => "Ikony obok zegara",
            "@clock" => "Zegar",
            "@music" => "Muzyka",
            "@volume" => "Głośność",
            "@event" => "Najbliższe wydarzenie",
            "@weather" => "Pogoda",
            _ if p.starts_with(BUTTON) => "Własny przycisk",
            _ if p.starts_with(LINE) => "Linia",
            _ if p.starts_with(SPACE) => "Odstęp",
            _ => return p.split_once('|').and_then(|p| crate::widgets::load(p.1)).map_or(String::new(), |w| crate::lang::tr(&w.name).into()),
        }).into();
    }
    if !p.starts_with("shell:") && !p.to_lowercase().ends_with(".lnk") {
        return stem(p);
    }
    unsafe {
        let get = || -> windows::core::Result<String> {
            let i: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(p), None)?;
            let s = i.GetDisplayName(SIGDN_NORMALDISPLAY)?;
            let t = s.to_string().unwrap_or_default();
            CoTaskMemFree(Some(s.0 as _));
            Ok(t)
        };
        get().unwrap_or_else(|_| stem(p))
    }
}

/// (target, arguments) of a .lnk shortcut
fn shortcut(p: &str) -> Option<(String, String)> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(p), STGM_READ).ok()?;
        let (mut path, mut args) = ([0u16; 1024], [0u16; 1024]);
        let _ = link.GetPath(&mut path, std::ptr::null_mut(), 0);
        let _ = link.GetArguments(&mut args);
        Some((wide(&path), wide(&args)))
    }
}

pub fn pin(p: &str) -> Pin {
    if let Some((n, m)) = members(p) {
        return Pin { name: n.into(), launch: p.into(), target: String::new(), parts: m.into_iter().map(pin).collect() };
    }
    if p.starts_with('@') {
        return Pin { name: name(p), launch: p.into(), target: String::new(), parts: vec![] };
    }
    if Path::new(p).is_dir() {
        let n = Path::new(p).file_name().map_or(p.to_string(), |n| n.to_string_lossy().into_owned());
        return Pin { name: n, launch: p.into(), target: String::new(), parts: vec![] };
    }
    let mut target = p.to_string();
    if p.to_lowercase().ends_with(".lnk") {
        let (t, args) = shortcut(p).unwrap_or_default();
        target = match args.split_once("--processStart ") {
            // e.g. Discord: Update.exe --processStart Discord.exe
            Some((_, a)) => a.split_whitespace().next().unwrap_or("").trim_matches('"').to_string(),
            None if t.is_empty() && ["file explorer", "eksplorator plików"].contains(&stem(p).to_lowercase().as_str()) => "explorer.exe".into(),
            None => t,
        };
    }
    Pin { name: name(p), launch: p.into(), target, parts: vec![] }
}

/// Apps currently pinned to the Windows taskbar (read only).
pub fn taskbar_pins() -> Vec<String> {
    let dir = Path::new(&std::env::var_os("APPDATA").unwrap_or_default()).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let mut v: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path().to_string_lossy().into_owned()).filter(|p| p.to_lowercase().ends_with(".lnk")).collect();
    v.sort_by_key(|p| p.to_lowercase());
    v
}

unsafe fn window_app_id(h: HWND) -> Option<String> {
    let store: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
    let key = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
    let s = store.GetValue(&key).ok()?.to_string();
    (!s.is_empty()).then_some(s)
}

unsafe fn app_of(h: HWND) -> Option<String> {
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    // our own settings window is not an app on the dock
    if pid == GetCurrentProcessId() {
        return None;
    }
    let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    let path = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok().then(|| wide(&buf));
    let mut id = [0u16; 256];
    let mut n = id.len() as u32;
    let packaged = GetApplicationUserModelId(p, &mut n, Some(PWSTR(id.as_mut_ptr()))).is_ok();
    let _ = CloseHandle(p);
    let path = path?;
    if file_name(&path) == "applicationframehost.exe" {
        return window_app_id(h).map(|i| format!(r"shell:AppsFolder\{i}"));
    }
    Some(if packaged { format!(r"shell:AppsFolder\{}", wide(&id)) } else { path })
}

unsafe extern "system" fn collect(h: HWND, l: LPARAM) -> BOOL {
    (*(l.0 as *mut Vec<HWND>)).push(h);
    true.into()
}

/// Windows that the taskbar would show.
/// Title of a window that a person sees as an app; None for the rest
unsafe fn app_title(h: HWND) -> Option<String> {
    let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
    let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
    let app_window = ex & WS_EX_APPWINDOW.0 != 0;
    if !IsWindowVisible(h).as_bool() || (!app_window && (owned || ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0)) {
        return None;
    }
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
    let mut t = [0u16; 256];
    (cloaked == 0 && GetWindowTextW(h, &mut t) != 0).then(|| wide(&t))
}

/// App windows of other programs, without looking up what they are
pub fn shown() -> Vec<isize> {
    let mut all: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize));
        all.into_iter()
            .filter(|h| {
                let mut pid = 0;
                GetWindowThreadProcessId(*h, Some(&mut pid));
                pid != std::process::id() && app_title(*h).is_some()
            })
            .map(|h| h.0 as isize)
            .collect()
    }
}

pub fn windows(cache: &[Win]) -> Vec<Win> {
    let mut all: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize));
        let mut out: Vec<Win> = all
            .into_iter()
            .filter_map(|h| {
                let title = app_title(h)?;
                let hwnd = h.0 as isize;
                let app = match cache.iter().find(|w| w.hwnd == hwnd) {
                    Some(w) => w.app.clone(),
                    None => app_of(h)?,
                };
                Some(Win { hwnd, title, app })
            })
            .collect();
        // a fixed order that doesn't depend on which window is in front
        out.sort_by_key(|w| w.hwnd);
        out
    }
}

/// Newest files in a folder, without hidden ones
pub fn listing(dir: &str, n: usize) -> Vec<(String, String)> {
    use std::os::windows::fs::MetadataExt;
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok().filter(|m| m.file_attributes() & 6 == 0).map(|m| (m.last_write_time(), e.file_name().to_string_lossy().into_owned(), e.path().to_string_lossy().into_owned())))
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().take(n).map(|(_, n, p)| (n, p)).collect()
}

pub const BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

/// Number of items in the recycle bin across all drives
pub fn bin_count() -> i64 {
    let mut i = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { let _ = SHQueryRecycleBinW(None, &mut i); }
    i.i64NumItems
}

/// An image chosen by the user, or the icon of a program
pub fn picture(source: &str, size: i32) -> Option<(i32, i32, Vec<u8>)> {
    let ext = Path::new(source).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ["png", "jpg", "jpeg", "bmp", "gif"].contains(&ext.as_str()) { crate::draw::picture(source, size, size, false) } else { icon(source, size) }
}

/// Icon as BGRA pixels (premultiplied), `size` on each side.
pub fn icon(source: &str, size: i32) -> Option<(i32, i32, Vec<u8>)> {
    let i = shell_image(source, size, SIIGBF_ICONONLY)?;
    // old apps have no large icon; Windows then puts the small one in a frame, so enlarging the small one looks better
    if size > 48 && framed(&i) { shell_image(source, 48, SIIGBF_ICONONLY) } else { Some(i) }
}

/// Is this a small icon framed by Windows: a thin, half-transparent line along all four edges with nothing behind it
fn framed((w, h, px): &(i32, i32, Vec<u8>)) -> bool {
    let (w, h) = (*w as usize, *h as usize);
    let alpha = |x: usize, y: usize| px[(y * w + x) * 4 + 3];
    let line = |a: u8| (0x18..0x80).contains(&a);
    // at small sizes the icon itself may touch the frame, so one empty spot behind the line is enough
    (w / 4..w * 3 / 4).all(|x| line(alpha(x, 0)) && line(alpha(x, h - 1))) && (h / 4..h * 3 / 4).all(|y| line(alpha(0, y)) && line(alpha(w - 1, y)))
        && (w / 4..w * 3 / 4).any(|x| alpha(x, 3) == 0 || alpha(x, h - 4) == 0) && (h / 4..h * 3 / 4).any(|y| alpha(3, y) == 0 || alpha(w - 4, y) == 0)
}

pub fn thumbnail(source: &str, size: i32) -> Option<(i32, i32, Vec<u8>)> {
    shell_image(source, size, SIIGBF_THUMBNAILONLY)
}

fn shell_image(source: &str, size: i32, kind: SIIGBF) -> Option<(i32, i32, Vec<u8>)> {
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(source), None).ok()?;
        let hb = f.GetImage(SIZE { cx: size, cy: size }, kind).ok()?;
        let mut b = BITMAP::default();
        GetObjectW(hb.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _));
        let (w, h) = (b.bmWidth, b.bmHeight);
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut px = vec![0u8; (w * h * 4).max(0) as usize];
        let dc = GetDC(None);
        let n = GetDIBits(dc, hb, 0, h as u32, Some(px.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(hb.into());
        if n == 0 {
            return None;
        }
        if px.chunks_exact(4).all(|p| p[3] == 0) {
            px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        }
        Some((w, h, px))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn every_element_has_a_place() {
        let (f, b) = (v("@docko @start"), v("@bin @widget|cpu @clock"));
        let usual = v("@docko @start a b @open @bin @widget|cpu @clock");
        assert_eq!(order(&v("a b"), &f, &b), usual);
        assert_eq!(order(&[], &f, &b), v("@docko @start @open @bin @widget|cpu @clock"));
        assert_eq!(stored(&usual, &v("a b"), &f, &b), v("a b"));
        // the clock at the start, the bin between apps
        let own = v("@clock @docko @start a @bin @line|1 b @open @widget|cpu");
        let list = stored(&own, &v("a b"), &f, &b);
        assert_eq!(order(&list, &f, &b), own);
        // switched off: it disappears from the dock, and its place waits
        assert_eq!(order(&list, &f, &v("@widget|cpu @clock")), v("@clock @docko @start a @line|1 b @open @widget|cpu"));
        let moved = stored(&v("@clock @docko @start @line|1 a b @open @widget|cpu"), &list, &f, &v("@widget|cpu @clock"));
        assert_eq!(moved, v("@clock @docko @start @line|1 a @bin b @open @widget|cpu"));
        // a new one goes to the end
        assert!(order(&list, &f, &v("@bin @timer @widget|cpu @clock")).ends_with(&v("@widget|cpu @timer")));
        assert_eq!((fresh(LINE, &v("@line|1 @line|3")), builtin("@grupa|x|a"), builtin("@bin")), ("@line|2".into(), false, true));
    }

    #[test]
    fn commands_with_arguments() {
        assert_eq!(command("\"C:\\a b\\x.exe\" -n 1"), ("C:\\a b\\x.exe".into(), "-n 1".into()));
        assert_eq!(command("C:\\a b\\X.EXE /k"), ("C:\\a b\\X.EXE".into(), "/k".into()));
        assert_eq!(command("https://example.com/a.exe"), ("https://example.com/a.exe".into(), String::new()));
    }

    #[test]
    fn matching() {
        assert!(same_app(r"C:\a\app-1\Discord.exe", "discord.exe"));
        assert!(!same_app("", "") && !same_app(r"shell:AppsFolder\A", "a"));
    }

    #[test]
    fn small_icons_in_a_frame() {
        let make = |edge: u8, inside: u8| {
            let px = (0..64 * 64).flat_map(|i| { let (x, y) = (i % 64, i / 64); [9, 9, 9, if x == 0 || y == 0 || x == 63 || y == 63 { edge } else { inside }] }).collect();
            (64, 64, px)
        };
        assert!(framed(&make(0x33, 0)));
        assert!(!framed(&make(255, 255)) && !framed(&make(0, 0)) && !framed(&make(0x33, 0x33)));
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;

    #[test]
    fn programs_in_a_group() {
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let g = group(" Ser|wery ", &v(&["C:\\putty.exe", "C:\\termius.exe"]));
        assert_eq!(members(&g), Some(("Serwery", vec!["C:\\putty.exe", "C:\\termius.exe"])));
        // a group added to a group dissolves, duplicates disappear
        let big = group("Praca", &[g.clone(), "C:\\winscp.exe".into(), "C:\\putty.exe".into()]);
        assert_eq!(members(&big).unwrap().1, ["C:\\putty.exe", "C:\\termius.exe", "C:\\winscp.exe"]);
        let p = pin(&big);
        assert!(p.name == "Praca" && p.parts.len() == 3 && p.has("D:\\inne\\winscp.exe") && !p.has("C:\\x.exe"));
        assert_eq!(crate::split(&[v(&["C:\\a.exe"])[0].clone(), g.clone(), "C:\\putty.exe".into()], &g), ["C:\\a.exe", "C:\\putty.exe", "C:\\termius.exe"]);
        assert!(members("C:\\a.exe").is_none());
    }
}

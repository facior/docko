//! Przypięte programy, otwarte okna i ich ikony.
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
    /// ścieżka .exe albo "shell:AppsFolder\<id>"; to samo służy do uruchomienia i pobrania ikony
    pub app: String,
}

/// Program z docka: `launch` uruchamiamy, `target` porównujemy z otwartymi oknami.
#[derive(Clone, Debug)]
pub struct Pin {
    pub name: String,
    pub launch: String,
    pub target: String,
    /// programy w grupie; puste = zwykła ikona
    pub parts: Vec<Pin>,
}

impl Pin {
    pub fn has(&self, app: &str) -> bool {
        same_app(app, &self.target) || self.parts.iter().any(|p| p.has(app))
    }
}

/// Grupa to jeden wpis na liście przypiętych: „@grupa|nazwa|program|program”. Znaku | nie ma w ścieżkach.
const GROUP: &str = "@grupa|";

/// (nazwa, programy) grupy
pub fn members(p: &str) -> Option<(&str, Vec<&str>)> {
    let mut v = p.strip_prefix(GROUP)?.split('|');
    Some((v.next()?, v.filter(|m| !m.is_empty() && !m.starts_with('@')).collect()))
}

/// Łączy programy; grupy na liście rozpływają się w nowej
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
/// Ta sama ścieżka albo ta sama nazwa pliku (programy aktualizowane zmieniają folder).
pub fn same_app(a: &str, b: &str) -> bool {
    !a.is_empty() && (a.eq_ignore_ascii_case(b) || (!a.starts_with("shell:") && !b.starts_with("shell:") && file_name(a) == file_name(b)))
}

/// Nazwa pokazywana na docku; skróty i programy ze Sklepu mają w powłoce lepszą niż plik.
pub fn name(p: &str) -> String {
    if let Some((n, _)) = members(p) {
        return n.into();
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

/// (cel, argumenty) skrótu .lnk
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
    if Path::new(p).is_dir() {
        let n = Path::new(p).file_name().map_or(p.to_string(), |n| n.to_string_lossy().into_owned());
        return Pin { name: n, launch: p.into(), target: String::new(), parts: vec![] };
    }
    let mut target = p.to_string();
    if p.to_lowercase().ends_with(".lnk") {
        let (t, args) = shortcut(p).unwrap_or_default();
        target = match args.split_once("--processStart ") {
            // np. Discord: Update.exe --processStart Discord.exe
            Some((_, a)) => a.split_whitespace().next().unwrap_or("").trim_matches('"').to_string(),
            None if t.is_empty() && ["file explorer", "eksplorator plików"].contains(&stem(p).to_lowercase().as_str()) => "explorer.exe".into(),
            None => t,
        };
    }
    Pin { name: name(p), launch: p.into(), target, parts: vec![] }
}

/// Programy przypięte teraz do paska Windows (tylko odczyt).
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
    // własny panel ustawień nie jest programem na docku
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

/// Okna, które pokazałby pasek zadań.
pub fn windows(cache: &[Win]) -> Vec<Win> {
    let mut all: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize));
        let mut out: Vec<Win> = all
            .into_iter()
            .filter_map(|h| {
                let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
                let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
                let app_window = ex & WS_EX_APPWINDOW.0 != 0;
                if !IsWindowVisible(h).as_bool() || (!app_window && (owned || ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0)) {
                    return None;
                }
                let mut cloaked = 0u32;
                let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
                let mut t = [0u16; 256];
                if cloaked != 0 || GetWindowTextW(h, &mut t) == 0 {
                    return None;
                }
                let hwnd = h.0 as isize;
                let app = match cache.iter().find(|w| w.hwnd == hwnd) {
                    Some(w) => w.app.clone(),
                    None => app_of(h)?,
                };
                Some(Win { hwnd, title: wide(&t), app })
            })
            .collect();
        // stała kolejność, niezależna od tego, które okno jest na wierzchu
        out.sort_by_key(|w| w.hwnd);
        out
    }
}

/// Najnowsze pliki folderu, bez ukrytych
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

/// Liczba rzeczy w koszu na wszystkich dyskach
pub fn bin_count() -> i64 {
    let mut i = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { let _ = SHQueryRecycleBinW(None, &mut i); }
    i.i64NumItems
}

/// Ikona jako piksele BGRA (premultiplied) o boku `size`.
pub fn icon(source: &str, size: i32) -> Option<(i32, i32, Vec<u8>)> {
    let i = shell_image(source, size, SIIGBF_ICONONLY)?;
    // stare programy nie mają dużej ikony; Windows wstawia wtedy małą w ramkę, więc lepiej powiększyć małą
    if size > 48 && framed(&i) { shell_image(source, 48, SIIGBF_ICONONLY) } else { Some(i) }
}

/// Czy to mała ikona w ramce od Windows: cienka, półprzezroczysta linia wzdłuż czterech krawędzi, a za nią pusto
fn framed((w, h, px): &(i32, i32, Vec<u8>)) -> bool {
    let (w, h) = (*w as usize, *h as usize);
    let alpha = |x: usize, y: usize| px[(y * w + x) * 4 + 3];
    let line = |a: u8| (0x18..0x80).contains(&a);
    // przy małych rozmiarach sama ikona może dotykać ramki, więc wystarczy, że gdzieś za linią jest pusto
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
        // grupa dołączona do grupy rozpływa się, powtórzenia znikają
        let big = group("Praca", &[g.clone(), "C:\\winscp.exe".into(), "C:\\putty.exe".into()]);
        assert_eq!(members(&big).unwrap().1, ["C:\\putty.exe", "C:\\termius.exe", "C:\\winscp.exe"]);
        let p = pin(&big);
        assert!(p.name == "Praca" && p.parts.len() == 3 && p.has("D:\\inne\\winscp.exe") && !p.has("C:\\x.exe"));
        assert_eq!(crate::split(&[v(&["C:\\a.exe"])[0].clone(), g.clone(), "C:\\putty.exe".into()], &g), ["C:\\a.exe", "C:\\putty.exe", "C:\\termius.exe"]);
        assert!(members("C:\\a.exe").is_none());
    }
}

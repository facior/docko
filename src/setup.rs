//! Start razem z Windows, instalacja i odinstalowanie. Wszystko tylko dla bieżącego użytkownika, bez uprawnień administratora.
use crate::{events, taskbar};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::{Com::*, Registry::*};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// tu Menedżer zadań zapisuje, że użytkownik wyłączył program przy starcie
const APPROVED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
const UNINSTALL: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Docko");
/// tylko te pliki należą do docka; reszty folderu nie ruszamy
const DATA: [&str; 9] = ["dock.toml", "dock-bledny.toml", "pogoda.txt", "minutnik.txt", "widzety", "szablony", "profile", "uklady", "kalendarze"];
/// po aktualizacji; znikają zawsze, bo to nie są dane użytkownika
const LEFT: [&str; 3] = ["docko-nowe.exe", "docko-poprzednie.exe", "aktualizacja.txt"];

pub fn read(key: PCWSTR, name: PCWSTR) -> Option<Vec<u8>> {
    unsafe {
        let mut b = [0u8; 2048];
        let mut n = b.len() as u32;
        (RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_ANY, None, Some(b.as_mut_ptr() as _), Some(&mut n)) == ERROR_SUCCESS).then(|| b[..n as usize].to_vec())
    }
}

fn read_text(key: PCWSTR, name: PCWSTR) -> Option<String> {
    read(key, name).map(|b| crate::apps::wide(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()))
}

fn write(key: PCWSTR, name: PCWSTR, v: &str) -> Result<(), String> {
    let t = HSTRING::from(v);
    let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_SZ.0, Some(t.as_ptr() as _), (t.len() as u32 + 1) * 2) };
    r.ok().map_err(|e| e.message())
}

fn command(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

/// Czy ten program uruchamia się z Windows
pub fn autostart() -> bool {
    let me = command(&std::env::current_exe().unwrap_or_default());
    read_text(RUN, w!("Docko")).is_some_and(|c| c.eq_ignore_ascii_case(&me)) && !read(APPROVED, w!("Docko")).is_some_and(|b| b.first().is_some_and(|b| b & 1 == 1))
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, w!("Docko"));
        if on {
            write(RUN, w!("Docko"), &command(&std::env::current_exe().map_err(|e| e.to_string())?))
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Docko"));
            Ok(())
        }
    }
}

pub fn known(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

fn shortcut() -> Option<PathBuf> {
    Some(known(&FOLDERID_Programs)?.join("Docko.lnk"))
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)?.flatten() {
            copy(&e.path(), &to.join(e.file_name()))?;
        }
        return Ok(());
    }
    std::fs::copy(from, to).map(|_| ())
}

/// Prosi działający dock o zamknięcie i czeka, aż odda pasek Windows.
fn stop_running() -> bool {
    for i in 0..50 {
        let Ok(h) = (unsafe { FindWindowW(w!("DockPrototyp"), None) }) else {
            std::thread::sleep(Duration::from_millis(if i == 0 { 0 } else { 1200 }));
            return true;
        };
        if i == 0 {
            unsafe { let _ = PostMessageW(Some(h), crate::QUIT, WPARAM(0), LPARAM(0)); }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

pub fn ask(text: &str, kind: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    unsafe { MessageBoxW(None, &crate::lang::wide(text), w!("Docko"), kind | MB_SETFOREGROUND) }
}

/// `--instaluj [--do folder] [--cicho]`; tak samo działa plik z „instalator” w nazwie
pub fn install(to: Option<&str>, quiet: bool) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = to.map(PathBuf::from).or_else(|| Some(known(&FOLDERID_LocalAppData)?.join("Programs").join("Docko"))).ok_or("Nie znaleziono folderu programów")?;
    let exe = dir.join("docko.exe");
    if !quiet && ask(&format!("Zainstalować Docko?\n\nFolder: {}\n\nProgram doda skrót do menu Start. Odinstalujesz go w Ustawieniach Windows, w Zainstalowanych aplikacjach.", dir.display()), MB_OKCANCEL | MB_ICONQUESTION) != IDOK {
        return Ok(());
    }
    if !stop_running() {
        return Err("Zamknij działające Docko i spróbuj jeszcze raz.".into());
    }
    let err = |e: std::io::Error| format!("Nie udało się zapisać plików: {e}");
    std::fs::create_dir_all(&dir).map_err(err)?;
    if me != exe {
        std::fs::copy(&me, &exe).map_err(err)?;
        // ustawienia leżące obok, o ile w miejscu docelowym nie ma własnych
        let from = me.parent().unwrap_or(Path::new("."));
        if from.join("dock.toml").exists() && !dir.join("dock.toml").exists() {
            for n in DATA.iter().filter(|n| from.join(n).exists()) {
                copy(&from.join(n), &dir.join(n)).map_err(err)?;
            }
        }
    }
    unsafe {
        let make = || -> windows::core::Result<()> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(exe.as_path()))?;
            link.SetWorkingDirectory(&HSTRING::from(dir.as_path()))?;
            link.cast::<IPersistFile>()?.Save(&HSTRING::from(shortcut().unwrap_or_default().as_path()), true)
        };
        make().map_err(|e| format!("Nie udało się dodać skrótu: {}", e.message()))?;
    }
    let path = dir.display().to_string();
    for (n, v) in [(w!("DisplayName"), "Docko".to_string()), (w!("DisplayVersion"), env!("CARGO_PKG_VERSION").into()), (w!("DisplayIcon"), exe.display().to_string()), (w!("InstallLocation"), path), (w!("UninstallString"), format!("{} --odinstaluj", command(&exe)))] {
        write(UNINSTALL, n, &v)?;
    }
    unsafe {
        for n in [w!("NoModify"), w!("NoRepair")] {
            let one = 1u32;
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, UNINSTALL, n, REG_DWORD.0, Some(&one as *const _ as _), 4);
        }
    }
    if !quiet {
        std::process::Command::new(&exe).current_dir(&dir).spawn().map_err(err)?;
    }
    Ok(())
}

pub fn uninstall(quiet: bool) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = me.parent().ok_or("zły folder")?.to_path_buf();
    // kopia uruchomiona skądinąd nie może niczego usunąć
    if !read_text(UNINSTALL, w!("InstallLocation")).is_some_and(|d| Path::new(&d) == dir) {
        return Err("Ta kopia programu nie jest zainstalowana, więc nie ma czego odinstalować.".into());
    }
    if !quiet && ask("Odinstalować Docko?\n\nPasek Windows wróci na miejsce.", MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) != IDYES {
        return Ok(());
    }
    let wipe = if quiet { std::env::args().any(|a| a == "--usun-dane") } else { ask("Usunąć też ustawienia, profile, układy okien, widżety, szablony i podpięte kalendarze?\n\nWydarzenia na kontach zostaną. Tego nie da się cofnąć.", MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES };
    if !stop_running() {
        return Err("Zamknij działające Docko i spróbuj jeszcze raz.".into());
    }
    taskbar::restore();
    unsafe {
        if read_text(RUN, w!("Docko")).is_some_and(|c| c.eq_ignore_ascii_case(&command(&me))) {
            let _ = set_autostart(false);
        }
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, UNINSTALL);
    }
    if let Some(l) = shortcut() {
        let _ = std::fs::remove_file(l);
    }
    for n in LEFT {
        let _ = std::fs::remove_file(dir.join(n));
    }
    if wipe {
        for a in events::accounts_on_disk() {
            events::forget(&a.id);
        }
        for n in DATA {
            let p = dir.join(n);
            let _ = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
        }
    }
    // działający plik nie usunie sam siebie; rmdir bez /s kasuje tylko pusty folder
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("cmd")
        .raw_arg(format!("/c ping -n 3 127.0.0.1 >nul & del \"{}\" & rmdir \"{}\"", me.display(), dir.display()))
        .current_dir(std::env::temp_dir())
        .creation_flags(0x0800_0000)
        .spawn();
    if !quiet {
        ask("Docko zostało odinstalowane.", MB_OK | MB_ICONINFORMATION);
    }
    Ok(())
}

pub fn failed(r: Result<(), String>) {
    if let Err(e) = r {
        ask(&e, MB_OK | MB_ICONWARNING);
    }
}

/// Wybór folderu; None = anulowano
pub fn pick_folder(owner: HWND) -> Option<String> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        d.Show(Some(owner)).ok()?;
        let p: PWSTR = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

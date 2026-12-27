//! Starting with Windows, installing and uninstalling. The program goes to Program Files, which needs the administrator's
//! consent, and the settings stay with the user in %APPDATA%\Docko. The dock itself never runs with those rights.
use crate::{events, taskbar};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
use windows::Win32::System::{Com::*, Registry::*, Threading::*};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// here Task Manager records that the user turned the program off at startup
const APPROVED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
const UNINSTALL: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Docko");
/// only these files belong to the dock; the rest of the folder is left alone
const DATA: [&str; 13] = ["dock.toml", "dock-damaged.toml", "weather.txt", "timer.txt", "widgets", "themes", "profiles", "layouts", "calendars", "undo", "languages", "gallery.toml", crate::backup::BEFORE];
/// left after an update; always removed, because they are not user data
const LEFT: [&str; 7] = ["docko-new.exe", "docko-previous.exe", "update.txt", LANGUAGE, "docko-nowe.exe", "docko-poprzednie.exe", "aktualizacja.txt"];
/// the language chosen in the installer, waiting for the first start
const LANGUAGE: &str = "language.txt";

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

fn write(root: HKEY, key: PCWSTR, name: PCWSTR, v: &str) -> Result<(), String> {
    let t = HSTRING::from(v);
    let r = unsafe { RegSetKeyValueW(root, key, name, REG_SZ.0, Some(t.as_ptr() as _), (t.len() as u32 + 1) * 2) };
    r.ok().map_err(|e| e.message())
}

fn command(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

/// Does this program start with Windows
pub fn autostart() -> bool {
    let me = command(&std::env::current_exe().unwrap_or_default());
    read_text(RUN, w!("Docko")).is_some_and(|c| c.eq_ignore_ascii_case(&me)) && !read(APPROVED, w!("Docko")).is_some_and(|b| b.first().is_some_and(|b| b & 1 == 1))
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, w!("Docko"));
        if on {
            write(HKEY_CURRENT_USER, RUN, w!("Docko"), &command(&std::env::current_exe().map_err(|e| e.to_string())?))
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

fn shortcut(menu: &windows::core::GUID) -> Option<PathBuf> {
    Some(known(menu)?.join("Docko.lnk"))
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

/// Asks the running dock to close and waits until it gives back the Windows taskbar.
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

/// Where Docko is installed: the only place for the whole computer
pub fn programs() -> Option<PathBuf> {
    Some(known(&FOLDERID_ProgramFiles)?.join("Docko"))
}

/// The user's files of the installed Docko
pub fn data() -> Option<PathBuf> {
    Some(known(&FOLDERID_RoamingAppData)?.join("Docko"))
}

/// The place used up to 0.3.3: the program together with its settings
pub fn before() -> Option<PathBuf> {
    Some(known(&FOLDERID_LocalAppData)?.join("Programs").join("Docko"))
}

/// An installed program, now or in the old place. Other copies update themselves where they are.
pub fn standard(me: &Path) -> bool {
    me.parent().is_some_and(|d| [programs(), before()].iter().flatten().any(|p| p == d))
}

/// The part of installing that needs administrator rights, and of uninstalling. They take no paths, so nobody can use
/// them to write somewhere else.
pub const PLACE: &str = "--admin-instaluj";
pub const REMOVE: &str = "--admin-odinstaluj";

/// Runs `exe` with administrator rights (Windows asks the user) and waits until it ends
pub fn elevate(exe: &Path, what: &str) -> Result<(), String> {
    unsafe {
        let (file, args) = (HSTRING::from(exe), HSTRING::from(what));
        let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC, lpVerb: w!("runas"), lpFile: PCWSTR(file.as_ptr()), lpParameters: PCWSTR(args.as_ptr()), nShow: SW_SHOWNORMAL.0, ..Default::default() };
        if let Err(e) = ShellExecuteExW(&mut i) {
            return Err(if e.code() == ERROR_CANCELLED.to_hresult() { "Windows nie dostał zgody administratora. Nic nie zmieniono.".into() } else { e.message() });
        }
        let mut code = 1;
        WaitForSingleObject(i.hProcess, INFINITE);
        let _ = GetExitCodeProcess(i.hProcess, &mut code);
        let _ = CloseHandle(i.hProcess);
        // the other process has already said what went wrong
        if code == 0 { Ok(()) } else { Err(String::new()) }
    }
}

/// Puts the program in the folder. A running one can't be overwritten, but it can be renamed.
fn put(program: &[u8], dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let (exe, fresh) = (dir.join("docko.exe"), dir.join("docko-new.exe"));
    std::fs::write(&fresh, program)?;
    sweep(dir);
    if exe.exists() {
        // an even older one may still be running on another account
        let old = (0..20).map(|i| dir.join(format!("{}{i}.exe", OLD[0]))).find(|p| !p.exists()).ok_or(std::io::ErrorKind::AlreadyExists)?;
        std::fs::rename(&exe, &old)?;
        if let Err(e) = std::fs::rename(&fresh, &exe) {
            let _ = std::fs::rename(&old, &exe);
            return Err(e);
        }
        sweep(dir);
        return Ok(());
    }
    std::fs::rename(&fresh, &exe)
}

/// previous versions; the second name was used up to 0.3.3
pub const OLD: [&str; 2] = ["docko-previous", "docko-poprzednie"];

/// Removes previous versions, and those still running after the computer restarts
fn sweep(dir: &Path) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|f| OLD.iter().any(|n| f.file_name().to_string_lossy().starts_with(n))) {
        if std::fs::remove_file(f.path()).is_err() {
            unsafe { let _ = MoveFileExW(&HSTRING::from(f.path().as_path()), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT); }
        }
    }
}

/// `--admin-instaluj`: the program, the Start menu shortcut and the entry in Installed apps, for all users
pub fn place() -> Result<(), String> {
    let err = |e: std::io::Error| format!("Nie udało się zapisać plików: {e}");
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = programs().ok_or("Nie znaleziono folderu programów")?;
    let exe = dir.join("docko.exe");
    if me != exe {
        // copied as bytes, without the mark of a file from the internet
        put(&std::fs::read(&me).map_err(err)?, &dir).map_err(err)?;
    }
    unsafe {
        let make = || -> windows::core::Result<()> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(exe.as_path()))?;
            link.SetWorkingDirectory(&HSTRING::from(dir.as_path()))?;
            link.cast::<IPersistFile>()?.Save(&HSTRING::from(shortcut(&FOLDERID_CommonPrograms).unwrap_or_default().as_path()), true)
        };
        make().map_err(|e| format!("Nie udało się dodać skrótu: {}", e.message()))?;
    }
    for (n, v) in [(w!("DisplayName"), "Docko".to_string()), (w!("DisplayVersion"), env!("CARGO_PKG_VERSION").into()), (w!("DisplayIcon"), exe.display().to_string()), (w!("InstallLocation"), dir.display().to_string()), (w!("UninstallString"), format!("{} --odinstaluj", command(&exe)))] {
        write(HKEY_LOCAL_MACHINE, UNINSTALL, n, &v)?;
    }
    unsafe {
        for n in [w!("NoModify"), w!("NoRepair")] {
            let one = 1u32;
            let _ = RegSetKeyValueW(HKEY_LOCAL_MACHINE, UNINSTALL, n, REG_DWORD.0, Some(&one as *const _ as _), 4);
        }
    }
    Ok(())
}

/// `--admin-odinstaluj`: takes away what `place` has made
pub fn remove() -> Result<(), String> {
    let dir = programs().ok_or("zły folder")?;
    unsafe { let _ = RegDeleteTreeW(HKEY_LOCAL_MACHINE, UNINSTALL); }
    if let Some(l) = shortcut(&FOLDERID_CommonPrograms) {
        let _ = std::fs::remove_file(l);
    }
    sweep(&dir);
    let _ = std::fs::remove_file(dir.join("docko-new.exe"));
    vanish(&dir)
}

/// A running file can't delete itself, so this tries until the end, for up to ten minutes; rmdir without /s only removes an empty folder.
fn vanish(dir: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let system = known(&FOLDERID_System).ok_or("zły folder")?;
    let exe = dir.join("docko.exe");
    std::process::Command::new(system.join("cmd.exe"))
        .raw_arg(format!("/d /c for /l %i in (1,1,600) do @if exist \"{0}\" (del \"{0}\" 2>nul & \"{1}\" -n 2 127.0.0.1 >nul) & rmdir \"{2}\"", exe.display(), system.join("ping.exe").display(), dir.display()))
        .current_dir(&system)
        .creation_flags(0x0800_0000)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Closes the running dock and starts the installed one. Windows Explorer starts it, so it never gets administrator rights.
pub fn restart(updated: bool, language: Option<&str>) -> Result<(), String> {
    if !stop_running() {
        return Err("Zamknij działające Docko i spróbuj jeszcze raz.".into());
    }
    if let Some(d) = data().filter(|_| updated) {
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::write(d.join(crate::news::UPDATED), "");
    }
    if let (Some(l), Some(d), Some(b)) = (language, data(), before()) {
        // the program works in the old language too, so this can't stop the installation
        if let Err(e) = keep_language(l, &d, &b) {
            failed(Err(format!("Nie udało się zapisać języka: {e}")));
        }
    }
    let exe = programs().ok_or("Nie znaleziono folderu programów")?.join("docko.exe");
    std::process::Command::new(known(&FOLDERID_Windows).unwrap_or_default().join("explorer.exe")).arg(exe).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// `--instaluj [--cicho]`; a file with "setup" or "instalator" in its name does the same
pub fn install(quiet: bool) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = programs().ok_or("Nie znaleziono folderu programów")?;
    let language = if quiet { None } else { crate::installer::choose(&dir.display().to_string()) };
    if !quiet && language.is_none() {
        return Ok(());
    }
    let had = [Some(dir), before()].iter().flatten().any(|d| d.join("docko.exe").exists());
    // the running dock closes only when the new one is in place
    elevate(&me, PLACE)?;
    if quiet { Ok(()) } else { restart(had, language.as_deref()) }
}

/// Saves the language in the settings that the dock will use: the new ones or the old ones waiting to be moved. Without
/// any it leaves a note, because a settings file would hide the welcome screen.
fn keep_language(code: &str, new: &Path, old: &Path) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    let Some(f) = [new, old].iter().map(|d| d.join("dock.toml")).find(|f| f.exists()) else {
        std::fs::create_dir_all(new).map_err(text)?;
        return std::fs::write(new.join(LANGUAGE), code).map_err(text);
    };
    let t = std::fs::read_to_string(&f).map_err(text)?;
    // the dock itself shows what is wrong with a damaged file
    let Ok(mut c) = crate::config::parse(&t) else { return Ok(()) };
    if c.language == code {
        return Ok(());
    }
    c.language = code.into();
    std::fs::write(&f, crate::config::merge(&t, &c).ok_or("błąd szablonu")?).map_err(text)
}

/// The first settings, in the language chosen in the installer
pub fn in_language(template: &str) -> String {
    let note = crate::config::home().join(LANGUAGE);
    let code = std::fs::read_to_string(&note).unwrap_or_default();
    let _ = std::fs::remove_file(note);
    with_language(template, &code)
}

fn with_language(template: &str, code: &str) -> String {
    if code == "pl" { template.replacen("language = \"en\"", "language = \"pl\"", 1) } else { template.into() }
}

/// Started from the old place, e.g. right after an update from 0.3.3: once for a version it asks about moving.
/// true = the installed one takes over
pub fn offer_move() -> bool {
    let (Ok(me), Some(old)) = (std::env::current_exe(), before()) else { return false };
    let asked = old.join(ASKED);
    if me.parent() != Some(&*old) || std::fs::read_to_string(&asked).is_ok_and(|v| v == env!("CARGO_PKG_VERSION")) {
        return false;
    }
    let _ = std::fs::write(asked, env!("CARGO_PKG_VERSION"));
    if ask("Docko instaluje się teraz w folderze Program Files, a ustawienia trzyma osobno. Przenieść je tam?\n\nWindows poprosi o zgodę administratora. Ustawienia, widżety i profile zostaną.", MB_YESNO | MB_ICONQUESTION) != IDYES {
        return false;
    }
    match elevate(&me, PLACE).and_then(|_| restart(true, None)) {
        Ok(()) => true,
        Err(e) => {
            failed(Err(e));
            false
        }
    }
}

const ASKED: &str = "move-asked.txt";

/// The first start of the installed Docko: takes the settings from the old place and cleans up after it
pub fn settle() -> Result<(), String> {
    let (Ok(me), Some(new), Some(old), Some(home)) = (std::env::current_exe(), programs(), before(), data()) else { return Ok(()) };
    if me.parent() != Some(&*new) {
        return Ok(());
    }
    let err = |e: std::io::Error| format!("Nie udało się przenieść ustawień: {e}\n\nStare zostały na swoim miejscu.");
    std::fs::create_dir_all(&home).map_err(err)?;
    if !old.exists() {
        return Ok(());
    }
    move_data(&old, &home).map_err(err)?;
    let exe = old.join("docko.exe");
    // the program that asked about moving may still be closing
    for _ in 0..15 {
        if !exe.exists() || std::fs::remove_file(&exe).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    for n in LEFT.iter().chain([&ASKED]) {
        let _ = std::fs::remove_file(old.join(n));
    }
    let _ = std::fs::remove_dir(&old);
    unsafe {
        // the user's choice in Task Manager stays as it was
        if read_text(RUN, w!("Docko")).is_some_and(|c| c.eq_ignore_ascii_case(&command(&exe))) {
            write(HKEY_CURRENT_USER, RUN, w!("Docko"), &command(&me))?;
        }
        if read_text(UNINSTALL, w!("InstallLocation")).is_some_and(|d| Path::new(&d) == old) {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, UNINSTALL);
        }
    }
    if let Some(l) = shortcut(&FOLDERID_Programs) {
        let _ = std::fs::remove_file(l);
    }
    Ok(())
}

/// Settings that are already in the new place win, and then the old ones stay where they are. The main file is copied
/// last, so an interrupted copy starts again, and nothing is deleted before everything has been copied.
fn move_data(old: &Path, new: &Path) -> std::io::Result<()> {
    if !old.join("dock.toml").exists() || new.join("dock.toml").exists() {
        return Ok(());
    }
    let all: Vec<&str> = DATA.iter().copied().rev().chain([crate::taskbar::NOTE]).chain(crate::names::OLD_FILES.iter().map(|n| n.0)).filter(|n| *n != "dock.toml" && old.join(n).exists()).chain(["dock.toml"]).collect();
    for n in &all {
        copy(&old.join(n), &new.join(n))?;
    }
    for n in all {
        let p = old.join(n);
        let _ = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
    }
    Ok(())
}

pub fn uninstall(quiet: bool) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = me.parent().ok_or("zły folder")?.to_path_buf();
    let installed = programs().is_some_and(|p| p == dir);
    // a copy started from elsewhere must not delete anything
    if !installed && !read_text(UNINSTALL, w!("InstallLocation")).is_some_and(|d| Path::new(&d) == dir) {
        return Err("Ta kopia programu nie jest zainstalowana, więc nie ma czego odinstalować.".into());
    }
    let wipe = if quiet { Some(std::env::args().any(|a| a == "--usun-dane")) } else { crate::installer::remove(installed) };
    let Some(wipe) = wipe else { return Ok(()) };
    // without the consent nothing changes, so it comes first
    if installed {
        elevate(&me, REMOVE)?;
    }
    if !stop_running() {
        return Err("Zamknij działające Docko i spróbuj jeszcze raz.".into());
    }
    crate::names::rename_files(&crate::config::home());
    taskbar::restore();
    if read_text(RUN, w!("Docko")).is_some_and(|c| c.eq_ignore_ascii_case(&command(&me))) {
        let _ = set_autostart(false);
    }
    let home = crate::config::home();
    for n in LEFT.iter().chain([&ASKED, &crate::news::UPDATED]) {
        let _ = std::fs::remove_file(home.join(n));
    }
    if wipe {
        for a in events::accounts_on_disk() {
            events::forget(&a.id);
        }
        for n in DATA.into_iter().chain(crate::names::OLD_FILES.iter().map(|n| n.0)) {
            let p = home.join(n);
            let _ = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
        }
    }
    if installed {
        // only when nothing is left in it
        let _ = std::fs::remove_dir(&home);
    } else {
        unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, UNINSTALL); }
        if let Some(l) = shortcut(&FOLDERID_Programs) {
            let _ = std::fs::remove_file(l);
        }
        vanish(&dir)?;
    }
    if !quiet {
        crate::installer::removed(wipe);
    }
    Ok(())
}

pub fn failed(r: Result<(), String>) {
    // an empty text: another window has already shown it
    if let Some(e) = r.err().filter(|e| !e.is_empty()) {
        ask(&e, MB_OK | MB_ICONWARNING);
    }
}

/// Choosing a folder; None = cancelled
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("docko-test-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn settings_move_once_and_nothing_is_lost() {
        let d = temp("dane");
        let (old, new) = (d.join("stare"), d.join("nowe"));
        std::fs::create_dir_all(old.join("widzety")).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        for (f, t) in [("dock.toml", "a"), ("widzety/x.toml", "b"), ("moje.txt", "c")] {
            std::fs::write(old.join(f), t).unwrap();
        }
        move_data(&old, &new).unwrap();
        assert_eq!((std::fs::read_to_string(new.join("dock.toml")).unwrap(), std::fs::read_to_string(new.join("widzety/x.toml")).unwrap()), ("a".into(), "b".into()));
        // a file that isn't from Docko stays
        assert!(!old.join("dock.toml").exists() && !old.join("widzety").exists() && old.join("moje.txt").exists());
        // newer settings are never overwritten
        std::fs::write(old.join("dock.toml"), "stare").unwrap();
        move_data(&old, &new).unwrap();
        assert!(std::fs::read_to_string(new.join("dock.toml")).unwrap() == "a" && old.join("dock.toml").exists());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn language_from_the_installer() {
        let d = temp("jezyk");
        let (old, new) = (d.join("stare"), d.join("nowe"));
        std::fs::create_dir_all(&old).unwrap();
        // nothing yet: only a note, so the welcome screen still opens
        keep_language("pl", &new, &old).unwrap();
        assert!(std::fs::read_to_string(new.join(LANGUAGE)).unwrap() == "pl" && !new.join("dock.toml").exists());
        let first = crate::config::template(&[]);
        assert_eq!(crate::config::parse(&with_language(&first, "pl")).unwrap().language, "pl");
        assert!(with_language(&first, "en") == first && with_language(&first, "\"\nx") == first);
        // old settings that will be moved: only the language changes
        std::fs::write(old.join("dock.toml"), "language = \"en\" # mine\nicon_size = 47.0\n").unwrap();
        keep_language("pl", &new, &old).unwrap();
        let t = std::fs::read_to_string(old.join("dock.toml")).unwrap();
        assert!(t.contains("language = \"pl\"") && t.contains("icon_size = 47.0") && !new.join("dock.toml").exists(), "{t}");
        // new ones win; a damaged file stays as it was
        std::fs::write(new.join("dock.toml"), "language = ").unwrap();
        keep_language("en", &new, &old).unwrap();
        assert!(std::fs::read_to_string(new.join("dock.toml")).unwrap() == "language = " && std::fs::read_to_string(old.join("dock.toml")).unwrap() == t);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_running_program_can_be_replaced() {
        let d = temp("program");
        put(&std::fs::read(known(&FOLDERID_System).unwrap().join("ping.exe")).unwrap(), &d).unwrap();
        let mut p = std::process::Command::new(d.join("docko.exe")).args(["-n", "20", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        put(b"nowe", &d).unwrap();
        put(b"nowsze", &d).unwrap();
        assert_eq!(std::fs::read(d.join("docko.exe")).unwrap(), b"nowsze");
        p.kill().unwrap();
        p.wait().unwrap();
        sweep(&d);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn only_installed_copies_need_the_administrator() {
        assert!(standard(&programs().unwrap().join("docko.exe")) && standard(&before().unwrap().join("docko.exe")));
        assert!(!standard(&std::env::current_exe().unwrap()) && crate::config::home() == std::env::current_exe().unwrap().parent().unwrap());
    }
}

//! Chowanie paska Windows. Pierwotny stan leży w pliku, więc wraca także po awarii docka.
use std::path::PathBuf;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn file() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name("pasek-przed-ukryciem.txt")
}

unsafe fn bar() -> Option<HWND> {
    FindWindowW(w!("Shell_TrayWnd"), None).ok()
}

/// Paski na dodatkowych monitorach
unsafe fn others(show: bool) {
    let mut last = None;
    while let Ok(b) = FindWindowExW(None, last, w!("Shell_SecondaryTrayWnd"), None) {
        if IsWindowVisible(b).as_bool() != show {
            let _ = ShowWindow(b, if show { SW_SHOWNA } else { SW_HIDE });
        }
        last = Some(b);
    }
}

unsafe fn message(msg: u32, state: u32) -> usize {
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: bar().unwrap_or_default(), lParam: LPARAM(state as isize), ..Default::default() };
    SHAppBarMessage(msg, &mut d)
}

/// Autoukrywanie oddaje miejsce oknom, a schowanie okna paska nie pozwala mu wysuwać się przy krawędzi.
/// Wołane co sekundę, bo Eksplorator potrafi pokazać pasek ponownie.
/// `all`: także na dodatkowych monitorach, gdy jest tam drugi dock.
pub fn hide(all: bool) {
    unsafe {
        let Some(b) = bar() else { return };
        if !file().exists() {
            // bez zapisanego stanu nie byłoby jak bezpiecznie wrócić
            if std::fs::write(file(), (message(ABM_GETSTATE, 0) as u32).to_string()).is_err() {
                return;
            }
            guard();
        }
        if message(ABM_GETSTATE, 0) as u32 & ABS_AUTOHIDE == 0 {
            message(ABM_SETSTATE, ABS_AUTOHIDE);
        }
        if IsWindowVisible(b).as_bool() {
            let _ = ShowWindow(b, SW_HIDE);
        }
        others(!all);
    }
}

/// Przywraca pasek do stanu sprzed schowania. Bez zapisanego stanu nic nie robi.
pub fn restore() {
    let Ok(old) = std::fs::read_to_string(file()) else { return };
    unsafe {
        // Eksplorator może się właśnie uruchamiać ponownie
        for _ in 0..50 {
            if let Some(b) = bar() {
                message(ABM_SETSTATE, old.trim().parse().unwrap_or(0));
                let _ = ShowWindow(b, SW_SHOWNA);
                others(true);
                let _ = std::fs::remove_file(file());
                return;
            }
            Sleep(200);
        }
    }
}

/// Czy ktoś właśnie używa pokazanego paska: kursor nad nim albo otwarte okienko z ikonami
pub fn in_use() -> bool {
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let class = |h: HWND| {
            let mut b = [0u16; 64];
            GetClassNameW(h, &mut b);
            crate::apps::wide(&b)
        };
        let over = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "TopLevelWindowForOverflowXamlIsland", "NotifyIconOverflowWindow", "XamlExplorerHostIslandWindow", "#32768"];
        [WindowFromPoint(p), GetForegroundWindow()].into_iter().any(|h| over.contains(&class(GetAncestor(h, GA_ROOT)).as_str()))
    }
}

/// Uruchamia strażnika: ten sam program, który czeka na koniec docka i przywraca pasek.
pub fn guard() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).args(["--straznik", &std::process::id().to_string()]).spawn();
    }
}

pub fn run_guard(pid: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, INFINITE);
            let _ = CloseHandle(p);
        }
    }
    restore();
}

/// Po awarii razem ze strażnikiem plik zostaje; nowy dock potrzebuje wtedy nowego strażnika.
pub fn left_hidden() -> bool {
    file().exists()
}

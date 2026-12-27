//! Hiding the Windows taskbar. The original state is kept in a file, so it comes back even after the dock crashes.
use std::path::PathBuf;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const NOTE: &str = "taskbar-state.txt";

fn file() -> PathBuf {
    crate::config::home().join(NOTE)
}

unsafe fn bar() -> Option<HWND> {
    FindWindowW(w!("Shell_TrayWnd"), None).ok()
}

/// Taskbars on extra monitors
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

/// Auto-hide gives the space back to windows, and hiding the taskbar window keeps it from sliding out at the edge.
/// Called every second, because Explorer may show the taskbar again.
/// `all`: also on extra monitors, when there is a second dock.
pub fn hide(all: bool) {
    unsafe {
        let Some(b) = bar() else { return };
        if !file().exists() {
            // without a saved state there would be no safe way back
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

/// Brings the taskbar back to the state from before hiding. Without a saved state it does nothing.
pub fn restore() {
    let Ok(old) = std::fs::read_to_string(file()) else { return };
    unsafe {
        // Explorer may be restarting right now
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

/// Is someone using the shown taskbar: the cursor is over it or the window with icons is open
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

/// Starts the guard: the same program, waiting for the dock to end to bring the taskbar back.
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

/// After a crash of both the dock and the guard the file stays; the new dock then needs a new guard.
pub fn left_hidden() -> bool {
    file().exists()
}

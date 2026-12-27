//! Windows of the installer and the uninstaller: a choice, what will happen, and the consent.
use crate::draw::Canvas;
use crate::lang::{self, tr};
use std::cell::RefCell;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const W: f32 = 480.0;
const LANGS: [(&str, &str); 2] = [("English", "en"), ("Polski", "pl")];
const CANCEL: usize = 100;
const OK: usize = 101;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Install,
    /// `admin`: Windows will ask for the administrator's consent
    Remove { admin: bool },
    Removed,
}

struct Window {
    page: Page,
    canvas: Canvas,
    folder: String,
    scale: f32,
    at: POINT,
    /// languages to choose from: (name, code)
    langs: Vec<(String, String)>,
    /// also delete the user's files
    wipe: bool,
    /// what Enter and Space press
    focus: usize,
    hover: Option<usize>,
    done: Option<bool>,
}

thread_local!(static WINDOW: RefCell<Option<Window>> = const { RefCell::new(None) });

type Rect = (f32, f32, f32, f32);

impl Window {
    fn new(page: Page, folder: &str, wipe: bool, scale: f32) -> Self {
        let mut langs: Vec<(String, String)> = LANGS.iter().map(|l| (l.0.into(), l.1.into())).collect();
        // a translation from the user's own file: it can stay, but the installer doesn't know its texts
        let now = lang::code();
        if !langs.iter().any(|l| l.1 == now) {
            langs.push((String::new(), now));
        }
        let h = if page == Page::Removed { 178.0 } else { 318.0 };
        // Enter pressed by accident must not uninstall anything
        let focus = if matches!(page, Page::Remove { .. }) { CANCEL } else { OK };
        Self { page, canvas: Canvas::new((W * scale) as i32, (h * scale) as i32), folder: folder.into(), scale, at: POINT::default(), langs, wipe, focus, hover: None, done: None }
    }

    fn height(&self) -> f32 {
        self.canvas.h as f32 / self.scale
    }

    fn options(&self) -> usize {
        match self.page { Page::Install => self.langs.len(), Page::Remove { .. } => 2, Page::Removed => 0 }
    }

    fn chosen(&self, i: usize) -> bool {
        match self.page { Page::Install => self.langs.get(i).is_some_and(|l| l.1 == lang::code()), Page::Remove { .. } => i == self.wipe as usize, Page::Removed => false }
    }

    fn title(&self) -> &'static str {
        match self.page { Page::Install => "Zainstaluj Docko", Page::Remove { .. } => "Odinstaluj Docko", Page::Removed => "Docko odinstalowane" }
    }

    /// The line above the options, a more important line and the rest
    fn texts(&self) -> (&str, &str, Vec<&'static str>) {
        const ADMIN: &str = "Windows poprosi o zgodę administratora.";
        match self.page {
            Page::Install => ("Język", &self.folder, vec!["Skrót pojawi się w menu Start.", ADMIN]),
            Page::Remove { admin } => (
                "Ustawienia, widżety, profile i podpięte kalendarze",
                if self.wipe { "Zostaną usunięte na zawsze." } else { "Zostaną i wrócą po ponownej instalacji." },
                [if self.wipe { "Wydarzenia na kontach kalendarzy zostaną." } else { "Pasek Windows wróci na miejsce." }].into_iter().chain(admin.then_some(ADMIN)).collect(),
            ),
            Page::Removed => ("", if self.wipe { "Ustawienia też zostały usunięte." } else { "Ustawienia zostały na tym komputerze." }, vec![]),
        }
    }

    fn buttons(&self) -> Vec<(usize, Rect)> {
        let n = self.options() as f32;
        let w = (W - 48.0 - (n - 1.0) * 8.0) / n;
        let y = self.height() - 60.0;
        let cancel = (self.page != Page::Removed).then_some((CANCEL, (W - 280.0, y, 120.0, 40.0)));
        (0..self.options()).map(|i| (i, (24.0 + i as f32 * (w + 8.0), 102.0, w, 40.0))).chain(cancel).chain([(OK, (W - 152.0, y, 128.0, 40.0))]).collect()
    }

    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.buttons().into_iter().find(|(_, r)| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3).map(|b| b.0)
    }

    fn press(&mut self, id: usize) {
        self.focus = id;
        match (id, self.page) {
            (CANCEL, _) => self.done = Some(false),
            (OK, _) => self.done = Some(true),
            (i, Page::Install) => lang::set(&self.langs[i].1),
            (i, _) => self.wipe = i == 1,
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY, back: bool) {
        let ids: Vec<usize> = self.buttons().iter().map(|b| b.0).collect();
        let step = match key {
            VK_ESCAPE => return self.press(CANCEL),
            VK_RETURN | VK_SPACE => return self.press(self.focus),
            VK_TAB if !back => 1,
            VK_RIGHT | VK_DOWN => 1,
            VK_TAB | VK_LEFT | VK_UP => ids.len() - 1,
            _ => return,
        };
        let i = ids.iter().position(|i| *i == self.focus).unwrap_or(0);
        self.focus = ids[(i + step) % ids.len()];
    }

    fn paint(&self) {
        const TEXT: u32 = 0xffebeef5;
        const DIM: u32 = 0xffa4a9b6;
        let (c, s, h) = (&self.canvas, self.scale, self.height());
        let label = |t: &str, y: f32, size: f32, bold: bool, color: u32| c.label(t, 24.0 * s, y * s, (W - 48.0) * s, (size + 9.0) * s, size * s, bold, color);
        c.clear();
        c.fill(0.0, 0.0, W * s, h * s, 14.0 * s, 0xff17191e);
        c.outline(0.5, 0.5, W * s - 1.0, h * s - 1.0, 14.0 * s, 0xff30343d, 1.0);
        label(tr(self.title()), 22.0, 20.0, true, TEXT);
        let (head, main, rest) = self.texts();
        let y = if self.options() > 0 { 160.0 } else { 66.0 };
        label(tr(head), 74.0, 13.0, false, DIM);
        label(tr(main), y, 14.0, false, TEXT);
        for (i, t) in rest.iter().enumerate() {
            label(tr(t), y + 26.0 + i as f32 * 22.0, 13.0, false, DIM);
        }
        for (id, (x, y, w, h)) in self.buttons() {
            let on = id == OK || self.chosen(id);
            // red: something goes away
            let red = matches!(self.page, Page::Remove { .. }) && (id == OK || id == 1);
            let back = match (on, red, self.hover == Some(id)) {
                (true, true, false) => 0xffb93a3a,
                (true, true, true) => 0xffc74545,
                (true, false, false) => 0xff2f6fdb,
                (true, false, true) => 0xff3a7be8,
                (false, _, false) => 0xff343842,
                (false, _, true) => 0xff424754,
            };
            c.fill(x * s, y * s, w * s, h * s, 9.0 * s, back);
            if self.focus == id {
                c.outline((x - 3.0) * s, (y - 3.0) * s, (w + 6.0) * s, (h + 6.0) * s, 12.0 * s, TEXT, 1.5 * s);
            }
            c.text(self.name(id), x * s, y * s, w * s, h * s, 14.0 * s, on, 0xffffffff, true);
        }
    }

    fn name(&self, id: usize) -> &str {
        match (id, self.page) {
            (CANCEL, _) => tr("Anuluj"),
            (OK, Page::Install) => tr("Zainstaluj"),
            (OK, Page::Remove { .. }) => tr("Odinstaluj"),
            (OK, Page::Removed) => tr("Gotowe"),
            (i, Page::Install) if self.langs[i].0.is_empty() => tr("Bez zmian"),
            (i, Page::Install) => &self.langs[i].0,
            (0, _) => tr("Zostaw"),
            _ => tr("Usuń"),
        }
    }
}

/// The chosen language, which the program already uses; None = cancelled
pub fn choose(folder: &str) -> Option<String> {
    show(Page::Install, folder, false).map(|_| lang::code())
}

/// Consent to uninstall: should the user's files go too; None = cancelled
pub fn remove(admin: bool) -> Option<bool> {
    show(Page::Remove { admin }, "", false)
}

pub fn removed(wiped: bool) {
    show(Page::Removed, "", wiped);
}

fn show(page: Page, folder: &str, wipe: bool) -> Option<bool> {
    let test = cfg!(test) || std::env::args().any(|a| a == "--test");
    unsafe {
        crate::draw::init();
        let module = GetModuleHandleW(None).ok()?;
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module.into(), lpszClassName: w!("DockInstalator"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), hIcon: LoadIconW(Some(module.into()), PCWSTR(1 as _)).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&class);
        let mut p = Window::new(page, folder, wipe, crate::scale(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY)));
        let a = crate::work_area();
        p.at = POINT { x: (a.left + a.right - p.canvas.w) / 2, y: (a.top + a.bottom - p.canvas.h) / 2 + if test { 10_000 } else { 0 } };
        let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_APPWINDOW, class.lpszClassName, &HSTRING::from(tr(p.title())), WS_POPUP | WS_SYSMENU, p.at.x, p.at.y, 1, 1, None, None, Some(module.into()), None).ok()?;
        p.paint();
        p.canvas.show(hwnd, p.at.x, p.at.y);
        WINDOW.with(|c| *c.borrow_mut() = Some(p));
        let _ = ShowWindow(hwnd, if test { SW_SHOWNOACTIVATE } else { SW_SHOW });
        if !test {
            let _ = SetForegroundWindow(hwnd);
        }
        let mut m = MSG::default();
        let mut done = None;
        while done.is_none() && GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            done = WINDOW.with(|c| c.borrow().as_ref().and_then(|p| p.done));
        }
        let _ = DestroyWindow(hwnd);
        let p = WINDOW.with(|c| c.borrow_mut().take())?;
        (done == Some(true)).then_some(p.wipe)
    }
}

/// Changes the window's state and draws it again
fn change(hwnd: HWND, f: impl FnOnce(&mut Window)) {
    WINDOW.with(|c| {
        if let Some(p) = c.borrow_mut().as_mut() {
            f(p);
            p.paint();
            p.canvas.show(hwnd, p.at.x, p.at.y);
            // the language may be different now
            unsafe { let _ = SetWindowTextW(hwnd, &HSTRING::from(tr(p.title()))); }
        }
    });
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let at = |p: &Window| p.hit((lp.0 & 0xffff) as i16 as f32 / p.scale, (lp.0 >> 16 & 0xffff) as i16 as f32 / p.scale);
    match msg {
        WM_MOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            change(hwnd, |p| p.hover = at(p));
        }
        WM_MOUSELEAVE => change(hwnd, |p| p.hover = None),
        WM_LBUTTONUP => change(hwnd, |p| if let Some(id) = at(p) { p.press(id) }),
        WM_KEYDOWN => {
            let back = GetKeyState(VK_SHIFT.0 as i32) < 0;
            change(hwnd, |p| p.key(VIRTUAL_KEY(wp.0 as u16), back));
        }
        WM_CLOSE => change(hwnd, |p| p.done = Some(false)),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The language is shared by the whole process, so changing it would disturb the other tests
    #[test]
    fn windows_in_both_languages() {
        let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "installer::tests::texts_fit_and_buttons_work", "--ignored", "--nocapture"]).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && text.contains("1 passed"), "{text}{}", String::from_utf8_lossy(&out.stderr));
    }

    /// Clicks in a real window, which in tests is below the screen
    fn click(page: Page, buttons: &'static [usize]) -> Option<bool> {
        let main = unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
        let hand = std::thread::spawn(move || unsafe {
            for _ in 0..200 {
                std::thread::sleep(std::time::Duration::from_millis(20));
                let mut last = None;
                while let Ok(h) = FindWindowExW(None, last, w!("DockInstalator"), None) {
                    last = Some(h);
                    let mut pid = 0;
                    GetWindowThreadProcessId(h, Some(&mut pid));
                    if pid != main || !IsWindowVisible(h).as_bool() {
                        continue;
                    }
                    let s = crate::scale(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY));
                    let all = Window::new(page, "", false, s).buttons();
                    for b in buttons {
                        let r = all.iter().find(|a| a.0 == *b).unwrap().1;
                        let (x, y) = (((r.0 + r.2 / 2.0) * s) as isize, ((r.1 + r.3 / 2.0) * s) as isize);
                        let _ = PostMessageW(Some(h), WM_LBUTTONUP, WPARAM(0), LPARAM(y << 16 | x));
                    }
                    return;
                }
            }
        });
        let r = show(page, "", false);
        hand.join().unwrap();
        r
    }

    /// With DOCKO_ZRZUTY set it also saves pictures there
    #[test]
    #[ignore = "started by windows_in_both_languages in a separate process"]
    fn texts_fit_and_buttons_work() {
        crate::draw::init();
        let remove = Page::Remove { admin: true };
        for code in ["en", "pl"] {
            for (name, page, wipe) in [("instalator", Page::Install, false), ("odinstaluj", remove, false), ("odinstaluj-wszystko", remove, true), ("koniec", Page::Removed, false), ("koniec-wszystko", Page::Removed, true)] {
                let p = Window::new(page, r"C:\Program Files\Docko", wipe, 1.5);
                lang::set(code);
                p.paint();
                for (id, r) in p.buttons() {
                    assert!(p.canvas.text(p.name(id), 0.0, 0.0, 900.0, 60.0, 21.0, true, 0, false) < (r.2 - 12.0) * 1.5, "{code} {id}");
                }
                let (head, main, rest) = p.texts();
                for t in rest.into_iter().chain([head, main]) {
                    assert!(p.canvas.text(tr(t), 0.0, 0.0, 2000.0, 60.0, 21.0, false, 0, false) < (W - 48.0) * 1.5, "{code} {t}");
                }
                if let Ok(d) = std::env::var("DOCKO_ZRZUTY") {
                    p.canvas.save_png(&format!("{d}/{name}-{code}.png"));
                }
            }
        }
        lang::set("en");
        let mut p = Window::new(Page::Install, "", false, 1.5);
        p.press(1);
        assert_eq!((lang::code().as_str(), p.done), ("pl", None));
        p.focus = 0;
        p.key(VK_RIGHT, false);
        assert_eq!(p.focus, 1);
        p.key(VK_TAB, true);
        p.key(VK_TAB, true);
        assert_eq!(p.focus, OK);
        p.key(VK_RETURN, false);
        assert_eq!(p.done, Some(true));
        p.key(VK_ESCAPE, false);
        assert_eq!(p.done, Some(false));
        // without choosing anything the files stay, and Enter cancels
        let mut p = Window::new(remove, "", false, 1.5);
        p.key(VK_RETURN, false);
        assert_eq!((p.done, p.wipe), (Some(false), false));
        assert_eq!((click(remove, &[OK]), click(remove, &[1, OK]), click(remove, &[1, 0, OK])), (Some(false), Some(true), Some(false)));
        assert_eq!((click(remove, &[1, CANCEL]), click(Page::Removed, &[OK])), (None, Some(false)));
    }
}

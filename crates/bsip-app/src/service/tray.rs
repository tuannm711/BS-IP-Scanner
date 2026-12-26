//! The icon in the corner of the screen. It runs as the user from sign-in on, shows the state of
//! the service, and shows its notices, which a service cannot do itself.

use super::glance::{pauses, Glance};
use super::install;
use super::toast::{self, Wish, APP_ID, SCHEME};
use crate::i18n::{now, set_english, tr};
use crate::settings::Settings;
use crate::{logo, trf, wide, DATA_FILE, NAME};
use bsip_core::store::{Notice, Owner, State, Store, StoreError};
use std::cell::{Cell, RefCell};
use std::io;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegDeleteTreeW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_NONE, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "BSIPScannerTray";
const CLICKED: u32 = WM_APP + 1;
/// The time in a text like "12 minutes" gets old even when nothing happens.
const REFRESH: Duration = Duration::from_secs(30);

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const APP: &str = "Software\\Classes\\AppUserModelId";
const CLASSES: &str = "Software\\Classes";

/// The setting that tells the window which screen to show.
pub const GO: &str = "go";

const OPEN: usize = 1;
const SCAN: usize = 2;
const SETUP: usize = 3;
const GO_ON: usize = 4;
const LEAVE: usize = 5;
const PAUSE: usize = 10;

struct Tray {
    store: Store,
    window: HWND,
    version: Option<i64>,
    read: Option<Instant>,
    glance: Glance,
    /// The icon that Windows shows now, and its picture.
    shown: Option<(HICON, Glance)>,
    wanted: bool,
}

thread_local! {
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
    /// A question is on the screen; a second menu would ask it twice.
    static IS_ASKING: Cell<bool> = const { Cell::new(false) };
}

fn open_store() -> Option<Store> {
    let path = install::home()?.join(DATA_FILE);
    path.exists().then(|| Store::open_as(&path, Owner::Tray).ok()).flatten()
}

fn find() -> HWND {
    // SAFETY: the name ends with 0.
    unsafe { FindWindowW(wide(CLASS).as_ptr(), null()) }
}

/// Runs until the user signs out, or monitoring is turned off.
pub fn run() {
    if !find().is_null() {
        return;
    }
    let Some(store) = open_store() else { return };
    let class = wide(CLASS);
    // SAFETY: the usual loop of a window that nobody sees. Texts end with 0 and live long enough.
    unsafe {
        let module = GetModuleHandleW(null());
        let mut kind: WNDCLASSW = std::mem::zeroed();
        kind.lpfnWndProc = Some(on_message);
        kind.hInstance = module;
        kind.lpszClassName = class.as_ptr();
        RegisterClassW(&kind);
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            // Not the name of the app: the real window is looked for by that.
            class.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if window.is_null() {
            return;
        }
        let tray = Tray {
            store,
            window,
            version: None,
            read: None,
            glance: Glance::default(),
            shown: None,
            wanted: true,
        };
        TRAY.with(|t| *t.borrow_mut() = Some(tray));
        SetTimer(window, 1, 1_000, None);
        tick();
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// Windows can call this again while it runs, for example under an open menu, so nothing may be
/// borrowed while Windows shows something.
unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    match message {
        WM_TIMER => tick(),
        CLICKED if IS_ASKING.get() => {}
        CLICKED => match l as u32 {
            WM_LBUTTONUP => with(|t| open(&t.store, Wish::Monitor.code())),
            WM_RBUTTONUP | WM_CONTEXTMENU => menu(window),
            _ => {}
        },
        WM_DESTROY => {
            with(Tray::hide);
            TRAY.with(|t| t.borrow_mut().take());
            PostQuitMessage(0);
        }
        // The taskbar was started again and has forgotten all icons.
        _ if message == RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) => with(|t| {
            t.hide();
            t.show();
        }),
        _ => return DefWindowProcW(window, message, w, l),
    }
    0
}

fn with(work: impl FnOnce(&mut Tray)) {
    TRAY.with(|t| {
        if let Ok(mut tray) = t.try_borrow_mut() {
            if let Some(tray) = tray.as_mut() {
                work(tray);
            }
        }
    });
}

fn tick() {
    let mut is_over = false;
    // The data is gone when monitoring was turned off.
    with(|t| is_over = t.tick().is_err() && open_store().is_none());
    if is_over {
        let window = find();
        // SAFETY: a window of this thread.
        unsafe { DestroyWindow(window) };
    }
}

impl Tray {
    fn tick(&mut self) -> Result<(), StoreError> {
        let version = self.store.data_version()?;
        let is_old = self.read.is_none_or(|t| t.elapsed() > REFRESH);
        if self.version == Some(version) && !is_old {
            return Ok(());
        }
        let settings = Settings::load(|key| self.store.setting(key).ok().flatten());
        set_english(settings.english);
        self.wanted = settings.tray;
        self.glance = Glance::read(&self.store, now())?;
        (self.version, self.read) = (Some(version), Some(Instant::now()));
        self.show();
        let word = self.store.service()?.word;
        for notice in self.store.notices_to_show(now())? {
            if !toast::show(&notice, &word, &pictures()) {
                self.balloon(&notice);
            }
            self.store.notice_shown(notice.id)?;
        }
        Ok(())
    }

    fn data(&self) -> NOTIFYICONDATAW {
        // SAFETY: a structure of numbers and texts, for which 0 means nothing.
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = self.window;
        data.uID = 1;
        data
    }

    /// Brings the icon to what is known, or takes it away when the user does not want it.
    fn show(&mut self) {
        if !self.wanted {
            return self.hide();
        }
        if self.shown.as_ref().is_some_and(|(_, g)| *g == self.glance) {
            return;
        }
        let icon = icon(&self.glance);
        let mut data = self.data();
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = CLICKED;
        data.hIcon = icon;
        let mut tip = format!("{}: {}", self.glance.site, self.glance.title);
        if !self.glance.about.is_empty() {
            tip = format!("{tip}\n{}", self.glance.about);
        }
        put(&mut data.szTip, &tip);
        let old = self.shown.take();
        let what = if old.is_some() { NIM_MODIFY } else { NIM_ADD };
        // SAFETY: the structure is complete, and an icon is destroyed when Windows has another.
        unsafe {
            if Shell_NotifyIconW(what, &data) != 0 {
                self.shown = Some((icon, self.glance.clone()));
            } else {
                // The taskbar may not be there yet; the next round tries again.
                self.version = None;
                DestroyIcon(icon);
            }
            if let Some((old, _)) = old {
                DestroyIcon(old);
            }
        }
    }

    fn hide(&mut self) {
        if let Some((icon, _)) = self.shown.take() {
            // SAFETY: as above.
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &self.data());
                DestroyIcon(icon);
            }
        }
    }

    /// The old kind of notice, without buttons, for when the new one does not work.
    /// It hangs on the icon, so a hidden icon comes back until the next look at the data.
    fn balloon(&mut self, notice: &Notice) {
        if self.shown.is_none() {
            self.wanted = true;
            self.show();
        }
        let mut data = self.data();
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_NONE;
        put(&mut data.szInfoTitle, &notice.title);
        put(&mut data.szInfo, &notice.body);
        // SAFETY: the structure is complete.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }
}

/// Copies as much of a text as fits, with a 0 at the end, and never half a letter.
fn put(into: &mut [u16], text: &str) {
    let mut at = 0;
    for c in text.chars() {
        let mut units = [0; 2];
        let units = c.encode_utf16(&mut units);
        if at + units.len() >= into.len() {
            break;
        }
        into[at..at + units.len()].copy_from_slice(units);
        at += units.len();
    }
    into[at] = 0;
}

/// The logo, with a dot when something is wrong (red) or nothing is measured (grey).
fn icon(glance: &Glance) -> HICON {
    // SAFETY: only a number is asked for.
    let n = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 64) as usize;
    let dot = match glance {
        g if g.is_bad => Some([0xE8, 0x36, 0x5A]),
        g if g.state != State::Running => Some([0x8B, 0x8F, 0xB0]),
        _ => None,
    };
    let bytes = resource(n, &picture(n, dot));
    // SAFETY: the bytes are an icon of this size, as it is in an exe.
    unsafe {
        let (len, size) = (bytes.len() as u32, n as i32);
        CreateIconFromResourceEx(bytes.as_ptr(), len, 1, 0x0003_0000, size, size, 0)
    }
}

fn picture(n: usize, dot: Option<[u8; 3]>) -> Vec<u8> {
    let mut rgba = logo::paint(n);
    let Some(color) = dot else { return rgba };
    let (size, r) = (n as f32, n as f32 * 0.24);
    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i % n) as f32 + 0.5, (i / n) as f32 + 0.5);
        let away = (x - (size - r)).hypot(y - (size - r));
        // A white ring keeps the dot apart from the violet.
        if away <= r {
            let is_ring = away > r * 0.78;
            let [red, green, blue] = if is_ring { [255; 3] } else { color };
            *pixel = [red, green, blue, 255];
        }
    }
    rgba
}

/// A picture as icons have it in an exe: lines from the bottom to the top, and an empty mask.
fn resource(n: usize, rgba: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for value in [40, n as u32, 2 * n as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        out.extend(value.to_le_bytes());
    }
    for line in rgba.chunks_exact(n * 4).rev() {
        out.extend(line.as_chunks::<4>().0.iter().flat_map(|[r, g, b, a]| [*b, *g, *r, *a]));
    }
    out.resize(out.len() + n.div_ceil(32) * 4 * n, 0);
    out
}

fn menu(window: HWND) {
    let mut glance = Glance::default();
    with(|t| glance = t.glance.clone());
    let pauses = pauses(now());
    // SAFETY: menus are destroyed at the end; texts are copied by Windows.
    let chosen = unsafe {
        let (menu, choices) = (CreatePopupMenu(), CreatePopupMenu());
        let add = |menu, flags, id: usize, text: &str| {
            // An "&" would underline the next letter.
            AppendMenuW(menu, flags, id, wide(&text.replace('&', "&&")).as_ptr());
        };
        add(menu, MF_GRAYED, 0, &format!("{}: {}", glance.site, glance.title));
        if !glance.about.is_empty() {
            add(menu, MF_GRAYED, 0, &glance.about);
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(menu, MF_STRING, OPEN, tr("Mở BS IP Scanner", "Open BS IP Scanner"));
        let scan = if glance.state == State::Running { MF_STRING } else { MF_GRAYED };
        add(menu, scan, SCAN, tr("Quét ngay", "Scan now"));
        if glance.state == State::Paused {
            add(menu, MF_STRING, GO_ON, tr("Chạy lại", "Resume"));
        } else {
            for (i, (text, _)) in pauses.iter().enumerate() {
                add(choices, MF_STRING, PAUSE + i, text);
            }
            add(menu, MF_POPUP, choices as usize, tr("Tạm dừng", "Pause"));
        }
        add(menu, MF_STRING, SETUP, tr("Thiết lập giám sát", "Monitoring settings"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(menu, MF_STRING, LEAVE, tr("Thoát", "Exit"));
        SetMenuDefaultItem(menu, OPEN as u32, 0);
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        // Without this the menu stays when the user clicks somewhere else.
        SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, 0, window, null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        if glance.state == State::Paused {
            DestroyMenu(choices);
        }
        chosen as usize
    };
    if chosen == LEAVE {
        return leave(window);
    }
    with(|t| {
        // The service looks at the database every second; when it does not run, nothing happens.
        let _ = match chosen {
            OPEN => return open(&t.store, Wish::Monitor.code()),
            SETUP => return open(&t.store, "setup"),
            SCAN => t.store.want_scan(),
            GO_ON => t.store.pause(0),
            n if (PAUSE..PAUSE + pauses.len()).contains(&n) => {
                t.store.pause(pauses[n - PAUSE].1)
            }
            _ => return,
        };
        t.version = None;
    });
}

/// Ends everything that runs: the service, the window and this icon. Nothing is taken out, so
/// Windows starts the service and the icon again with the computer.
fn leave(window: HWND) {
    let title = tr("Thoát BS IP Scanner", "Exit BS IP Scanner");
    let text = tr(
        "Dừng giám sát và thoát hẳn?\n\nSẽ không có cảnh báo nào cho đến khi máy khởi động lại, \
         hoặc bạn mở phần mềm, vào Giám sát và bấm Khởi động lại. Dữ liệu và lịch sử vẫn còn.",
        "Stop monitoring and exit?\n\nThere will be no notices until the computer starts again, \
         or you open the app, go to Monitoring and press Restart. Data and history stay.",
    );
    if ask(title, text, MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }
    // Stopping can take some seconds. The icon goes first, to show that the click counted.
    with(Tray::hide);
    if let Err(e) = install::stop() {
        with(|t| t.version = None);
        let text = trf!("Dịch vụ không dừng: {}", "The service does not stop: {}", e);
        ask(title, &text, MB_ICONERROR);
        return;
    }
    let app = crate::running_window();
    // SAFETY: a message to the window of the app, which asks about unsaved changes as always,
    // and the end of a window of this thread.
    unsafe {
        if !app.is_null() {
            PostMessageW(app, WM_CLOSE, 0, 0);
        }
        DestroyWindow(window);
    }
}

fn ask(title: &str, text: &str, kind: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    IS_ASKING.set(true);
    let flags = kind | MB_SETFOREGROUND | MB_TOPMOST;
    // SAFETY: both texts end with 0 and live until the call returns.
    let answer =
        unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide(title).as_ptr(), flags) };
    IS_ASKING.set(false);
    answer
}

/// Opens the window, or brings the open one to the front, at a screen.
fn open(store: &Store, screen: &str) {
    let _ = store.set_setting(GO, screen);
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).spawn();
    }
}

/// A button of a notice was clicked.
pub fn follow(link: &str) {
    let Some(store) = open_store() else { return };
    let Ok(service) = store.service() else { return };
    match Wish::from_link(link, &service.word) {
        Some(Wish::Silence) => drop(store.silence(now() + 3_600)),
        Some(wish) => open(&store, wish.code()),
        None => {}
    }
}

/// Pictures of notices are the user's own; the shared folder is for the data.
fn pictures() -> PathBuf {
    crate::own_folder().join("pictures")
}

fn write(key: &str, name: Option<&str>, value: &str) -> io::Result<()> {
    let (key, name) = (wide(key), name.map(wide));
    let value = wide(value);
    let mut open: HKEY = null_mut();
    // SAFETY: texts end with 0, the length is in bytes, and the key is closed.
    let error = unsafe {
        let made = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            null(),
            &mut open,
            null_mut(),
        );
        if made != 0 {
            made
        } else {
            let name = name.as_ref().map_or(null(), |n| n.as_ptr());
            let len = value.len() as u32 * 2;
            let set = RegSetValueExW(open, name, 0, REG_SZ, value.as_ptr().cast(), len);
            RegCloseKey(open);
            set
        }
    };
    if error == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(error as i32))
    }
}

/// Enters the icon for every sign-in and starts it, or takes everything back.
pub fn set(on: bool) -> io::Result<()> {
    let app = format!("{APP}\\{APP_ID}");
    let scheme = format!("{CLASSES}\\{SCHEME}");
    if !on {
        // SAFETY: texts end with 0; what is not there needs no deleting.
        unsafe {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide(NAME).as_ptr());
            RegDeleteTreeW(HKEY_CURRENT_USER, wide(&app).as_ptr());
            RegDeleteTreeW(HKEY_CURRENT_USER, wide(&scheme).as_ptr());
            let window = find();
            if !window.is_null() {
                PostMessageW(window, WM_CLOSE, 0, 0);
            }
        }
        let end = Instant::now() + Duration::from_secs(5);
        while !find().is_null() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
        // The process needs a moment after its window to let go of the data.
        std::thread::sleep(Duration::from_millis(300));
        let _ = std::fs::remove_dir_all(pictures());
        return Ok(());
    }
    let exe = install::exe().ok_or(io::ErrorKind::NotFound)?;
    let shown = exe.display();
    write(RUN, Some(NAME), &format!("\"{shown}\" --tray"))?;
    write(&app, Some("DisplayName"), NAME)?;
    if let Some(picture) = toast::app_picture(&pictures()) {
        write(&app, Some("IconUri"), &picture.to_string_lossy())?;
    }
    write(&scheme, None, &format!("URL:{NAME}"))?;
    write(&scheme, Some("URL Protocol"), "")?;
    let command = format!("{scheme}\\shell\\open\\command");
    write(&command, None, &format!("\"{shown}\" --link \"%1\""))?;
    if find().is_null() {
        Command::new(exe).arg("--tray").spawn()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_texts_are_cut_between_letters() {
        let mut small = [1u16; 5];
        put(&mut small, "ab😀cd");
        assert_eq!(small, [97, 98, 0xD83D, 0xDE00, 0]);
        let mut small = [1u16; 4];
        put(&mut small, "ab😀cd");
        assert_eq!(small[..3], [97, 98, 0]);
    }

    #[test]
    fn windows_takes_the_icon() {
        for (is_bad, state) in [(true, State::Running), (false, State::Paused)] {
            let made = icon(&Glance { is_bad, state, ..Glance::default() });
            assert!(!made.is_null());
            // SAFETY: made above.
            unsafe { DestroyIcon(made) };
        }
        let plain = picture(32, None);
        assert_ne!(plain, picture(32, Some([255, 0, 0])));
        assert_eq!(resource(32, &plain).len(), 40 + 32 * 32 * 4 + 4 * 32);
    }
}

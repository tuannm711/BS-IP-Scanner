#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! BS IP Scanner, the window. The engine is in `bsip-core`.

mod advice;
mod app;
mod attach;
mod book;
mod checking;
mod clip;
mod com;
#[cfg(debug_assertions)]
mod demo;
#[cfg(debug_assertions)]
mod demo_gear;
#[cfg(debug_assertions)]
mod demo_guard;
#[cfg(any(test, debug_assertions))]
mod demo_rate;
mod flaws;
mod i18n;
mod icons;
mod infra;
mod issues;
mod json;
mod logo;
mod measure;
mod model;
mod network;
mod news;
mod open;
mod plate;
mod png;
mod print;
mod rating;
mod reading;
mod registry;
mod run;
mod save;
mod screens;
mod searching;
mod service;
mod settings;
mod setup;
mod sheet;
mod shield;
mod shortcut;
#[cfg(debug_assertions)]
mod shot;
mod theme;
mod titlebar;
mod update;
mod watching;
mod words;
mod worker;

use eframe::egui;
use service::Start;
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::Arc;

pub const NAME: &str = "BS IP Scanner";
pub const DATA_FILE: &str = "bs-ip-scanner.db";
/// Held open by the window, so that there is only one.
pub const LOCK_FILE: &str = "running.lock";

/// The folder of this user. The file that keeps a second window away is always here.
pub fn own_folder() -> PathBuf {
    if let Some(folder) = std::env::var_os("BSIP_DATA_DIR") {
        return folder.into();
    }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(NAME)
}

/// Where the data is: with monitoring in the folder that the service can read as well.
fn data_folder() -> PathBuf {
    let own = own_folder();
    if std::env::var_os("BSIP_DATA_DIR").is_some() {
        return own;
    }
    service::control::Control::shared(&service::install::Windows).unwrap_or(own)
}

/// Holds a file that only one program can have open. None when the app already runs.
pub fn lock(folder: &std::path::Path) -> Option<std::fs::File> {
    let _ = std::fs::create_dir_all(folder);
    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(false).write(true).share_mode(0);
    match options.open(folder.join(LOCK_FILE)) {
        Ok(file) => Some(file),
        Err(e) if e.raw_os_error() == Some(32) => None,
        // The database will tell what is wrong with the folder.
        Err(_) => std::fs::File::open("NUL").ok(),
    }
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The window of the app, or null when none is open.
pub fn running_window() -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
    // SAFETY: the title is a string that ends with 0.
    unsafe { FindWindowW(std::ptr::null(), wide(NAME).as_ptr()) }
}

fn show_running_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetForegroundWindow, ShowWindow, SW_RESTORE,
    };
    let window = running_window();
    // SAFETY: the calls accept any handle.
    unsafe {
        if !window.is_null() {
            ShowWindow(window, SW_RESTORE);
            SetForegroundWindow(window);
        }
    }
}

/// Asks the window of the app to close, and holds its file then. None when it stays open, because
/// it asks the user something.
pub fn close_window(own: &std::path::Path) -> Option<std::fs::File> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    if let Some(lock) = lock(own) {
        return Some(lock);
    }
    // With a data folder that somebody chose, the window that is found may be another one.
    let window = running_window();
    if window.is_null() || std::env::var_os("BSIP_DATA_DIR").is_some() {
        return None;
    }
    // SAFETY: a message to a window; it does no harm when that has gone.
    unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
    for _ in 0..50 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if let Some(lock) = lock(own) {
            return Some(lock);
        }
    }
    show_running_window();
    None
}

/// A message without our own window, for when that cannot be opened.
fn message(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};
    // SAFETY: both strings end with 0 and live until the call returns.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(text).as_ptr(),
            wide(NAME).as_ptr(),
            MB_ICONERROR,
        );
    }
}

fn window_icon() -> egui::IconData {
    egui::IconData { rgba: logo::paint(64), width: 64, height: 64 }
}

fn main() -> eframe::Result<()> {
    match Start::from_args(std::env::args().skip(1)) {
        Start::Window => return start(true),
        Start::Here => return start(false),
        Start::Uninstall => return uninstall(),
        Start::Service => service::host::run(),
        Start::Tray => service::tray::run(),
        Start::Link(link) => service::tray::follow(&link),
        Start::Check(copy) => std::process::exit(update::try_copy(copy.as_ref())),
        Start::Install(user) => std::process::exit(service::install::help(Some(&user))),
        Start::Remove => std::process::exit(service::install::help(None)),
    }
    Ok(())
}

/// Windows, the network and the internet, or their stand-ins in a demonstration.
#[cfg_attr(not(debug_assertions), allow(unused_variables))]
fn outside(folder: &std::path::Path) -> worker::Outside {
    #[allow(unused_mut)]
    let mut network: Arc<dyn network::Network> = Arc::new(network::WindowsNetwork);
    #[allow(unused_mut)]
    let mut control: Arc<dyn service::control::Control> =
        match std::env::var_os("BSIP_DATA_DIR") {
            Some(_) => Arc::new(service::control::Never),
            None => Arc::new(service::install::Windows),
        };
    #[allow(unused_mut)]
    let mut post: Arc<dyn service::watch::Post> = Arc::new(service::telegram::Telegram);
    #[allow(unused_mut)]
    let mut shop: Arc<dyn update::Shop> = Arc::new(update::GitHub);
    #[allow(unused_mut)]
    let mut place: Arc<dyn setup::Place> = Arc::new(setup::Windows);
    #[cfg(debug_assertions)]
    if let Some(demo) = demo::from_env(folder) {
        network = Arc::new(demo);
        control = Arc::new(demo::Windows::new(folder.join("shared")));
        post = Arc::new(demo::Nowhere);
        place = demo::place(folder);
        // A trial of the installation tries the new exe for real.
        if std::env::var("BSIP_DEMO_SETUP").as_deref() != Ok("trial") {
            let shelf = update::made_up::Shelf::new(folder);
            let has_old = std::env::var("BSIP_DEMO").is_ok_and(|kind| kind != "new");
            demo_guard::stock(&shelf, folder, has_old);
            shop = Arc::new(shelf);
        }
    }
    worker::Outside { network, control, post, shop, place, own: own_folder() }
}

/// Opens the app. When it is installed, the installed one comes first: the data belongs to the
/// newest version, and an older one must not even open it.
fn start(looks_around: bool) -> eframe::Result<()> {
    let folder = data_folder();
    let outside = outside(&folder);
    let place = outside.place.clone();
    let meeting = match looks_around {
        true => setup::meet(place.as_ref()),
        false => setup::Meeting::Alone,
    };
    let result = match meeting {
        setup::Meeting::Same(exe) if place.start(&exe, Some(setup::HERE)).is_ok() => Ok(()),
        meeting => match screens::setup::Met::new(meeting, &outside, folder.clone()) {
            Some(met) => {
                let title = ("Mở BS IP Scanner", "Open BS IP Scanner");
                screens::setup::open(title, &folder, met)
            }
            None => window(folder, outside),
        },
    };
    if let Err(e) = &result {
        message(&e.to_string());
    }
    if update::RESTART.load(std::sync::atomic::Ordering::Relaxed) {
        update::start_again();
    } else if let Some((exe, argument)) = setup::next() {
        if let Err(e) = place.start(&exe, argument) {
            message(&e.to_string());
        }
    }
    result
}

fn uninstall() -> eframe::Result<()> {
    let folder = data_folder();
    let worker::Outside { place, control, own, .. } = outside(&folder);
    let title = ("Gỡ BS IP Scanner", "Remove BS IP Scanner");
    let gone = screens::setup::Gone::new(setup::Remover { place: place.clone(), control, own });
    let result = screens::setup::open(title, &folder, gone);
    if let Err(e) = &result {
        message(&e.to_string());
    }
    if let Some((exe, argument)) = setup::next() {
        let _ = place.start(&exe, argument);
    }
    result
}

/// The window of the app, until it is closed.
fn window(folder: PathBuf, outside: worker::Outside) -> eframe::Result<()> {
    let Some(_lock) = lock(&outside.own) else {
        show_running_window();
        return Ok(());
    };
    let viewport = egui::ViewportBuilder::default()
        .with_title(NAME)
        .with_decorations(false)
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([1100.0, 680.0])
        .with_icon(window_icon());
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    eframe::run_native(
        NAME,
        options,
        Box::new(|cc| {
            Ok(match app::App::new(cc, folder.clone(), outside) {
                Ok(app) => Box::new(app) as Box<dyn eframe::App>,
                Err(text) => Box::new(screens::dialogs::Broken::new(text, folder)),
            })
        }),
    )
}

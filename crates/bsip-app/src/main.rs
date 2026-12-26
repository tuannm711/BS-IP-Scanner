#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! BS IP Scanner, the window. The engine is in `bsip-core`.

mod advice;
mod app;
mod attach;
mod book;
mod checking;
mod clip;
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
mod run;
mod save;
mod screens;
mod searching;
mod service;
mod settings;
mod sheet;
mod shield;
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
    let can_write = |folder: &PathBuf| {
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).open(folder.join(DATA_FILE)).is_ok()
    };
    let shared = service::install::home().filter(|h| service::install::is_ours(h));
    shared.filter(can_write).unwrap_or(own)
}

/// Holds a file that only one program can have open. None when the app already runs.
fn lock(folder: &std::path::Path) -> Option<std::fs::File> {
    let _ = std::fs::create_dir_all(folder);
    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(false).write(true).share_mode(0);
    match options.open(folder.join("running.lock")) {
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
        Start::Window => return window(),
        Start::Service => service::host::run(),
        Start::Tray => service::tray::run(),
        Start::Link(link) => service::tray::follow(&link),
        Start::Check(copy) => std::process::exit(update::try_copy(copy.as_ref())),
        Start::Install(user) => std::process::exit(service::install::help(Some(&user))),
        Start::Remove => std::process::exit(service::install::help(None)),
    }
    Ok(())
}

fn window() -> eframe::Result<()> {
    let Some(lock) = lock(&own_folder()) else {
        show_running_window();
        return Ok(());
    };
    let folder = data_folder();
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
    #[cfg(debug_assertions)]
    if let Some(demo) = demo::from_env(&folder) {
        network = Arc::new(demo);
        control = Arc::new(demo::Windows::new(folder.join("shared")));
        post = Arc::new(demo::Nowhere);
        let shelf = update::made_up::Shelf::new(&folder);
        let has_old = std::env::var("BSIP_DEMO").is_ok_and(|kind| kind != "new");
        demo_guard::stock(&shelf, &folder, has_old);
        shop = Arc::new(shelf);
    }
    let outside = worker::Outside { network, control, post, shop, own: own_folder() };
    let viewport = egui::ViewportBuilder::default()
        .with_title(NAME)
        .with_decorations(false)
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([1100.0, 680.0])
        .with_icon(window_icon());
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    let result = eframe::run_native(
        NAME,
        options,
        Box::new(|cc| {
            Ok(match app::App::new(cc, folder.clone(), outside) {
                Ok(app) => Box::new(app) as Box<dyn eframe::App>,
                Err(text) => Box::new(screens::dialogs::Broken::new(text, folder)),
            })
        }),
    );
    if let Err(e) = &result {
        message(&e.to_string());
    }
    // The next one needs the file that only one program can have.
    drop(lock);
    if update::RESTART.load(std::sync::atomic::Ordering::Relaxed) {
        update::start_again();
    }
    result
}

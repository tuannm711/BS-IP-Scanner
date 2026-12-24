#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! BS IP Scanner, the window. The engine is in `bsip-core`.

mod app;
mod attach;
mod book;
mod clip;
#[cfg(debug_assertions)]
mod demo;
mod i18n;
mod icons;
mod logo;
mod measure;
mod model;
mod network;
mod open;
mod print;
mod run;
mod save;
mod screens;
mod service;
mod settings;
mod sheet;
#[cfg(debug_assertions)]
mod shot;
mod theme;
mod titlebar;
mod words;
mod worker;

use eframe::egui;
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::Arc;

pub const NAME: &str = "BS IP Scanner";
pub const DATA_FILE: &str = "bs-ip-scanner.db";

fn data_folder() -> PathBuf {
    if let Some(folder) = std::env::var_os("BSIP_DATA_DIR") {
        return folder.into();
    }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(NAME)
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

fn show_running_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };
    // SAFETY: the title is a string that ends with 0, and the other calls accept any handle.
    unsafe {
        let window = FindWindowW(std::ptr::null(), wide(NAME).as_ptr());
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
    let folder = data_folder();
    let Some(_lock) = lock(&folder) else {
        show_running_window();
        return Ok(());
    };
    #[allow(unused_mut)]
    let mut network: Arc<dyn network::Network> = Arc::new(network::WindowsNetwork);
    #[cfg(debug_assertions)]
    if let Some(demo) = demo::from_env(&folder) {
        network = Arc::new(demo);
    }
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
            Ok(match app::App::new(cc, folder.clone(), network) {
                Ok(app) => Box::new(app) as Box<dyn eframe::App>,
                Err(text) => Box::new(screens::dialogs::Broken::new(text, folder)),
            })
        }),
    );
    if let Err(e) = &result {
        message(&e.to_string());
    }
    result
}

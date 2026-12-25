//! The process that Windows starts as the background service.

use super::log::Log;
use super::telegram::Telegram;
use super::watch::{Outside, Service};
use super::install;
use super::secret::{self, Purpose};
use crate::i18n::{now, tr};
use crate::network::WindowsNetwork;
use crate::{trf, wide, DATA_FILE};
use bsip_core::store::{Owner, Store};
use std::ffi::c_void;
use std::path::Path;
use std::ptr::null;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, OnceLock};
use windows_sys::core::PWSTR;
use windows_sys::Win32::Foundation::{ERROR_CALL_NOT_IMPLEMENTED, NO_ERROR};
use windows_sys::Win32::System::Services::{
    RegisterServiceCtrlHandlerExW, SetServiceStatus, StartServiceCtrlDispatcherW,
    SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP, SERVICE_CONTROL_INTERROGATE,
    SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP, SERVICE_RUNNING, SERVICE_STATUS,
    SERVICE_STATUS_HANDLE, SERVICE_STOPPED, SERVICE_STOP_PENDING, SERVICE_TABLE_ENTRYW,
    SERVICE_WIN32_OWN_PROCESS,
};

/// How long the service may take to save a running scan.
const STOP_MS: u32 = 25_000;

static STOP: OnceLock<Sender<()>> = OnceLock::new();
/// The connection to Windows, for the handler, which runs on another thread.
static HANDLE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// Runs until Windows stops the service. Does nothing when a user starts it by hand.
pub fn run() {
    let mut name = wide(install::SERVICE);
    let end = SERVICE_TABLE_ENTRYW { lpServiceName: std::ptr::null_mut(), lpServiceProc: None };
    let own =
        SERVICE_TABLE_ENTRYW { lpServiceName: name.as_mut_ptr(), lpServiceProc: Some(main) };
    // SAFETY: the table ends with an empty entry and lives until the call returns, which is when
    // the service has stopped.
    unsafe { StartServiceCtrlDispatcherW([own, end].as_ptr()) };
}

fn report(handle: SERVICE_STATUS_HANDLE, state: u32) {
    let running = state == SERVICE_RUNNING;
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if running { SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN } else { 0 },
        dwWin32ExitCode: NO_ERROR,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: if state == SERVICE_STOP_PENDING { STOP_MS } else { 0 },
    };
    // SAFETY: the handle came from Windows and the status is read during the call.
    unsafe { SetServiceStatus(handle, &status) };
}

unsafe extern "system" fn handler(what: u32, _: u32, _: *mut c_void, _: *mut c_void) -> u32 {
    match what {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            report(HANDLE.load(Ordering::Acquire), SERVICE_STOP_PENDING);
            if let Some(stop) = STOP.get() {
                let _ = stop.send(());
            }
            NO_ERROR
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR,
        _ => ERROR_CALL_NOT_IMPLEMENTED,
    }
}

unsafe extern "system" fn main(_: u32, _: *mut PWSTR) {
    let (tx, rx) = channel();
    let _ = STOP.set(tx);
    let name = wide(install::SERVICE);
    let handle = RegisterServiceCtrlHandlerExW(name.as_ptr(), Some(handler), null());
    if handle.is_null() {
        return;
    }
    HANDLE.store(handle, Ordering::Release);
    report(handle, SERVICE_RUNNING);
    if let Some(home) = install::home() {
        work(&home, &rx);
    }
    report(handle, SERVICE_STOPPED);
}

fn work(home: &Path, stop: &Receiver<()>) {
    let path = home.join(DATA_FILE);
    // The window brings the data. An empty database here would hide the one of the user.
    if !path.exists() {
        return;
    }
    let log = Log::new(home);
    let store = Store::open_as(&path, Owner::Service);
    let outside = Outside {
        network: Arc::new(WindowsNetwork),
        post: Arc::new(Telegram),
        reveal: |sealed| secret::reveal(Purpose::Telegram, sealed),
        shop: Arc::new(crate::update::GitHub),
        folder: home.into(),
    };
    let service = store.and_then(|s| Service::new(s, outside, log.clone(), now()));
    match service {
        Ok(service) => service.run(stop),
        Err(e) => {
            let text = tr("Không mở được dữ liệu", "The data cannot be opened");
            log.write(&trf!("{}: {}", "{}: {}", text, e));
        }
    }
}

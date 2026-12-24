//! Passwords in the clipboard: marked so that Windows does not remember them, and removed again.

use crate::wide;
use std::ptr::null_mut;
use std::time::Instant;
use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

const UNICODE_TEXT: u32 = 13;

/// A password that is in the clipboard now.
#[derive(Debug, Clone)]
pub struct Clip {
    /// Changes whenever a program puts something into the clipboard.
    number: u32,
    pub until: Instant,
    pub name: String,
}

impl Clip {
    /// Whether the clipboard still holds what the app put there.
    pub fn is_ours(&self) -> bool {
        // SAFETY: the call has no parameters.
        self.number != 0 && unsafe { GetClipboardSequenceNumber() } == self.number
    }

    /// Removes the password, but nothing that was copied after it.
    pub fn clear(&self) {
        if !self.is_ours() {
            return;
        }
        // SAFETY: the clipboard is closed when it was opened.
        unsafe {
            if open(null_mut()) {
                EmptyClipboard();
                CloseClipboard();
            }
        }
    }
}

/// Another program may have the clipboard open for a moment.
///
/// # Safety
/// `window` is a window of this thread or null.
unsafe fn open(window: HWND) -> bool {
    (0..10).any(|n| {
        std::thread::sleep(std::time::Duration::from_millis(n));
        OpenClipboard(window) != 0
    })
}

/// # Safety
/// The clipboard is open.
unsafe fn put(format: u32, bytes: &[u8]) -> bool {
    let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1));
    let target = if memory.is_null() { null_mut() } else { GlobalLock(memory) };
    if target.is_null() {
        return false;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), target.cast(), bytes.len());
    GlobalUnlock(memory);
    // The clipboard owns the memory from here on, unless this fails.
    if SetClipboardData(format, memory).is_null() {
        GlobalFree(memory);
        return false;
    }
    true
}

/// Copies a password. Windows keeps it out of its history and of the clipboard in the cloud.
pub fn copy_secret(window: HWND, text: &str, name: &str, until: Instant) -> Option<Clip> {
    let utf16 = zeroize::Zeroizing::new(wide(text));
    let bytes: Vec<u8> = utf16.iter().flat_map(|c| c.to_le_bytes()).collect();
    let bytes = zeroize::Zeroizing::new(bytes);
    // SAFETY: the clipboard is opened first and always closed again.
    let done = unsafe {
        if !open(window) {
            return None;
        }
        EmptyClipboard();
        let no = 0u32.to_le_bytes();
        let marks = [
            "ExcludeClipboardContentFromMonitorProcessing",
            "CanIncludeInClipboardHistory",
            "CanUploadToCloudClipboard",
        ];
        // First the marks: without them the password must not get there.
        let marked = marks.iter().all(|mark| {
            let format = RegisterClipboardFormatW(wide(mark).as_ptr());
            format != 0 && put(format, &no)
        });
        let done = marked && put(UNICODE_TEXT, &bytes);
        if !done {
            EmptyClipboard();
        }
        CloseClipboard();
        done
    };
    // SAFETY: the call has no parameters.
    let number = unsafe { GetClipboardSequenceNumber() };
    done.then(|| Clip { number, until, name: name.into() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null;
    use windows_sys::Win32::System::DataExchange::{GetClipboardData, IsClipboardFormatAvailable};
    use windows_sys::Win32::System::StationsAndDesktops::{
        CloseWindowStation, CreateDesktopW, CreateWindowStationW, GetProcessWindowStation,
        SetProcessWindowStation, SetThreadDesktop,
    };

    /// Every window station has a clipboard of its own, so the one of the user is not touched.
    #[test]
    fn a_password_is_marked_and_removed_again() {
        const ALL: u32 = 0x37F;
        const DESKTOP_ALL: u32 = 0x1FF;
        // SAFETY: plain calls with valid strings; the old station is set again at the end.
        unsafe {
            let old = GetProcessWindowStation();
            let own = CreateWindowStationW(null(), 0, ALL, null());
            assert!(!own.is_null() && SetProcessWindowStation(own) != 0);
            let name = wide("test");
            let (device, mode, rights) = (null(), null(), null());
            let desktop =
                CreateDesktopW(name.as_ptr(), device, mode, 0, DESKTOP_ALL, rights);
            assert!(!desktop.is_null() && SetThreadDesktop(desktop) != 0);

            let text = || {
                assert!(open(null_mut()));
                let data = GetClipboardData(UNICODE_TEXT);
                let mut out = vec![];
                if !data.is_null() {
                    let mut at = GlobalLock(data).cast::<u16>();
                    while *at != 0 {
                        out.push(*at);
                        at = at.add(1);
                    }
                    GlobalUnlock(data);
                }
                CloseClipboard();
                String::from_utf16(&out).unwrap()
            };
            let clip = copy_secret(null_mut(), "mẫu-Wifi", "Wi-Fi", Instant::now()).unwrap();
            assert!(clip.is_ours());
            assert_eq!(text(), "mẫu-Wifi");
            for mark in ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"] {
                let format = RegisterClipboardFormatW(wide(mark).as_ptr());
                assert!(IsClipboardFormatAvailable(format) != 0, "{mark}");
            }
            clip.clear();
            assert_eq!(text(), "");

            // What the user copied afterwards stays.
            let first = copy_secret(null_mut(), "one", "", Instant::now()).unwrap();
            let second = copy_secret(null_mut(), "two", "", Instant::now()).unwrap();
            first.clear();
            assert_eq!(text(), "two");
            second.clear();
            assert_eq!(text(), "");
            SetProcessWindowStation(old);
            CloseWindowStation(own);
        }
    }
}

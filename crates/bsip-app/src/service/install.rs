//! The service in Windows itself: putting it in, taking it out, and the folders with their rights.
//!
//! `install` and `remove` run in a process of their own with administrator rights. They trust
//! nothing that a normal program can change: folders come from Windows and not from the
//! environment, and the only argument is a SID, which is checked.

use super::control::{Control, Status};
use crate::i18n::tr;
use crate::{trf, wide, NAME};
use std::ffi::c_void;
use std::io;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::core::{GUID, PWSTR};
use windows_sys::Win32::Foundation::{
    CloseHandle, LocalFree, ERROR_CANCELLED, ERROR_SERVICE_DOES_NOT_EXIST, HANDLE,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    GetNamedSecurityInfoW, SetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::{
    GetSecurityDescriptorDacl, GetTokenInformation, IsWellKnownSid, LookupAccountNameW, TokenUser,
    WinBuiltinAdministratorsSid, WinLocalSystemSid, DACL_SECURITY_INFORMATION,
    OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, MoveFileExW, DELETE, MOVEFILE_DELAY_UNTIL_REBOOT,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Services::*;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject, INFINITE,
};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_ProgramData, FOLDERID_ProgramFiles, SHGetKnownFolderPath, ShellExecuteExW,
    SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};

pub const SERVICE: &str = "BSIPScanner";
const EXE: &str = "BSIPScanner.exe";
const ACCOUNT: &str = "NT AUTHORITY\\LocalService";
/// Exit codes of the helper that are no codes of Windows.
const FOREIGN_FOLDER: i32 = 0x2000_0001;
const BAD_SID: i32 = 0x2000_0002;

pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    let mut text: PWSTR = null_mut();
    // SAFETY: Windows gives a text that ends with 0, which is freed after it was copied.
    unsafe {
        let ok = SHGetKnownFolderPath(id, 0, null_mut(), &mut text) >= 0;
        let path = ok.then(|| PathBuf::from(read(text)));
        CoTaskMemFree(text.cast());
        path
    }
}

/// SAFETY: `text` ends with 0.
unsafe fn read(text: PWSTR) -> String {
    let len = (0..).take_while(|i| *text.add(*i) != 0).count();
    String::from_utf16_lossy(std::slice::from_raw_parts(text, len))
}

/// The folder with the data that the user and the service share.
pub fn home() -> Option<PathBuf> {
    Some(known_folder(&FOLDERID_ProgramData)?.join(NAME))
}

fn program() -> Option<PathBuf> {
    Some(known_folder(&FOLDERID_ProgramFiles)?.join(NAME))
}

/// The exe that the service and the icon run from.
pub fn exe() -> Option<PathBuf> {
    Some(program()?.join(EXE))
}

/// Was this folder made by an administrator? Everybody may make folders in `ProgramData`, and one
/// that somebody else prepared must neither get our data nor give us theirs.
pub fn is_ours(folder: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const REPARSE: u32 = 0x400;
    match std::fs::symlink_metadata(folder) {
        Ok(m) if m.is_dir() && m.file_attributes() & REPARSE == 0 => {}
        _ => return false,
    }
    let (mut owner, mut all): (PSID, PSECURITY_DESCRIPTOR) = (null_mut(), null_mut());
    let name = wide(&folder.to_string_lossy());
    // SAFETY: `owner` points into `all`, which is freed at the end.
    unsafe {
        let error = GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut all,
        );
        let is = |kind| IsWellKnownSid(owner, kind) != 0;
        let ours = error == 0 && (is(WinBuiltinAdministratorsSid) || is(WinLocalSystemSid));
        LocalFree(all);
        ours
    }
}

/// `S-1-5-21-…` and nothing else, because it becomes part of a longer text.
fn is_sid(text: &str) -> bool {
    let mut parts = text.split('-');
    let numbers = |p: &str| (1..=10).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit());
    parts.next() == Some("S") && (3..=15).contains(&parts.clone().count()) && parts.all(numbers)
}

/// The SID of the user who runs this process.
fn own_sid() -> io::Result<String> {
    // SAFETY: the buffer is aligned for the structure and large enough for every SID.
    unsafe {
        let mut token: HANDLE = null_mut();
        check(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token))?;
        let (mut buffer, mut len) = ([0u64; 32], 0);
        let size = std::mem::size_of_val(&buffer) as u32;
        let into = buffer.as_mut_ptr().cast::<c_void>();
        let ok = check(GetTokenInformation(token, TokenUser, into, size, &mut len));
        CloseHandle(token);
        ok?;
        sid_text((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid)
    }
}

/// SAFETY: `sid` is a valid SID.
unsafe fn sid_text(sid: PSID) -> io::Result<String> {
    let mut text: PWSTR = null_mut();
    check(ConvertSidToStringSidW(sid, &mut text))?;
    let copy = read(text);
    LocalFree(text.cast());
    Ok(copy)
}

/// The SID that Windows gives every service, so that only this one gets the data and not
/// everything that runs as `LocalService`.
fn service_sid() -> io::Result<String> {
    let name = wide(&format!("NT SERVICE\\{SERVICE}"));
    let (mut sid, mut domain) = ([0u64; 16], [0u16; 256]);
    let (mut sid_len, mut domain_len) = (128u32, 256u32);
    let mut kind = 0;
    // SAFETY: both buffers have the sizes that are given with them.
    unsafe {
        let into = sid.as_mut_ptr().cast();
        check(LookupAccountNameW(
            null(),
            name.as_ptr(),
            into,
            &mut sid_len,
            domain.as_mut_ptr(),
            &mut domain_len,
            &mut kind,
        ))?;
        sid_text(into)
    }
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Rights written in the language of Windows for them.
struct Rights(PSECURITY_DESCRIPTOR);

impl Rights {
    fn new(sddl: &str) -> io::Result<Self> {
        let mut raw: PSECURITY_DESCRIPTOR = null_mut();
        let text = wide(sddl);
        // SAFETY: the text ends with 0; the result is freed when this is dropped.
        unsafe {
            check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &mut raw,
                null_mut(),
            ))?;
        }
        Ok(Self(raw))
    }
}

impl Drop for Rights {
    fn drop(&mut self) {
        // SAFETY: made by `new` and freed once.
        unsafe { LocalFree(self.0) };
    }
}

/// Everything for administrators and Windows; the user and the service may change what is inside.
/// Nobody else gets in.
fn folder_rights(user: &str, service: &str) -> String {
    let change = "0x1301bf";
    format!(
        "O:BAD:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)\
         (A;OICI;{change};;;{user})(A;OICI;{change};;;{service})"
    )
}

/// Administrators do everything; the user may start and stop it; others may see that it exists.
fn service_rights(user: &str) -> String {
    format!(
        "D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)\
         (A;;CCLCSWLOCRRC;;;IU)(A;;CCLCSWRPWPLOCRRC;;;{user})"
    )
}

fn make_home(folder: &Path, user: &str, service: &str) -> io::Result<()> {
    let rights = Rights::new(&folder_rights(user, service))?;
    let name = wide(&folder.to_string_lossy());
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: rights.0,
        bInheritHandle: 0,
    };
    // SAFETY: name and rights live during the call.
    if unsafe { CreateDirectoryW(name.as_ptr(), &attributes) } != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.kind() != io::ErrorKind::AlreadyExists {
        return Err(error);
    }
    if !is_ours(folder) {
        return Err(io::Error::from_raw_os_error(FOREIGN_FOLDER));
    }
    let (mut has, mut list, mut default) = (0, null_mut(), 0);
    // SAFETY: `list` points into `rights`, which lives until the end of the function.
    unsafe {
        check(GetSecurityDescriptorDacl(rights.0, &mut has, &mut list, &mut default))?;
        let what = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
        let error = SetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            what,
            null_mut(),
            null_mut(),
            list,
            null(),
        );
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error as i32));
        }
    }
    Ok(())
}

/// A connection to the service manager, or a service.
struct Handle(SC_HANDLE);

impl Handle {
    fn new(raw: SC_HANDLE) -> io::Result<Self> {
        if raw.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(raw))
        }
    }

    fn manager(access: u32) -> io::Result<Self> {
        // SAFETY: no names means this computer.
        Self::new(unsafe { OpenSCManagerW(null(), null(), access) })
    }

    /// None when it is not installed.
    fn service(&self, access: u32) -> io::Result<Option<Self>> {
        let name = wide(SERVICE);
        // SAFETY: the name ends with 0.
        match Self::new(unsafe { OpenServiceW(self.0, name.as_ptr(), access) }) {
            Err(e) if e.raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST as i32) => Ok(None),
            other => other.map(Some),
        }
    }

    fn state(&self) -> io::Result<u32> {
        // SAFETY: a structure of numbers, which the call fills.
        unsafe {
            let mut status: SERVICE_STATUS = std::mem::zeroed();
            check(QueryServiceStatus(self.0, &mut status))?;
            Ok(status.dwCurrentState)
        }
    }

    fn wait_for(&self, state: u32, time: Duration) -> io::Result<()> {
        let end = Instant::now() + time;
        while self.state()? != state {
            if Instant::now() > end {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    fn stop(&self) -> io::Result<()> {
        if self.state()? == SERVICE_STOPPED {
            return Ok(());
        }
        // SAFETY: the status is filled by the call. An error means that it stops already.
        unsafe {
            let mut status: SERVICE_STATUS = std::mem::zeroed();
            ControlService(self.0, SERVICE_CONTROL_STOP, &mut status);
        }
        self.wait_for(SERVICE_STOPPED, Duration::from_secs(40))
    }

    fn configure<T>(&self, what: u32, value: &T) -> io::Result<()> {
        // SAFETY: every caller gives the structure that belongs to `what`.
        check(unsafe { ChangeServiceConfig2W(self.0, what, (value as *const T).cast()) })
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: opened by this program and closed once.
        unsafe { CloseServiceHandle(self.0) };
    }
}

/// Puts this exe into `Program Files`. One that still runs is only renamed; Windows deletes it
/// at the next start.
fn copy_exe(folder: &Path) -> io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let (from, to) = (std::env::current_exe()?, folder.join(EXE));
    if from == to {
        return Ok(to);
    }
    if to.exists() && std::fs::remove_file(&to).is_err() {
        let old = folder.join(format!("old-{}.exe", crate::i18n::now()));
        std::fs::rename(&to, &old)?;
        at_reboot(&old);
    }
    std::fs::copy(from, &to)?;
    Ok(to)
}

/// Lets Windows delete a file or an empty folder when it starts the next time.
fn at_reboot(path: &Path) {
    let name = wide(&path.to_string_lossy());
    // SAFETY: the name ends with 0; no new name means deleting.
    unsafe { MoveFileExW(name.as_ptr(), null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
}

/// Runs with administrator rights.
fn install(user: &str) -> io::Result<()> {
    if !is_sid(user) {
        return Err(io::Error::from_raw_os_error(BAD_SID));
    }
    let not_found = || io::Error::from(io::ErrorKind::NotFound);
    let (home, program) =
        (home().ok_or_else(not_found)?, program().ok_or_else(not_found)?);
    let manager = Handle::manager(SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE)?;
    let old = manager.service(SERVICE_ALL_ACCESS)?;
    if let Some(old) = &old {
        old.stop()?;
    }
    let exe = copy_exe(&program)?;
    let command = wide(&format!("\"{}\" --service", exe.display()));
    let (name, shown, account) = (wide(SERVICE), wide(NAME), wide(ACCOUNT));
    let (own, auto, normal) = (SERVICE_WIN32_OWN_PROCESS, SERVICE_AUTO_START, SERVICE_ERROR_NORMAL);
    let service = match old {
        Some(old) => {
            // SAFETY: every text ends with 0 and lives during the call.
            check(unsafe {
                ChangeServiceConfigW(
                    old.0,
                    own,
                    auto,
                    normal,
                    command.as_ptr(),
                    null(),
                    null_mut(),
                    null(),
                    account.as_ptr(),
                    null(),
                    shown.as_ptr(),
                )
            })?;
            old
        }
        // SAFETY: as above.
        None => Handle::new(unsafe {
            CreateServiceW(
                manager.0,
                name.as_ptr(),
                shown.as_ptr(),
                SERVICE_ALL_ACCESS,
                own,
                auto,
                normal,
                command.as_ptr(),
                null(),
                null_mut(),
                null(),
                account.as_ptr(),
                null(),
            )
        })?,
    };
    let mut text = wide(tr(
        "Quét và theo dõi mạng theo lịch, kể cả khi cửa sổ BS IP Scanner đã đóng.",
        "Scans and watches the network by schedule, also while BS IP Scanner is closed.",
    ));
    let description = SERVICE_DESCRIPTIONW { lpDescription: text.as_mut_ptr() };
    service.configure(SERVICE_CONFIG_DESCRIPTION, &description)?;
    let late = SERVICE_DELAYED_AUTO_START_INFO { fDelayedAutostart: 1 };
    service.configure(SERVICE_CONFIG_DELAYED_AUTO_START_INFO, &late)?;
    let sid = SERVICE_SID_INFO { dwServiceSidType: SERVICE_SID_TYPE_UNRESTRICTED };
    service.configure(SERVICE_CONFIG_SERVICE_SID_INFO, &sid)?;
    // After a crash it starts again: after one minute, then after ten.
    let again = |minutes: u32| SC_ACTION { Type: SC_ACTION_RESTART, Delay: minutes * 60_000 };
    let mut actions = [again(1), again(10), again(10)];
    let failure = SERVICE_FAILURE_ACTIONSW {
        dwResetPeriod: 86_400,
        lpRebootMsg: null_mut(),
        lpCommand: null_mut(),
        cActions: actions.len() as u32,
        lpsaActions: actions.as_mut_ptr(),
    };
    service.configure(SERVICE_CONFIG_FAILURE_ACTIONS, &failure)?;
    let rights = Rights::new(&service_rights(user))?;
    // SAFETY: the rights live during the call.
    check(unsafe { SetServiceObjectSecurity(service.0, DACL_SECURITY_INFORMATION, rights.0) })?;
    make_home(&home, user, &service_sid()?)
}

/// Runs with administrator rights. The data stays; the window brings it back.
fn remove() -> io::Result<()> {
    let manager = Handle::manager(SC_MANAGER_CONNECT)?;
    let access = SERVICE_STOP | SERVICE_QUERY_STATUS | DELETE;
    if let Some(service) = manager.service(access)? {
        service.stop()?;
        // SAFETY: the handle was opened with the right to delete.
        check(unsafe { DeleteService(service.0) })?;
    }
    if let Some(folder) = program() {
        // The process of the service or this one may still use the exe.
        std::thread::sleep(Duration::from_millis(500));
        for file in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            let own = name == EXE || (name.starts_with("old-") && name.ends_with(".exe"));
            if own && std::fs::remove_file(file.path()).is_err() {
                at_reboot(&file.path());
            }
        }
        if std::fs::remove_dir(&folder).is_err() {
            at_reboot(&folder);
        }
    }
    Ok(())
}

/// Stops the service until Windows or the user starts it. The user has the right to do this.
pub fn stop() -> io::Result<()> {
    let access = SERVICE_STOP | SERVICE_QUERY_STATUS;
    match Handle::manager(SC_MANAGER_CONNECT)?.service(access)? {
        Some(service) => service.stop(),
        None => Ok(()),
    }
}

/// The work of the helper process. Gives its exit code.
pub fn help(user: Option<&str>) -> i32 {
    let done = match user {
        Some(user) => install(user),
        None => remove(),
    };
    // 1460 is "the time is over", for errors that are not from Windows.
    done.map_or_else(|e| e.raw_os_error().filter(|n| *n != 0).unwrap_or(1460), |()| 0)
}

/// What is said when the user does not give the rights.
pub fn no_rights() -> String {
    explain(ERROR_CANCELLED as i32)
}

/// Starts this exe with administrator rights and waits for it. Windows asks the user.
fn elevated(arguments: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (verb, file) = (wide("runas"), wide(&exe.to_string_lossy()));
    let arguments = wide(arguments);
    let mut code = 0;
    // SAFETY: the texts end with 0 and live until the process has ended; the handle is closed.
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = arguments.as_ptr();
        if ShellExecuteExW(&mut info) == 0 {
            let error = io::Error::last_os_error();
            return Err(explain(error.raw_os_error().unwrap_or(0)));
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
    }
    if code == 0 {
        Ok(())
    } else {
        Err(explain(code as i32))
    }
}

fn explain(code: i32) -> String {
    match code {
        c if c == ERROR_CANCELLED as i32 => tr(
            "Chưa có quyền quản trị nên chưa có gì thay đổi.",
            "Without administrator rights nothing was changed.",
        )
        .into(),
        FOREIGN_FOLDER => trf!(
            "Thư mục {} do người khác tạo. Hãy xem trong đó có gì rồi đổi tên hoặc xoá nó.",
            "Somebody else made the folder {}. Look at what is in it, then rename or delete it.",
            home().unwrap_or_default().display()
        ),
        _ => io::Error::from_raw_os_error(code).to_string(),
    }
}

/// The real Windows.
pub struct Windows;

fn can_write(file: &Path) -> bool {
    std::fs::OpenOptions::new().read(true).write(true).open(file).is_ok()
}

impl Control for Windows {
    fn status(&self) -> Status {
        let state = Handle::manager(SC_MANAGER_CONNECT)
            .and_then(|m| m.service(SERVICE_QUERY_STATUS))
            .and_then(|s| s.map(|s| s.state()).transpose());
        match state {
            Ok(Some(SERVICE_STOPPED | SERVICE_STOP_PENDING)) => Status::Stopped,
            Ok(Some(_)) => Status::Running,
            // Not being able to ask is as good as nothing being there.
            Ok(None) | Err(_) => Status::NotInstalled,
        }
    }

    fn home(&self) -> Option<PathBuf> {
        home()
    }

    fn shared(&self) -> Option<PathBuf> {
        home().filter(|h| is_ours(h) && can_write(&h.join(crate::DATA_FILE)))
    }

    fn is_foreign(&self) -> bool {
        let folder_is_closed = home().is_some_and(|h| is_ours(&h) && h.read_dir().is_err());
        let file = home().map(|h| h.join(crate::DATA_FILE));
        folder_is_closed || file.is_some_and(|p| p.exists() && !can_write(&p))
    }

    fn install(&self) -> Result<(), String> {
        if self.is_foreign() {
            return Err(tr(
                "Một tài khoản Windows khác trên máy này đã bật giám sát.",
                "Another Windows account of this computer has turned on monitoring.",
            )
            .into());
        }
        let sid = own_sid().map_err(|e| e.to_string())?;
        elevated(&format!("--install {sid}"))
    }

    fn remove(&self) -> Result<(), String> {
        elevated("--remove")
    }

    fn start(&self) -> Result<(), String> {
        let start = || -> io::Result<()> {
            let access = SERVICE_START | SERVICE_QUERY_STATUS;
            let service = Handle::manager(SC_MANAGER_CONNECT)?.service(access)?;
            let service = service.ok_or(io::ErrorKind::NotFound)?;
            if service.state()? == SERVICE_RUNNING {
                return Ok(());
            }
            // SAFETY: no arguments.
            check(unsafe { StartServiceW(service.0, 0, null()) })?;
            service.wait_for(SERVICE_RUNNING, Duration::from_secs(20))
        };
        start().map_err(|e| trf!("Dịch vụ không chạy: {}", "The service does not run: {}", e))
    }

    fn tray(&self, on: bool) -> Result<(), String> {
        super::tray::set(on).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_sid_gets_into_the_rights() {
        let own = own_sid().unwrap();
        assert!(is_sid(&own), "{own}");
        let bad = ["", "S", "S-1", "S-1-5-21-1)(A;;FA;;;WD", "S-1-5--1", "BA", "s-1-5-21-1-2"];
        assert!(bad.iter().all(|s| !is_sid(s)));
        // Windows understands both texts.
        assert!(Rights::new(&folder_rights(&own, "S-1-5-80-1-2-3-4-5")).is_ok());
        assert!(Rights::new(&service_rights(&own)).is_ok());
    }

    #[test]
    fn a_folder_of_a_user_is_not_ours() {
        let folder = std::env::temp_dir().join(format!("bsip-ours-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // The owner of new files of an elevated administrator can be the group.
        let elevated = is_ours(&folder);
        assert!(!is_ours(&folder.join("missing")));
        std::fs::remove_dir(&folder).unwrap();
        let windows = PathBuf::from(std::env::var_os("ProgramData").unwrap());
        assert!(elevated || is_ours(&windows));
        assert!(home().unwrap().ends_with(NAME) && exe().unwrap().ends_with(EXE));
    }
}

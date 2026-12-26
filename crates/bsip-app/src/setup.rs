//! Installing the app for this user, and taking it out again.
//!
//! Installed means: a copy in a folder of the user, a shortcut in the Start menu, one on the
//! desktop when wanted, and an entry among the installed apps of Windows. No step needs
//! administrator rights. Only the background service does, and that is asked for elsewhere.

use crate::service::control::{Control, Status};
use crate::service::{log, switch};
use crate::update::{self, Shop, Version, EXE};
use crate::{shortcut, wide, DATA_FILE, NAME};
use bsip_core::store::{Counts, Peek, Store};
use std::cell::Cell;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
};
use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs};

/// The list of installed apps of this user.
const ENTRY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\BSIPScanner";
const PUBLISHER: &str = "tuannm711";
/// Opens this exe and no other one, whatever is installed.
pub const HERE: &str = "--here";
pub const UNINSTALL: &str = "--uninstall";

/// What Windows is asked for. Tests and the demonstration bring their own.
pub trait Place: Send + Sync {
    /// The exe that runs now.
    fn running(&self) -> Option<PathBuf>;
    /// The folder of the installed app. None where nothing may be installed.
    fn folder(&self) -> Option<PathBuf>;
    /// The folders for shortcuts: the Start menu and the desktop.
    fn start_menu(&self) -> Option<PathBuf>;
    fn desktop(&self) -> Option<PathBuf>;
    fn shortcut(&self, at: &Path, exe: &Path) -> io::Result<()>;
    /// Writes the entry among the installed apps. `today` only when it is a new one.
    fn enter(&self, exe: &Path, today: Option<&str>) -> io::Result<()>;
    fn forget(&self);
    fn version(&self, exe: &Path) -> Option<Version>;
    fn start(&self, exe: &Path, argument: Option<&str>) -> io::Result<()>;
    /// Where an exe goes that still runs and so cannot be deleted.
    fn aside(&self) -> PathBuf;
}

/// The real one.
pub struct Windows;

impl Place for Windows {
    fn running(&self) -> Option<PathBuf> {
        std::env::current_exe().ok()
    }

    /// A data folder that somebody chose is for trying things out.
    fn folder(&self) -> Option<PathBuf> {
        if std::env::var_os("BSIP_DATA_DIR").is_some() {
            return None;
        }
        let own = crate::service::install::known_folder(&FOLDERID_LocalAppData)?;
        Some(own.join("Programs").join(NAME))
    }

    fn start_menu(&self) -> Option<PathBuf> {
        crate::service::install::known_folder(&FOLDERID_Programs)
    }

    fn desktop(&self) -> Option<PathBuf> {
        crate::service::install::known_folder(&FOLDERID_Desktop)
    }

    fn shortcut(&self, at: &Path, exe: &Path) -> io::Result<()> {
        let about = crate::i18n::tr(
            "Quét mạng, kiểm kê thiết bị và giám sát",
            "Scans networks, lists devices and watches them",
        );
        shortcut::write(at, exe, about)
    }

    fn enter(&self, exe: &Path, today: Option<&str>) -> io::Result<()> {
        use crate::registry::{write, write_number};
        let text = |name: &str, value: &str| write(ENTRY, Some(name), value);
        let path = exe.display().to_string();
        let folder = exe.parent().unwrap_or(exe).display().to_string();
        let size = std::fs::metadata(exe)?.len().div_ceil(1_024);
        text("DisplayName", NAME)?;
        text("DisplayVersion", &Version::own().to_string())?;
        text("DisplayIcon", &path)?;
        text("Publisher", PUBLISHER)?;
        text("InstallLocation", &folder)?;
        text("URLInfoAbout", &format!("https://github.com/{}", update::REPOSITORY))?;
        text("UninstallString", &format!("\"{path}\" {UNINSTALL}"))?;
        write_number(ENTRY, "EstimatedSize", size.min(u64::from(u32::MAX)) as u32)?;
        write_number(ENTRY, "NoModify", 1)?;
        write_number(ENTRY, "NoRepair", 1)?;
        today.map_or(Ok(()), |day| text("InstallDate", &day.replace('-', "")))
    }

    fn forget(&self) {
        crate::registry::delete(ENTRY);
    }

    fn version(&self, exe: &Path) -> Option<Version> {
        version_of(exe)
    }

    fn start(&self, exe: &Path, argument: Option<&str>) -> io::Result<()> {
        Command::new(exe).args(argument).spawn().map(|_| ())
    }

    fn aside(&self) -> PathBuf {
        crate::attach::folder().join(format!("removed-{}", std::process::id()))
    }
}

/// The version that is written into an exe.
fn version_of(exe: &Path) -> Option<Version> {
    let name = wide(&exe.to_string_lossy());
    let (mut found, mut length) = (std::ptr::null_mut(), 0);
    // SAFETY: the buffer has the size that Windows asked for and is aligned for the structure;
    // `found` points into it, and is read only when it has at least that length.
    unsafe {
        let size = GetFileVersionInfoSizeW(name.as_ptr(), std::ptr::null_mut());
        let mut data = vec![0u64; size.div_ceil(8) as usize];
        if size == 0 || GetFileVersionInfoW(name.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let root = wide("\\");
        let ok = VerQueryValueW(data.as_ptr().cast(), root.as_ptr(), &mut found, &mut length);
        if ok == 0 || (length as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let info = &*found.cast::<VS_FIXEDFILEINFO>();
        let (high, low) = (info.dwProductVersionMS, info.dwProductVersionLS);
        Some(Version::new([high >> 16, high & 0xFFFF, low >> 16]))
    }
}

fn link(folder: Option<PathBuf>) -> Option<PathBuf> {
    Some(folder?.join(format!("{NAME}.lnk")))
}

/// The installed exe, when there is one.
pub fn installed(place: &dyn Place) -> Option<PathBuf> {
    Some(place.folder()?.join(EXE)).filter(|exe| exe.is_file())
}

fn is_same(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// How this exe stands to Windows. Reading it needs the disk.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    pub running: PathBuf,
    /// Where it is installed, or would be.
    pub folder: Option<PathBuf>,
    /// The exe that runs is the installed one.
    pub here: bool,
    /// There is a shortcut on the desktop.
    pub desktop: bool,
}

pub fn state(place: &dyn Place) -> State {
    let running = place.running().unwrap_or_default();
    State {
        here: installed(place).is_some_and(|exe| is_same(&exe, &running)),
        folder: place.folder(),
        desktop: link(place.desktop()).is_some_and(|at| at.exists()),
        running,
    }
}

/// What an exe finds that was not started from where the app is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Meeting {
    /// Nothing is installed, or this is the installed one.
    Alone,
    Same(PathBuf),
    /// The installed one is older than this one.
    Older(PathBuf, Version),
    Newer(PathBuf, Version),
}

pub fn meet(place: &dyn Place) -> Meeting {
    let Some(exe) = installed(place) else { return Meeting::Alone };
    if place.running().is_none_or(|running| is_same(&exe, &running)) {
        return Meeting::Alone;
    }
    match place.version(&exe) {
        // A damaged exe is as good as none. Installing puts this one in its place.
        None => Meeting::Alone,
        Some(version) if version == Version::own() => Meeting::Same(exe),
        Some(version) if version < Version::own() => Meeting::Older(exe, version),
        Some(version) => Meeting::Newer(exe, version),
    }
}

/// What could not be written while installing. Nothing of it is left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    Folder(String),
    Entries(String),
}

/// Copies this exe into its folder and enters it everywhere. Gives the new exe.
pub fn install(place: &dyn Place, desktop: bool) -> Result<PathBuf, Fault> {
    let nothing = || Fault::Folder(io::Error::from(io::ErrorKind::NotFound).to_string());
    let folder = place.folder().ok_or_else(nothing)?;
    let exe = folder.join(EXE);
    let bytes = place.running().ok_or_else(nothing)?;
    let bytes = std::fs::read(bytes).map_err(|e| Fault::Folder(e.to_string()))?;
    if let Err(e) = put(&bytes, &exe) {
        let _ = std::fs::remove_dir(&folder);
        return Err(Fault::Folder(e.to_string()));
    }
    let today = crate::i18n::iso_date(crate::i18n::now());
    let entered = || -> io::Result<()> {
        let menu = link(place.start_menu()).ok_or(io::ErrorKind::NotFound)?;
        place.shortcut(&menu, &exe)?;
        if let Some(at) = link(place.desktop()).filter(|_| desktop) {
            place.shortcut(&at, &exe)?;
        }
        place.enter(&exe, Some(&today))
    };
    if let Err(e) = entered() {
        take_entries(place);
        let _ = std::fs::remove_file(&exe);
        let _ = std::fs::remove_dir(&folder);
        return Err(Fault::Entries(e.to_string()));
    }
    Ok(exe)
}

/// Writes the exe under another name, reads it again, and only then gives it its own name. The
/// mark that Windows puts on files from the internet does not come along.
fn put(bytes: &[u8], exe: &Path) -> io::Result<()> {
    if let Some(folder) = exe.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = exe.with_extension("new");
    let written = std::fs::write(&new, bytes).and_then(|()| {
        if std::fs::read(&new)? != bytes {
            return Err(io::ErrorKind::InvalidData.into());
        }
        std::fs::rename(&new, exe)
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    written
}

fn take_entries(place: &dyn Place) {
    for at in [link(place.start_menu()), link(place.desktop())].into_iter().flatten() {
        let _ = std::fs::remove_file(at);
    }
    place.forget();
}

/// The entry names the version, which an update changes.
pub fn refresh(place: &dyn Place) {
    if let Some(exe) = installed(place).filter(|_| state(place).here) {
        let _ = place.enter(&exe, None);
    }
}

/// Puts the shortcut on the desktop or takes it away.
pub fn set_desktop(place: &dyn Place, on: bool) -> io::Result<()> {
    let at = link(place.desktop()).ok_or(io::ErrorKind::NotFound)?;
    match installed(place).filter(|_| on) {
        Some(exe) => place.shortcut(&at, &exe),
        None if at.exists() => std::fs::remove_file(at),
        None => Ok(()),
    }
}

/// Puts this newer exe in the place of the installed one, as an update does.
pub fn renew(
    place: &dyn Place,
    shop: &dyn Shop,
    folder: &Path,
    old: Version,
) -> Result<PathBuf, update::Fault> {
    let exe = installed(place).ok_or(update::Fault::ReadOnly)?;
    let bytes = std::fs::read(place.running().ok_or(update::Fault::ReadOnly)?)?;
    update::put_over(shop, folder, &exe, &bytes, (old, Version::own()))?;
    Ok(exe)
}

type Next = (PathBuf, Option<&'static str>);

// The window and what follows it are on the main thread.
thread_local!(static NEXT: Cell<Option<Next>> = const { Cell::new(None) });

/// Starts this after the window has closed.
pub fn start_next(exe: PathBuf, argument: Option<&'static str>) {
    NEXT.set(Some((exe, argument)));
}

/// Something waits for this window to close.
pub fn waits() -> bool {
    let next = NEXT.take();
    let waits = next.is_some();
    NEXT.set(next);
    waits
}

pub fn next() -> Option<Next> {
    NEXT.take()
}

/// What is there to remove.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// Monitoring is on, so Windows will ask for administrator rights.
    pub service: bool,
    /// Where the data is, when there is some.
    pub data: Option<PathBuf>,
    /// The bytes of everything that would be deleted with it.
    pub size: u64,
    pub counts: Counts,
}

/// Why nothing, or not everything, was removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// The window of the app is still open.
    Open,
    /// The service is still there, and so is everything else.
    Service(String),
    /// The exe is still there. The service may be gone.
    Files(String),
}

/// Removes the app. Everything it needs, so that it can work on a thread of its own.
#[derive(Clone)]
pub struct Remover {
    pub place: Arc<dyn Place>,
    pub control: Arc<dyn Control>,
    /// The folder of this user.
    pub own: PathBuf,
}

impl Remover {
    /// All folders that can have data of this user.
    fn folders(&self) -> Vec<PathBuf> {
        let shared = self.control.shared().filter(|shared| *shared != self.own);
        shared.into_iter().chain([self.own.clone()]).collect()
    }

    fn data(&self) -> Option<PathBuf> {
        self.folders().into_iter().find(|folder| folder.join(DATA_FILE).is_file())
    }

    pub fn look(&self) -> Found {
        let data = self.data();
        let peek = data.as_ref().and_then(|d| Peek::open(&d.join(DATA_FILE)).ok());
        let files = self.folders().into_iter().flat_map(|folder| ours(&folder));
        let size = files.filter_map(|file| file.metadata().ok());
        Found {
            service: self.has_service(),
            size: size.map(|m| m.len()).sum(),
            counts: peek.map(|p| p.counts()).unwrap_or_default(),
            data,
        }
    }

    fn has_service(&self) -> bool {
        self.control.status() != Status::NotInstalled && !self.control.is_foreign()
    }

    /// Removes the app, and the data only when `with_data`. Gives the folder where data is left.
    /// `lock` keeps the window of the app away until then.
    pub fn remove(&self, with_data: bool, lock: File) -> Result<Option<PathBuf>, Stop> {
        // The only step that the user can refuse comes first, so that a "no" changes nothing.
        if self.has_service() {
            switch::take_out(self.control.as_ref()).map_err(Stop::Service)?;
            self.bring_back();
        }
        self.remove_exe().map_err(|e| Stop::Files(e.to_string()))?;
        take_entries(self.place.as_ref());
        // Shows notices of this user, also when the service is the one of somebody else.
        let _ = self.control.tray(false);
        for folder in self.folders() {
            for file in ours(&folder).iter().filter(|f| with_data || !is_data(&folder, f)) {
                let _ = std::fs::remove_file(file);
            }
        }
        drop(lock);
        for folder in self.folders() {
            let _ = std::fs::remove_file(folder.join(crate::LOCK_FILE));
            for inner in INNER {
                let _ = std::fs::remove_dir(folder.join(inner));
            }
            // Only when nothing else is in it.
            let _ = std::fs::remove_dir(folder);
        }
        Ok(self.data())
    }

    /// Without the service the data belongs into the folder of the user. When it cannot be moved
    /// it stays where it is, and an app that is installed later finds it there.
    fn bring_back(&self) {
        let Some(shared) = self.control.shared() else { return };
        let path = shared.join(DATA_FILE);
        // A service that did not end well leaves its last changes in a second file.
        drop(Store::open(&path));
        let _ = switch::bring_back(self.control.as_ref(), (&path, &self.own));
    }

    fn remove_exe(&self) -> io::Result<()> {
        let Some(exe) = installed(self.place.as_ref()) else { return Ok(()) };
        for end in ["old", "new"] {
            let _ = std::fs::remove_file(exe.with_extension(end));
        }
        if std::fs::remove_file(&exe).is_err() {
            // Windows does not delete what runs, and this is it. It can be moved.
            let aside = self.place.aside();
            let moved = std::fs::create_dir_all(&aside)
                .and_then(|()| std::fs::rename(&exe, aside.join(EXE)));
            if moved.is_err() {
                // Another drive. The next installation deletes this one.
                let _ = std::fs::remove_dir(&aside);
                std::fs::rename(&exe, exe.with_extension("old"))?;
            }
        }
        if let Some(folder) = exe.parent() {
            let _ = std::fs::remove_dir(folder);
        }
        Ok(())
    }
}

/// Folders of the app in the folder with the data.
const INNER: [&str; 3] = ["backup", "update", "pictures"];

/// The files that this app has written. Whatever else is there belongs to somebody else.
fn ours(folder: &Path) -> Vec<PathBuf> {
    let files = |folder: PathBuf, is_ours: &dyn Fn(&str) -> bool| -> Vec<PathBuf> {
        let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
        let all = all.filter(|f| f.file_type().is_ok_and(|t| t.is_file()));
        all.filter(|f| is_ours(&f.file_name().to_string_lossy())).map(|f| f.path()).collect()
    };
    let is_database = |name: &str| name.starts_with(DATA_FILE.trim_end_matches("db"));
    let is_copy = |name: &str| {
        let (start, end) = name.rsplit_once('.').unwrap_or_default();
        name.starts_with("bs-ip-scanner-") || end == "txt" && Version::read(start).is_some()
    };
    let is_exe = |name: &str| name.starts_with("BSIPScanner.") || name == "trial.exe";
    let known = ["flaws.dat", "flaws.new", log::FILE, "service.old.log"];
    [
        files(folder.into(), &|name| is_database(name) || known.contains(&name)),
        files(folder.join("backup"), &is_copy),
        files(folder.join("update"), &is_exe),
        files(folder.join("pictures"), &|name| name.ends_with(".png")),
    ]
    .concat()
}

/// New versions that wait and pictures of notices are of no use without the app.
fn is_data(folder: &Path, file: &Path) -> bool {
    !["update", "pictures"].iter().any(|inner| file.starts_with(folder.join(inner)))
}

#[cfg(debug_assertions)]
pub mod made_up {
    //! A Windows in a folder, for tests and pictures. Its exes are texts with their version.
    use super::*;
    use std::sync::Mutex;

    pub struct Pretend {
        root: PathBuf,
        pub running: Mutex<PathBuf>,
        /// The step that Windows refuses.
        pub refuse: Mutex<&'static str>,
        pub entry: Mutex<Option<String>>,
        pub started: Mutex<Vec<(PathBuf, Option<String>)>>,
    }

    /// Real programs and shortcuts, but all of them in one folder, to try the whole way without
    /// changing this computer.
    pub struct Trial(pub PathBuf);

    impl Place for Trial {
        fn running(&self) -> Option<PathBuf> {
            Windows.running()
        }
        fn folder(&self) -> Option<PathBuf> {
            Some(self.0.join("Programs").join(NAME))
        }
        fn start_menu(&self) -> Option<PathBuf> {
            Some(self.0.join("Start"))
        }
        fn desktop(&self) -> Option<PathBuf> {
            Some(self.0.join("Desktop"))
        }
        fn shortcut(&self, at: &Path, exe: &Path) -> io::Result<()> {
            std::fs::create_dir_all(at.parent().unwrap_or(at))?;
            Windows.shortcut(at, exe)
        }
        fn enter(&self, exe: &Path, today: Option<&str>) -> io::Result<()> {
            let text = format!("{} {} {today:?}\n", exe.display(), Version::own());
            let mut file = File::options().create(true).append(true).open(self.0.join("entry"))?;
            io::Write::write_all(&mut file, text.as_bytes())
        }
        fn forget(&self) {
            let _ = std::fs::rename(self.0.join("entry"), self.0.join("entry.gone"));
        }
        fn version(&self, exe: &Path) -> Option<Version> {
            Windows.version(exe)
        }
        fn start(&self, exe: &Path, argument: Option<&str>) -> io::Result<()> {
            let mut file = File::options().create(true).append(true).open(self.0.join("started"))?;
            let text = format!("{} {argument:?}\n", exe.display());
            io::Write::write_all(&mut file, text.as_bytes())?;
            Windows.start(exe, argument)
        }
        fn aside(&self) -> PathBuf {
            self.0.join("Temp")
        }
    }

    pub fn exe(version: impl std::fmt::Display) -> String {
        format!("an exe of {version}")
    }

    impl Pretend {
        /// This version, just loaded from the internet.
        pub fn new(root: &Path) -> Self {
            let load = root.join("Downloads").join(EXE);
            for folder in ["Downloads", "Start", "Desktop"] {
                let _ = std::fs::create_dir_all(root.join(folder));
            }
            let _ = std::fs::write(&load, exe(Version::own()));
            Self {
                root: root.into(),
                running: Mutex::new(load),
                refuse: Mutex::default(),
                entry: Mutex::default(),
                started: Mutex::default(),
            }
        }

        /// The same with a version that is installed.
        pub fn with(root: &Path, version: &str) -> Self {
            let place = Self::new(root);
            let installed = place.folder().unwrap().join(EXE);
            let _ = std::fs::create_dir_all(installed.parent().unwrap());
            let _ = std::fs::write(&installed, exe(version));
            let _ = std::fs::write(link(place.start_menu()).unwrap(), "");
            let _ = std::fs::write(link(place.desktop()).unwrap(), "");
            *place.entry.lock().unwrap() = Some(version.into());
            place
        }

        /// The installed exe runs and not the loaded one.
        pub fn installed_runs(self) -> Self {
            *self.running.lock().unwrap() = self.folder().unwrap().join(EXE);
            self
        }

        fn may(&self, step: &str) -> io::Result<()> {
            match *self.refuse.lock().unwrap() == step {
                true => Err(io::ErrorKind::PermissionDenied.into()),
                false => Ok(()),
            }
        }
    }

    impl Place for Pretend {
        fn running(&self) -> Option<PathBuf> {
            Some(self.running.lock().unwrap().clone())
        }
        fn folder(&self) -> Option<PathBuf> {
            Some(self.root.join("Programs").join(NAME))
        }
        fn start_menu(&self) -> Option<PathBuf> {
            Some(self.root.join("Start"))
        }
        fn desktop(&self) -> Option<PathBuf> {
            Some(self.root.join("Desktop"))
        }
        fn shortcut(&self, at: &Path, exe: &Path) -> io::Result<()> {
            self.may(if at.starts_with(self.root.join("Desktop")) { "desktop" } else { "menu" })?;
            std::fs::write(at, exe.display().to_string())
        }
        fn enter(&self, _: &Path, today: Option<&str>) -> io::Result<()> {
            self.may("entry")?;
            let day = today.map_or("", |_| " today");
            *self.entry.lock().unwrap() = Some(format!("{}{day}", Version::own()));
            Ok(())
        }
        fn forget(&self) {
            *self.entry.lock().unwrap() = None;
        }
        fn version(&self, exe: &Path) -> Option<Version> {
            Version::read(std::fs::read_to_string(exe).ok()?.strip_prefix("an exe of ")?)
        }
        fn start(&self, exe: &Path, argument: Option<&str>) -> io::Result<()> {
            let one = (exe.to_path_buf(), argument.map(str::to_string));
            self.started.lock().unwrap().push(one);
            Ok(())
        }
        fn aside(&self) -> PathBuf {
            self.root.join("Temp")
        }
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::made_up::{exe, Pretend};
    use super::*;
    use crate::service::switch::tests::Fake;
    use crate::update::made_up::Shelf;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("bsip-setup-{name}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        /// Every file, as `Desktop/BS IP Scanner.lnk`.
        fn files(&self) -> Vec<String> {
            fn walk(at: &Path, out: &mut Vec<PathBuf>) {
                for file in std::fs::read_dir(at).unwrap().flatten() {
                    match file.path().is_dir() {
                        true => walk(&file.path(), out),
                        false => out.push(file.path()),
                    }
                }
            }
            let mut all = vec![];
            walk(&self.0, &mut all);
            let short = |p: &PathBuf| p.strip_prefix(&self.0).unwrap().display().to_string();
            let mut all: Vec<_> = all.iter().map(|p| short(p).replace('\\', "/")).collect();
            all.sort();
            all
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const LOADED: &str = "Downloads/BSIPScanner.exe";
    const PROGRAM: &str = "Programs/BS IP Scanner/BSIPScanner.exe";
    const MENU: &str = "Start/BS IP Scanner.lnk";
    const DESKTOP: &str = "Desktop/BS IP Scanner.lnk";

    #[test]
    fn it_is_installed_with_and_without_a_shortcut_on_the_desktop() {
        for desktop in [true, false] {
            let t = Folder::new(&format!("install-{desktop}"));
            let place = Pretend::new(&t.0);
            assert_eq!(meet(&place), Meeting::Alone);
            let exe = install(&place, desktop).unwrap();
            let all = [DESKTOP, LOADED, PROGRAM, MENU];
            assert_eq!(t.files(), all[usize::from(!desktop)..]);
            assert_eq!(*place.entry.lock().unwrap(), Some(format!("{} today", Version::own())));
            let before = state(&place);
            assert_eq!((before.here, before.desktop), (false, desktop));
            assert_eq!(meet(&place), Meeting::Same(exe));
            let place = place.installed_runs();
            assert!(state(&place).here && meet(&place) == Meeting::Alone);
            // An update leaves an old entry.
            *place.entry.lock().unwrap() = Some("0.0.1".into());
            refresh(&place);
            assert_eq!(*place.entry.lock().unwrap(), Some(Version::own().to_string()));
            set_desktop(&place, !desktop).unwrap();
            assert_eq!(state(&place).desktop, !desktop);
            set_desktop(&place, desktop).unwrap();
            assert_eq!(state(&place).desktop, desktop);
        }
    }

    #[test]
    fn a_step_that_fails_leaves_nothing_behind() {
        let t = Folder::new("undo");
        let place = Pretend::new(&t.0);
        for step in ["menu", "desktop", "entry"] {
            *place.refuse.lock().unwrap() = step;
            assert!(matches!(install(&place, true), Err(Fault::Entries(_))), "{step}");
            assert_eq!(t.files(), [LOADED]);
            assert!(!t.0.join("Programs/BS IP Scanner").exists());
            assert_eq!(*place.entry.lock().unwrap(), None);
        }
        // A file where the folder should be.
        std::fs::remove_dir(t.0.join("Programs")).unwrap();
        std::fs::write(t.0.join("Programs"), "").unwrap();
        assert!(matches!(install(&place, true), Err(Fault::Folder(_))));
        assert_eq!(t.files(), [LOADED, "Programs"]);
    }

    #[test]
    fn other_versions_are_told_apart() {
        let t = Folder::new("meet");
        let place = Pretend::with(&t.0, "0.0.1");
        let program = t.0.join(PROGRAM);
        let version = |text| Version::read(text).unwrap();
        assert_eq!(meet(&place), Meeting::Older(program.clone(), version("0.0.1")));
        std::fs::write(&program, exe("99.0.0")).unwrap();
        assert_eq!(meet(&place), Meeting::Newer(program.clone(), version("99.0.0")));
        std::fs::write(&program, "damaged").unwrap();
        assert_eq!(meet(&place), Meeting::Alone);
        install(&place, false).unwrap();
        assert_eq!(meet(&place), Meeting::Same(program));
    }

    #[test]
    fn this_exe_names_its_version() {
        // Tests have no version of their own, but Windows has one.
        let known = PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("explorer.exe");
        assert!(version_of(&known).is_some_and(|v| v > Version::own()));
        assert_eq!(version_of(Path::new("C:\\no such file.exe")), None);
    }

    #[test]
    fn a_newer_file_takes_the_place_of_the_installed_one() {
        let t = Folder::new("renew");
        let place = Pretend::with(&t.0, "0.0.1");
        let (own, shelf) = (t.0.join("own"), Shelf::new(&t.0.join("shelf")));
        std::fs::create_dir_all(&own).unwrap();
        let old = Version::read("0.0.1").unwrap();
        // Without data there is nothing to copy and nothing to try.
        renew(&place, &shelf, &own, old).unwrap();
        assert!(matches!(meet(&place), Meeting::Same(_)) && !own.join("backup").exists());

        std::fs::write(t.0.join(PROGRAM), exe("0.0.1")).unwrap();
        drop(Store::open(&own.join(DATA_FILE)).unwrap());
        shelf.takes(&exe(Version::own()));
        renew(&place, &shelf, &own, old).unwrap();
        assert!(matches!(meet(&place), Meeting::Same(_)));
        let copies: Vec<_> = t.files().into_iter().filter(|f| f.contains("backup/")).collect();
        assert!(copies.len() == 1 && copies[0].contains("bs-ip-scanner-0.0.1-"), "{copies:?}");

        std::fs::write(t.0.join(PROGRAM), exe("0.0.1")).unwrap();
        *shelf.says.lock().unwrap() = Err("no".into());
        // The next copy has the same second in its name.
        std::fs::remove_dir_all(own.join("backup")).unwrap();
        assert!(matches!(renew(&place, &shelf, &own, old), Err(update::Fault::DoesNotStart(_))));
        assert_eq!(place.version(&t.0.join(PROGRAM)), Some(old), "the old one stays");
        assert!(!t.0.join(PROGRAM).with_extension("new").exists());
    }

    fn remover(t: &Folder) -> (Remover, Arc<Fake>, Arc<Pretend>) {
        let own = t.0.join("own");
        std::fs::create_dir_all(own.join("update")).unwrap();
        std::fs::create_dir_all(own.join("backup")).unwrap();
        std::fs::write(own.join("update/trial.exe"), "x").unwrap();
        std::fs::write(own.join("backup/bs-ip-scanner-0.0.1-5.db"), "x").unwrap();
        std::fs::write(own.join("backup/0.2.0.txt"), "x").unwrap();
        std::fs::write(own.join("flaws.dat"), "x").unwrap();
        let store = Store::open(&own.join(DATA_FILE)).unwrap();
        store.set_setting("mark", "mine").unwrap();
        let place = Arc::new(Pretend::with(&t.0, "0.0.1").installed_runs());
        let control = Arc::new(Fake::new(t.0.join("shared")));
        (Remover { place: place.clone(), control: control.clone(), own }, control, place)
    }

    fn lock(t: &Folder) -> File {
        crate::lock(&t.0.join("own")).unwrap()
    }

    #[test]
    fn the_data_stays_when_nobody_wants_it_gone() {
        let t = Folder::new("keep");
        let (r, control, place) = remover(&t);
        let found = r.look();
        assert!(!found.service && found.size > 1_000 && found.data.as_ref() == Some(&r.own));
        assert_eq!(r.remove(false, lock(&t)), Ok(Some(r.own.clone())));
        let left = [
            LOADED,
            "own/backup/0.2.0.txt",
            "own/backup/bs-ip-scanner-0.0.1-5.db",
            "own/bs-ip-scanner.db",
            "own/flaws.dat",
        ];
        assert_eq!(t.files(), left);
        assert!(!t.0.join("Programs/BS IP Scanner").exists());
        assert_eq!(*place.entry.lock().unwrap(), None);
        assert_eq!(*control.asked.lock().unwrap(), ["no tray"]);
    }

    #[test]
    fn files_of_others_stay_even_when_the_data_goes() {
        let t = Folder::new("others");
        let (r, ..) = remover(&t);
        std::fs::write(r.own.join("backup/letter.txt"), "x").unwrap();
        std::fs::write(r.own.join("notes.db"), "x").unwrap();
        assert_eq!(r.remove(true, lock(&t)), Ok(None));
        assert_eq!(t.files(), [LOADED, "own/backup/letter.txt", "own/notes.db"]);
        let t = Folder::new("all");
        let (r, ..) = remover(&t);
        assert_eq!(r.remove(true, lock(&t)), Ok(None));
        assert!(t.files() == [LOADED] && !r.own.exists());
        assert_eq!(r.look(), Found::default());
    }

    #[test]
    fn the_service_goes_first_and_brings_the_data_back() {
        let t = Folder::new("service");
        let (r, control, place) = remover(&t);
        let path = r.own.join(DATA_FILE);
        let on = switch::turn_on(control.as_ref(), Store::open(&path).unwrap(), &path);
        assert!(on.result.is_ok() && !path.exists());
        drop(on);
        let shared = t.0.join("shared");
        assert_eq!((r.look().service, r.look().data), (true, Some(shared.clone())));

        *control.refuse.lock().unwrap() = Some("remove");
        let before = t.files();
        assert_eq!(r.remove(true, lock(&t)), Err(Stop::Service("no".into())));
        let _ = std::fs::remove_file(r.own.join(crate::LOCK_FILE));
        assert_eq!(t.files(), before, "a no changes nothing");
        assert!(place.entry.lock().unwrap().is_some());

        *control.refuse.lock().unwrap() = None;
        assert_eq!(r.remove(false, lock(&t)), Ok(Some(r.own.clone())));
        assert!(path.exists() && !shared.exists());
        assert_eq!(Peek::open(&path).unwrap().setting("mark").as_deref(), Some("mine"));
    }

    #[test]
    fn the_service_of_somebody_else_is_left_alone() {
        let t = Folder::new("foreign");
        let (r, control, _) = remover(&t);
        *control.status.lock().unwrap() = Status::Running;
        control.foreign.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(!r.look().service);
        assert_eq!(r.remove(true, lock(&t)), Ok(None));
        assert_eq!(*control.asked.lock().unwrap(), ["no tray"]);
    }

    #[test]
    fn an_exe_that_runs_is_moved_out_of_the_way() {
        let t = Folder::new("runs");
        let (r, ..) = remover(&t);
        // Can be renamed but not deleted, as a program that runs.
        use std::os::windows::fs::OpenOptionsExt;
        let program = t.0.join(PROGRAM);
        std::fs::remove_file(&program).unwrap();
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let mut options = std::fs::OpenOptions::new();
        let _held = options.read(true).share_mode(1 | 4).open(&program).unwrap();
        r.remove(false, lock(&t)).unwrap();
        assert!(!t.0.join("Programs/BS IP Scanner").exists());
    }
}

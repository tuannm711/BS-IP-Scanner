//! Turning monitoring on and off: the service, the data and the icon, in an order in which the
//! data is safe at every step.

use super::control::Control;
use crate::i18n::tr;
use crate::trf;
use crate::DATA_FILE;
use bsip_core::store::{Store, StoreError};
use std::io;
use std::path::{Path, PathBuf};

/// The database after a switch, wherever it is now, and what went wrong.
pub struct Switched {
    pub store: Result<Store, StoreError>,
    pub path: PathBuf,
    pub result: Result<(), String>,
}

/// SQLite keeps the newest changes in a second file until the last program closes the database.
fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    name.into()
}

/// Moves the closed database. The new file takes the rights of its new folder, which a rename
/// would not give it. The old one goes only when the copy can be opened.
fn move_file(from: &Path, to: &Path) -> Result<(), String> {
    let say = |e: io::Error| {
        trf!("Không chuyển được dữ liệu: {}", "The data cannot be moved: {}", e)
    };
    if beside(from, "-wal").exists() {
        return Err(tr(
            "Một chương trình khác đang mở dữ liệu. Hãy đóng nó rồi thử lại.",
            "Another program has the data open. Close it and try again.",
        )
        .into());
    }
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(say)?;
    }
    if to.exists() {
        // Never the newer one, but nobody but the user should throw it away.
        let old = beside(to, &format!(".{}.old", crate::i18n::now()));
        std::fs::rename(to, old).map_err(say)?;
    }
    let half = beside(to, ".new");
    let copied = std::fs::copy(from, &half).and_then(|_| std::fs::rename(&half, to));
    if let Err(e) = copied {
        let _ = std::fs::remove_file(half);
        return Err(say(e));
    }
    if let Err(e) = Store::open(to) {
        let _ = std::fs::remove_file(to);
        return Err(e.to_string());
    }
    std::fs::remove_file(from).map_err(|e| {
        // Two files would leave open which one is right.
        let _ = std::fs::remove_file(to);
        say(e)
    })
}

/// Starts the service and the icon. After "Exit" neither of them runs.
pub fn start(control: &dyn Control) -> Result<(), String> {
    control.start().and_then(|()| control.tray(true))
}

/// Installs the service, moves the data to where both can use it, and starts the service.
pub fn turn_on(control: &dyn Control, store: Store, path: &Path) -> Switched {
    let stay = |store, result| Switched { store, path: path.into(), result };
    if let Err(e) = control.install() {
        return stay(Ok(store), Err(e));
    }
    let Some(home) = control.home() else { return stay(Ok(store), Ok(())) };
    let to = home.join(DATA_FILE);
    let (mut place, mut store) = (path.to_path_buf(), Ok(store));
    if to != path {
        drop(store);
        if let Err(e) = move_file(path, &to) {
            return stay(Store::open(path), Err(e));
        }
        crate::flaws::follow(path.parent().unwrap_or(Path::new("")), &home);
        (place, store) = (to.clone(), Store::open(&to));
    }
    // The program of the icon runs even when the user hides the icon: it also shows the notices.
    let result = start(control);
    Switched { store, path: place, result }
}

/// Puts the newer service of this exe in the place of the old one.
pub fn update(control: &dyn Control) -> Result<(), String> {
    let _ = control.tray(false);
    let installed = control.install();
    // The old one goes on when the new one could not be put in.
    let started = start(control);
    installed.and(started)
}

/// Takes the icon and the service out. The data stays where it is.
pub fn take_out(control: &dyn Control) -> Result<(), String> {
    let _ = control.tray(false);
    control.remove().inspect_err(|_| {
        let _ = control.tray(true);
    })
}

/// Moves the closed database from the shared folder to the one of the user, with what is beside
/// it.
pub fn bring_back(control: &dyn Control, (path, own): (&Path, &Path)) -> Result<(), String> {
    move_file(path, &own.join(DATA_FILE))?;
    if let Some(home) = control.home().filter(|h| path.starts_with(h)) {
        for file in [super::log::FILE, "service.old.log"] {
            let _ = std::fs::remove_file(home.join(file));
        }
        crate::update::move_backups(&home, own);
        crate::flaws::follow(&home, own);
        // Only when nothing else is in it.
        let _ = std::fs::remove_dir(home);
    }
    Ok(())
}

/// Takes the service out and brings the data back to the folder of the user.
pub fn turn_off(control: &dyn Control, store: Store, (path, own): (&Path, &Path)) -> Switched {
    let stay = |store, result| Switched { store, path: path.into(), result };
    if let Err(e) = take_out(control) {
        return stay(Ok(store), Err(e));
    }
    let to = own.join(DATA_FILE);
    if to == path {
        return stay(Ok(store), Ok(()));
    }
    drop(store);
    if let Err(e) = bring_back(control, (path, own)) {
        // It works from there as well, and the next start finds it.
        return stay(Store::open(path), Err(e));
    }
    Switched { store: Store::open(&to), path: to, result: Ok(()) }
}

#[cfg(test)]
pub mod tests {
    use super::super::control::Status;
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    /// A Windows of its own: a folder, and a list of what was asked.
    pub struct Fake {
        pub home: PathBuf,
        pub asked: Mutex<Vec<&'static str>>,
        pub refuse: Mutex<Option<&'static str>>,
        pub status: Mutex<Status>,
        pub foreign: AtomicBool,
    }

    impl Fake {
        pub fn new(home: PathBuf) -> Self {
            Self {
                home,
                asked: Mutex::default(),
                refuse: Mutex::default(),
                status: Mutex::new(Status::NotInstalled),
                foreign: AtomicBool::new(false),
            }
        }

        fn ask(&self, what: &'static str, then: Option<Status>) -> Result<(), String> {
            self.asked.lock().unwrap().push(what);
            if *self.refuse.lock().unwrap() == Some(what) {
                return Err("no".into());
            }
            if let Some(status) = then {
                *self.status.lock().unwrap() = status;
            }
            Ok(())
        }
    }

    impl Control for Fake {
        fn status(&self) -> Status {
            *self.status.lock().unwrap()
        }
        fn home(&self) -> Option<PathBuf> {
            Some(self.home.clone())
        }
        fn is_foreign(&self) -> bool {
            self.foreign.load(Ordering::Relaxed)
        }
        fn install(&self) -> Result<(), String> {
            self.ask("install", Some(Status::Stopped))?;
            std::fs::create_dir_all(&self.home).map_err(|e| e.to_string())
        }
        fn remove(&self) -> Result<(), String> {
            self.ask("remove", Some(Status::NotInstalled))
        }
        fn start(&self) -> Result<(), String> {
            self.ask("start", Some(Status::Running))
        }
        fn tray(&self, on: bool) -> Result<(), String> {
            self.ask(if on { "tray" } else { "no tray" }, None)
        }
    }

    struct Test {
        folder: PathBuf,
        own: PathBuf,
        fake: Fake,
    }

    impl Test {
        fn new(name: &str) -> (Self, Store) {
            let folder = format!("bsip-switch-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(folder);
            let _ = std::fs::remove_dir_all(&folder);
            let own = folder.join("own");
            std::fs::create_dir_all(&own).unwrap();
            let store = Store::open(&own.join(DATA_FILE)).unwrap();
            store.set_setting("mark", "mine").unwrap();
            let fake = Fake::new(folder.join("shared"));
            (Self { folder, own, fake }, store)
        }

        fn on(&self, store: Store) -> Switched {
            turn_on(&self.fake, store, &self.own.join(DATA_FILE))
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    fn mark(s: &Switched) -> Option<String> {
        s.store.as_ref().unwrap().setting("mark").unwrap()
    }

    #[test]
    fn the_data_goes_there_and_back() {
        let (t, store) = Test::new("there");
        let on = t.on(store);
        assert_eq!((on.result.clone(), mark(&on)), (Ok(()), Some("mine".into())));
        assert_eq!(on.path, t.fake.home.join(DATA_FILE));
        assert!(!t.own.join(DATA_FILE).exists());
        std::fs::write(t.fake.home.join(super::super::log::FILE), "x").unwrap();
        let off = turn_off(&t.fake, on.store.unwrap(), (&on.path, &t.own));
        assert_eq!((off.result.clone(), mark(&off)), (Ok(()), Some("mine".into())));
        assert_eq!(off.path, t.own.join(DATA_FILE));
        assert!(!t.fake.home.exists(), "nothing is left behind");
        let asked = t.fake.asked.lock().unwrap().clone();
        assert_eq!(asked, ["install", "start", "tray", "no tray", "remove"]);
    }

    #[test]
    fn after_an_exit_the_icon_comes_back_with_the_service() {
        let (t, _store) = Test::new("exit");
        assert_eq!(start(&t.fake), Ok(()));
        assert_eq!(*t.fake.asked.lock().unwrap(), ["start", "tray"]);
    }

    #[test]
    fn without_rights_everything_stays() {
        let (t, store) = Test::new("rights");
        *t.fake.refuse.lock().unwrap() = Some("install");
        let on = t.on(store);
        assert_eq!((on.result.clone(), mark(&on)), (Err("no".into()), Some("mine".into())));
        assert_eq!(on.path, t.own.join(DATA_FILE));
        *t.fake.refuse.lock().unwrap() = Some("remove");
        let on = t.on(on.store.unwrap());
        let off = turn_off(&t.fake, on.store.unwrap(), (&on.path, &t.own));
        assert_eq!((off.result.clone(), mark(&off)), (Err("no".into()), Some("mine".into())));
        assert_eq!(off.path, t.fake.home.join(DATA_FILE));
        assert_eq!(t.fake.asked.lock().unwrap().last(), Some(&"tray"), "the icon is back");
    }

    #[test]
    fn data_that_is_in_use_is_not_moved() {
        let (t, store) = Test::new("busy");
        let other = Store::open(&t.own.join(DATA_FILE)).unwrap();
        other.set_setting("other", "1").unwrap();
        let on = t.on(store);
        assert!(on.result.is_err() && mark(&on) == Some("mine".into()));
        assert_eq!(on.path, t.own.join(DATA_FILE));
        assert!(!t.fake.home.join(DATA_FILE).exists());
    }

    #[test]
    fn a_file_in_the_way_is_kept() {
        let (t, store) = Test::new("old");
        std::fs::create_dir_all(&t.fake.home).unwrap();
        let there = t.fake.home.join(DATA_FILE);
        Store::open(&there).unwrap().set_setting("mark", "old").unwrap();
        let on = t.on(store);
        assert_eq!(mark(&on), Some("mine".into()));
        let old = std::fs::read_dir(&t.fake.home).unwrap().flatten();
        assert_eq!(old.filter(|f| f.path().extension().is_some_and(|e| e == "old")).count(), 1);
    }
}

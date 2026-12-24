//! The customer profiles while they are open, and when they are closed again.
//!
//! The window, the thread of the database and the guard share one [`Book`]. The guard is a thread
//! of its own, because a minimised window is not painted and would never lock. Nobody holds the
//! book while something slow happens.

use crate::attach;
use crate::clip::Clip;
use crate::i18n::now;
use crate::screens::profiles::OpenUi;
use bsip_core::profile::backup::{self, Choice, Content, Package, Reader, SiteCopy};
use bsip_core::profile::code::Code;
use bsip_core::profile::vault::{Cost, RecoveryKey, Vault, VaultError};
use bsip_core::profile::{history, Customer, Secret};
use bsip_core::store::{Files, Store, StoreError};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long before locking the notice appears.
pub const NOTICE: Duration = Duration::from_secs(30);
/// How long the app waits after each wrong password.
const WAITS: [u64; 5] = [5, 10, 20, 40, 60];
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// The work that makes a key from a password. Tests need no protection.
fn cost() -> Cost {
    if cfg!(any(test, debug_assertions)) {
        Cost { kib: 64, passes: 1 }
    } else {
        Cost::NORMAL
    }
}

pub struct Book {
    /// A master password was made once.
    pub exists: bool,
    pub open: Option<Box<Open>>,
    /// A key is being made from a password.
    pub busy: bool,
    wrong: usize,
    pub wait_until: Option<Instant>,
    /// Lock after this time without the user.
    pub idle: Duration,
    pub with_windows: bool,
    used: Instant,
    /// The user has confirmed that the recovery key is kept.
    pub key_is_kept: bool,
    /// When the master password was changed and the last backup was made. 0 for never.
    pub password_time: i64,
    pub backup_time: i64,
    /// A password in the clipboard that the app has to remove.
    pub clip: Option<Clip>,
}

/// Everything decrypted. Dropping it wipes the texts and the key.
pub struct Open {
    pub vault: Vault,
    /// As they are saved, by name.
    pub customers: Vec<Customer>,
    /// The customer that is being edited, with the changes that are not saved.
    pub edit: Option<Customer>,
    /// What the screen shows of them, because that is secret as well.
    pub ui: OpenUi,
}

impl Drop for Open {
    fn drop(&mut self) {
        self.customers.wipe();
        self.edit.wipe();
        self.ui.wipe();
    }
}

impl Open {
    pub fn new(vault: Vault, customers: Vec<Customer>) -> Self {
        Self { vault, customers, edit: None, ui: OpenUi::default() }
    }

    pub fn customer(&self, id: u64) -> Option<&Customer> {
        self.customers.iter().find(|c| c.id == id)
    }

    /// The edit, when it differs from what is saved.
    pub fn unsaved(&self) -> Option<&Customer> {
        let edit = self.edit.as_ref()?;
        let same = self.customer(edit.id).is_some_and(|c| c.says_the_same(edit));
        (!same).then_some(edit)
    }

    /// Files are always saved at once. A list with files that were not saved would promise
    /// contents that nobody has.
    pub fn keep_saved_files(&mut self) {
        let Some(edit) = &mut self.edit else { return };
        let Some(saved) = self.customers.iter().find(|c| c.id == edit.id) else { return };
        for profile in &mut edit.profiles {
            if let Some(saved) = saved.profile(profile.id) {
                profile.files.clone_from(&saved.files);
            }
        }
    }

    fn put(&mut self, customer: Customer) {
        self.customers.retain(|c| c.id != customer.id);
        self.customers.push(customer);
        self.customers.sort_by_key(|c| (c.name.to_lowercase(), c.id));
    }
}

impl Book {
    pub fn new(now: Instant) -> Self {
        Self {
            exists: false,
            open: None,
            busy: false,
            wrong: 0,
            wait_until: None,
            idle: Duration::from_secs(300),
            with_windows: true,
            used: now,
            key_is_kept: true,
            password_time: 0,
            backup_time: 0,
            clip: None,
        }
    }

    /// The user moved the mouse or pressed a key.
    pub fn used(&mut self, now: Instant) {
        self.used = now;
    }

    /// The time until the profiles lock.
    pub fn left(&self, now: Instant) -> Duration {
        self.idle.saturating_sub(now.saturating_duration_since(self.used))
    }

    pub fn must_lock(&self, now: Instant, windows_is_locked: bool) -> bool {
        let idle = self.left(now).is_zero();
        self.open.is_some() && (idle || self.with_windows && windows_is_locked)
    }

    /// The time the user has to wait after a wrong password.
    pub fn wait(&self, now: Instant) -> Option<Duration> {
        self.wait_until.map(|t| t.saturating_duration_since(now)).filter(|d| !d.is_zero())
    }

    fn was_wrong(&mut self, now: Instant) {
        let seconds = WAITS[self.wrong.min(WAITS.len() - 1)];
        self.wrong += 1;
        self.wait_until = Some(now + Duration::from_secs(seconds));
    }

    fn opened(&mut self, open: Open, now: Instant) {
        (self.wrong, self.wait_until) = (0, None);
        self.used = now;
        self.open = Some(Box::new(open));
    }
}

/// The book for all threads.
#[derive(Clone)]
pub struct Shared(Arc<Mutex<Book>>);

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        // Never what is in it.
        f.write_str("Shared")
    }
}

impl Shared {
    pub fn new(book: Book) -> Self {
        Self(Arc::new(Mutex::new(book)))
    }

    /// Hold it only shortly, and never twice on one thread.
    pub fn lock(&self) -> MutexGuard<'_, Book> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn vault(&self) -> Option<Vault> {
        self.lock().open.as_ref().map(|o| o.vault.clone())
    }

    /// Locks and returns what was not saved, to be kept as a draft.
    pub fn close(&self) -> Option<Ask> {
        let open = self.lock().open.take()?;
        let draft = open.unsaved().cloned();
        let vault = open.vault.clone();
        drop(open);
        attach::remove_all();
        draft.map(|d| Ask::KeepDraft(vault, Box::new(d)))
    }
}

/// What the window wants from the thread of the database.
pub enum Ask {
    Create(Secret),
    Unlock(Secret),
    /// Whether this recovery key opens the profiles.
    TryKey(RecoveryKey),
    /// Opens with the recovery key and sets a new master password.
    Recover(RecoveryKey, Secret),
    /// The old and the new master password.
    ChangePassword(Secret, Secret),
    /// Needs the master password, or somebody who finds the app open could make a key.
    NewKey(Secret),
    KeyIsKept,
    /// The master password again, before something that needs it.
    Check(Secret),
    Save(Vault, Box<Customer>, Files),
    /// Deletes one profile, or the customer when it is the last one.
    Delete { password: Secret, customer: u64, profile: u64 },
    KeepDraft(Vault, Box<Customer>),
    DropDraft,
    /// Opens a copy of an attached file with the program of Windows for it.
    OpenFile(u64, String),
    SaveFile(u64, PathBuf),
    /// None means all customers.
    Backup { customer: Option<u64>, files: bool, path: PathBuf, replace: bool },
    ReadBackup(PathBuf),
    OpenBackup(Box<Package>, Secret),
    Import(Box<Content>, Choice),
}

/// What the thread of the database tells the window. The profiles themselves are in the book.
#[derive(Debug)]
pub enum News {
    /// Open. The number of customers that could not be read, and an edit from before.
    Opened { damaged: usize, draft: Option<Box<Customer>> },
    Wrong,
    /// A new recovery key, to be shown once.
    Key(RecoveryKey),
    KeyFits(bool),
    Checked,
    PasswordChanged,
    Saved,
    /// Not saved, with the reason. The changes come back.
    NotSaved(Box<Customer>, String),
    Deleted(String),
    FileSaved(String),
    /// The backup is written: name of the file.
    BackedUp(String),
    Printed,
    /// The backup would replace a file.
    FileExists,
    /// Where the user wants the backup.
    Picked(PathBuf),
    BackupRead(String, Box<Package>),
    /// The password does not open the file, which comes back for the next try.
    BackupWrong(Box<Package>),
    BackupOpened(Box<Content>),
    /// How many customers were added or changed.
    Imported(usize),
    /// Attached files were read: the profile, names and contents, and files that are too large.
    FilesRead(u64, Vec<(String, Content8)>, Vec<String>),
    /// Locked by the guard.
    Locked,
    /// The copied password is gone from the clipboard.
    ClipCleared,
    Failed(String),
}

/// The content of a file, wiped after use.
pub type Content8 = zeroize::Zeroizing<Vec<u8>>;

const KEY_KEPT: &str = "recovery_key_kept";
const PASSWORD_TIME: &str = "master_password_time";
const BACKUP_TIME: &str = "profile_backup_time";

/// Reads what can be known without the password.
pub fn load(store: &Store) -> Result<Book, StoreError> {
    let mut book = Book::new(Instant::now());
    let number = |key: &str| -> Result<i64, StoreError> {
        Ok(store.setting(key)?.and_then(|t| t.parse().ok()).unwrap_or(0))
    };
    book.exists = store.vault_header()?.is_some();
    book.key_is_kept = store.setting(KEY_KEPT)?.as_deref() != Some("0");
    book.password_time = number(PASSWORD_TIME)?;
    book.backup_time = number(BACKUP_TIME)?;
    Ok(book)
}

/// Answers one wish, on the thread that owns the database.
pub fn answer(
    store: &mut Store,
    book: &Shared,
    ask: Ask,
    tell: &dyn Fn(News),
) -> Result<(), StoreError> {
    let result = work(store, book, ask, tell);
    book.lock().busy = false;
    if matches!(result, Err(StoreError::Vault(VaultError::Wrong))) {
        book.lock().was_wrong(Instant::now());
        tell(News::Wrong);
        return Ok(());
    }
    result
}

/// Opens the vault with the master password. A wrong one is [`VaultError::Wrong`].
fn check(store: &Store, password: &Secret) -> Result<Vault, StoreError> {
    let header = store.vault_header()?.ok_or(VaultError::Damaged)?;
    Ok(Vault::open(&header, password)?)
}

fn open(
    store: &Store,
    book: &Shared,
    vault: Vault,
    tell: &dyn Fn(News),
) -> Result<(), StoreError> {
    let (customers, damaged) = store.customers(&vault)?;
    // A draft that cannot be read must not keep the user out.
    let draft = store.draft(&vault).unwrap_or_default();
    let mut open = Open::new(vault, customers);
    open.edit = draft;
    let draft = open.unsaved().cloned().map(Box::new);
    open.edit = None;
    let mut b = book.lock();
    b.exists = true;
    b.opened(open, Instant::now());
    drop(b);
    tell(News::Opened { damaged, draft });
    Ok(())
}

fn work(
    store: &mut Store,
    book: &Shared,
    ask: Ask,
    tell: &dyn Fn(News),
) -> Result<(), StoreError> {
    let closed = || StoreError::Io(std::io::Error::other("the profiles are locked"));
    match ask {
        Ask::Create(password) => {
            let (header, vault, key) = Vault::create(&password, cost())?;
            store.create_vault(&header)?;
            password_changed(store, book)?;
            new_key(store, book, false)?;
            open(store, book, vault, tell)?;
            tell(News::Key(key));
        }
        Ask::Unlock(password) => {
            let vault = check(store, &password)?;
            open(store, book, vault, tell)?;
        }
        Ask::TryKey(key) => {
            let header = store.vault_header()?.ok_or(VaultError::Damaged)?;
            tell(News::KeyFits(Vault::recover(&header, &key).is_ok()));
        }
        Ask::Recover(key, password) => {
            let mut header = store.vault_header()?.ok_or(VaultError::Damaged)?;
            let vault = Vault::recover(&header, &key)?;
            vault.set_password(&mut header, &password, cost())?;
            let key = vault.new_recovery(&mut header, cost())?;
            store.change_vault(&header)?;
            password_changed(store, book)?;
            new_key(store, book, false)?;
            open(store, book, vault, tell)?;
            tell(News::Key(key));
        }
        Ask::ChangePassword(old, new) => {
            let vault = check(store, &old)?;
            let mut header = store.vault_header()?.ok_or(VaultError::Damaged)?;
            vault.set_password(&mut header, &new, cost())?;
            store.change_vault(&header)?;
            password_changed(store, book)?;
            tell(News::PasswordChanged);
        }
        Ask::NewKey(password) => {
            let vault = check(store, &password)?;
            let mut header = store.vault_header()?.ok_or(VaultError::Damaged)?;
            let key = vault.new_recovery(&mut header, cost())?;
            store.change_vault(&header)?;
            new_key(store, book, false)?;
            tell(News::Key(key));
        }
        Ask::KeyIsKept => new_key(store, book, true)?,
        Ask::Check(password) => {
            check(store, &password)?;
            tell(News::Checked);
        }
        Ask::Save(vault, mut customer, files) => {
            let before = {
                let book = book.lock();
                book.open.as_ref().map(|o| o.customer(customer.id).cloned())
            };
            let before = match before {
                Some(before) => before,
                // Locked in the meantime. The history still needs the version before.
                None => store.customers(&vault)?.0.into_iter().find(|c| c.id == customer.id),
            };
            history::note(before.as_ref(), &mut customer, now());
            let saved = store.save_customer(&vault, &customer, &files);
            if let Err(e) = saved.and_then(|()| store.set_draft(&vault, None)) {
                tell(News::NotSaved(customer, e.to_string()));
                return Ok(());
            }
            if let Some(open) = &mut book.lock().open {
                open.put(*customer);
            }
            tell(News::Saved);
        }
        Ask::Delete { password, customer, profile } => {
            let vault = check(store, &password)?;
            let found = {
                let book = book.lock();
                book.open.as_ref().and_then(|o| o.customer(customer).cloned())
            };
            let mut one = found.ok_or_else(closed)?;
            let Some(at) = one.profiles.iter().position(|p| p.id == profile) else {
                return Err(closed());
            };
            let name = one.profiles[at].name.clone();
            if one.profiles.len() == 1 {
                store.delete_customer(&one)?;
                if let Some(open) = &mut book.lock().open {
                    open.customers.retain(|c| c.id != customer);
                }
            } else {
                let before = one.clone();
                let gone = one.profiles.remove(at);
                let remove = gone.files.iter().map(|f| f.id).collect();
                history::note(Some(&before), &mut one, now());
                store.save_customer(&vault, &one, &Files { add: vec![], remove })?;
                if let Some(open) = &mut book.lock().open {
                    open.put(one);
                }
            }
            store.set_draft(&vault, None)?;
            tell(News::Deleted(name));
        }
        Ask::KeepDraft(vault, mut customer) => {
            store.set_draft(&vault, Some(&customer))?;
            customer.wipe();
        }
        Ask::DropDraft => {
            if let Some(vault) = book.vault() {
                store.set_draft(&vault, None)?;
            }
        }
        Ask::OpenFile(id, name) => {
            let vault = book.vault().ok_or_else(closed)?;
            let content = store.file(&vault, id)?;
            attach::open(&name, &content)?;
            // Locked in the meantime: the copy must not stay.
            if book.vault().is_none() {
                attach::remove_all();
            }
        }
        Ask::SaveFile(id, path) => {
            let vault = book.vault().ok_or_else(closed)?;
            std::fs::write(&path, &*store.file(&vault, id)?)?;
            tell(News::FileSaved(file_name(&path)));
        }
        Ask::Backup { path, replace: false, .. } if path.exists() => tell(News::FileExists),
        Ask::Backup { customer, files, path, .. } => {
            let (vault, customers) = {
                let book = book.lock();
                let open = book.open.as_ref().ok_or_else(closed)?;
                let chosen = open.customers.iter().filter(|c| customer.is_none_or(|id| c.id == id));
                (open.vault.clone(), chosen.cloned().collect::<Vec<_>>())
            };
            let header = store.vault_header()?.ok_or(VaultError::Damaged)?;
            let sites = store.sites()?;
            let read = |id| store.file(&vault, id);
            let read: Option<Reader<StoreError>> = if files { Some(&read) } else { None };
            let time = now();
            let bytes = backup::write((&header, &vault), &customers, &sites, read, time)?;
            write_whole(&path, &bytes)?;
            store.set_setting(BACKUP_TIME, &time.to_string())?;
            book.lock().backup_time = time;
            tell(News::BackedUp(file_name(&path)));
        }
        Ask::ReadBackup(path) => {
            let package = Package::read(&std::fs::read(&path)?).map_err(VaultError::from)?;
            tell(News::BackupRead(file_name(&path), Box::new(package)));
        }
        Ask::OpenBackup(package, password) => {
            let key = RecoveryKey::read(&password);
            let vault = Vault::open(&package.header, &password);
            let vault = match (vault, key) {
                (Err(VaultError::Wrong), Some(key)) => Vault::recover(&package.header, &key),
                (vault, _) => vault,
            };
            match vault {
                // The password of another file says nothing about the profiles here.
                Err(VaultError::Wrong) => tell(News::BackupWrong(package)),
                vault => tell(News::BackupOpened(Box::new(package.open(&vault?)?))),
            }
        }
        Ask::Import(content, choice) => {
            let (vault, here) = {
                let book = book.lock();
                let open = book.open.as_ref().ok_or_else(closed)?;
                (open.vault.clone(), open.customers.clone())
            };
            let sites = content.sites.clone();
            let copy = |name: &str| crate::trf!("{} (bản từ tệp)", "{} (from the file)", name);
            let mut merged = backup::merge(&here, *content, choice, copy, now());
            join_sites(store, &sites, &mut merged.customers)?;
            store.save_customers(&vault, &merged.customers, &merged.files)?;
            let count = merged.customers.len();
            if let Some(open) = &mut book.lock().open {
                merged.customers.into_iter().for_each(|c| open.put(c));
            }
            tell(News::Imported(count));
        }
    }
    Ok(())
}

/// Finds the sites of the profiles on this computer, by name when they come from another one,
/// and creates those that are missing.
fn join_sites(
    store: &mut Store,
    copies: &[SiteCopy],
    customers: &mut [Customer],
) -> Result<(), StoreError> {
    for profile in customers.iter_mut().flat_map(|c| &mut c.profiles) {
        let sites = store.sites()?;
        if profile.site == 0 || sites.iter().any(|s| s.key == profile.site) {
            continue;
        }
        let copy = copies.iter().find(|c| c.key == profile.site);
        let name = copy.map_or(&profile.name, |c| &c.name).trim().to_lowercase();
        profile.site = match (sites.iter().find(|s| s.name.trim().to_lowercase() == name), copy) {
            (Some(site), _) => site.key,
            (None, Some(copy)) => {
                let id = store.save_site(&copy.site())?;
                store.sites()?.iter().find(|s| s.id == id).map_or(0, |s| s.key)
            }
            (None, None) => 0,
        };
    }
    Ok(())
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Writes beside the target first, so that an older backup is never left half overwritten.
fn write_whole(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let done = std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

fn password_changed(store: &Store, book: &Shared) -> Result<(), StoreError> {
    let time = now();
    store.set_setting(PASSWORD_TIME, &time.to_string())?;
    book.lock().password_time = time;
    Ok(())
}

fn new_key(store: &Store, book: &Shared, kept: bool) -> Result<(), StoreError> {
    store.set_setting(KEY_KEPT, if kept { "1" } else { "0" })?;
    book.lock().key_is_kept = kept;
    Ok(())
}

/// Locks after a while without the user, or with Windows, and clears the clipboard in time.
/// It ends when the sender of `stop` is dropped.
pub fn guard(book: &Shared, stop: &Receiver<()>, send: impl Fn(Ask), tell: impl Fn(News)) {
    let mut round = 0u32;
    let mut windows_is_locked = false;
    while matches!(stop.recv_timeout(LOOK_EVERY), Err(RecvTimeoutError::Timeout)) {
        round = round.wrapping_add(1);
        if round.is_multiple_of(4) {
            windows_is_locked = is_windows_locked();
        }
        let now = Instant::now();
        let (lock, clip) = {
            let mut book = book.lock();
            let over = book.clip.as_ref().is_some_and(|c| c.until <= now);
            (book.must_lock(now, windows_is_locked), over.then(|| book.clip.take()).flatten())
        };
        if let Some(clip) = clip {
            clip.clear();
            tell(News::ClipCleared);
        }
        if lock {
            book.close().into_iter().for_each(&send);
            tell(News::Locked);
        }
    }
}

/// Whether the screen of Windows is locked (Win+L, or a screen saver with a password).
fn is_windows_locked() -> bool {
    use windows_sys::Win32::System::RemoteDesktop::{
        WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW,
        WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK,
    };
    let mut data: *mut u16 = std::ptr::null_mut();
    let mut size = 0u32;
    // SAFETY: Windows allocates `data`; it is read only when it holds the whole structure, and
    // freed once.
    unsafe {
        let server = WTS_CURRENT_SERVER_HANDLE;
        let session = WTS_CURRENT_SESSION;
        let class = WTSSessionInfoEx;
        if WTSQuerySessionInformationW(server, session, class, &mut data, &mut size) == 0 {
            return false;
        }
        let info = data.cast::<WTSINFOEXW>();
        let locked = !info.is_null()
            && size as usize >= std::mem::size_of::<WTSINFOEXW>()
            && (*info).Level == 1
            && (*info).Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_LOCK as i32;
        WTSFreeMemory(data.cast());
        locked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsip_core::profile::Profile;
    use std::cell::RefCell;

    const PASSWORD: &str = "a long sentence";

    struct Test {
        store: Store,
        book: Shared,
        folder: PathBuf,
    }

    impl Test {
        fn new(name: &str) -> Self {
            let folder = format!("bsip-book-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(folder);
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            let store = Store::open(&folder.join("test.db")).unwrap();
            let book = Shared::new(load(&store).unwrap());
            Self { store, book, folder }
        }

        fn ask(&mut self, ask: Ask) -> Vec<News> {
            let news = RefCell::new(vec![]);
            answer(&mut self.store, &self.book, ask, &|n| news.borrow_mut().push(n)).unwrap();
            news.into_inner()
        }

        /// Creates the profiles and returns the recovery key.
        fn create(&mut self) -> RecoveryKey {
            let mut news = self.ask(Ask::Create(PASSWORD.into()));
            let Some(News::Key(key)) = news.pop() else { panic!("{news:?}") };
            key
        }

        fn save(&mut self, customer: &Customer) {
            let vault = self.book.vault().unwrap();
            let ask = Ask::Save(vault, Box::new(customer.clone()), Files::default());
            assert!(matches!(self.ask(ask)[..], [News::Saved]));
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    fn customer() -> Customer {
        let mut customer = Customer::new("Sample Ltd");
        let mut one = Profile::new(0, "Office");
        one.notes = "first".into();
        customer.profiles.push(one);
        customer
    }

    #[test]
    fn it_locks_without_the_user_and_with_windows() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut book = Book::new(start);
        assert!(!book.must_lock(at(9999), true), "nothing is open");
        let (_, vault, _) = Vault::create(PASSWORD, cost()).unwrap();
        book.opened(Open::new(vault, vec![]), start);
        assert!(!book.must_lock(at(299), false) && book.must_lock(at(300), false));
        book.used(at(299));
        assert!(!book.must_lock(at(598), false) && book.must_lock(at(599), false));
        assert_eq!(book.left(at(589)), Duration::from_secs(10));
        assert!(book.must_lock(at(300), true));
        book.with_windows = false;
        assert!(!book.must_lock(at(300), true));
    }

    #[test]
    fn each_wrong_password_takes_longer() {
        let start = Instant::now();
        let mut book = Book::new(start);
        let mut waits = vec![];
        for _ in 0..7 {
            book.was_wrong(start);
            waits.push(book.wait(start).unwrap().as_secs());
        }
        assert_eq!(waits, [5, 10, 20, 40, 60, 60, 60]);
        assert!(book.wait(start + Duration::from_secs(60)).is_none());
    }

    #[test]
    fn a_password_opens_and_a_wrong_one_does_not() {
        let mut t = Test::new("open");
        t.create();
        t.save(&customer());
        t.book.close();
        assert!(t.book.lock().open.is_none());
        assert!(matches!(t.ask(Ask::Unlock("a wrong sentence".into()))[..], [News::Wrong]));
        assert!(t.book.lock().open.is_none() && t.book.lock().wait(Instant::now()).is_some());
        let news = t.ask(Ask::Unlock(PASSWORD.into()));
        assert!(matches!(news[..], [News::Opened { damaged: 0, draft: None }]), "{news:?}");
        let book = t.book.lock();
        assert_eq!(book.open.as_ref().unwrap().customers[0].name, "Sample Ltd");
        assert!(book.wait(Instant::now()).is_none());
    }

    #[test]
    fn a_new_password_and_the_recovery_key() {
        let mut t = Test::new("change");
        let key = t.create();
        assert!(!t.book.lock().key_is_kept, "until the user says so");
        t.ask(Ask::KeyIsKept);
        assert!(load(&t.store).unwrap().key_is_kept);
        let new: Secret = "another sentence".into();
        let news = t.ask(Ask::ChangePassword("a wrong sentence".into(), new.clone()));
        assert!(matches!(news[..], [News::Wrong]));
        let news = t.ask(Ask::ChangePassword(PASSWORD.into(), new.clone()));
        assert!(matches!(news[..], [News::PasswordChanged]));
        t.book.close();
        assert!(matches!(t.ask(Ask::Unlock(PASSWORD.into()))[..], [News::Wrong]));
        assert!(matches!(t.ask(Ask::TryKey(key.clone()))[..], [News::KeyFits(true)]));
        let news = t.ask(Ask::Recover(key.clone(), "a third sentence".into()));
        assert!(matches!(news[..], [News::Opened { .. }, News::Key(_)]), "{news:?}");
        assert!(matches!(t.ask(Ask::TryKey(key))[..], [News::KeyFits(false)]));
        assert!(matches!(t.ask(Ask::Check("a third sentence".into()))[..], [News::Checked]));
    }

    #[test]
    fn locking_keeps_what_was_not_saved() {
        let mut t = Test::new("draft");
        t.create();
        let mut one = customer();
        t.save(&one);
        assert!(t.book.close().is_none(), "nothing to keep");
        t.ask(Ask::Unlock(PASSWORD.into()));
        one.profiles[0].notes = "second".into();
        t.book.lock().open.as_mut().unwrap().edit = Some(one);
        let draft = t.book.close().expect("the edit is kept");
        t.ask(draft);
        let mut news = t.ask(Ask::Unlock(PASSWORD.into()));
        let Some(News::Opened { draft: Some(draft), .. }) = news.pop() else { panic!() };
        assert_eq!(draft.profiles[0].notes, "second");
        {
            let book = t.book.lock();
            let open = book.open.as_ref().unwrap();
            assert_eq!(open.customers[0].profiles[0].notes, "first");
        }
        t.ask(Ask::DropDraft);
        t.book.close();
        let news = t.ask(Ask::Unlock(PASSWORD.into()));
        assert!(matches!(news[..], [News::Opened { draft: None, .. }]));
    }

    #[test]
    fn a_save_that_locking_overtakes_keeps_the_history() {
        let mut t = Test::new("late");
        t.create();
        let mut one = customer();
        t.save(&one);
        one.profiles[0].notes = "second".into();
        let vault = t.book.vault().unwrap();
        t.book.close();
        t.ask(Ask::Save(vault, Box::new(one), Files::default()));
        t.ask(Ask::Unlock(PASSWORD.into()));
        let book = t.book.lock();
        let history = &book.open.as_ref().unwrap().customers[0].profiles[0].history;
        assert!(history.iter().any(|c| *c.before == "first" && *c.after == "second"));
    }

    #[test]
    fn a_backup_opens_on_another_computer() {
        let mut t = Test::new("backup");
        t.create();
        let content = b"settings of the router".to_vec();
        let mut one = customer();
        let info = bsip_core::profile::FileInfo {
            id: 7,
            name: "router.cfg".into(),
            size: content.len() as u64,
            ..Default::default()
        };
        one.profiles[0].files.push(info);
        let vault = t.book.vault().unwrap();
        let files = Files { add: vec![(7, content.clone().into())], remove: vec![] };
        t.ask(Ask::Save(vault, Box::new(one), files));
        let path = t.folder.join("all.bsip");
        let backup = |replace| {
            let path = path.clone();
            Ask::Backup { customer: None, files: true, path, replace }
        };
        assert!(matches!(t.ask(backup(false))[..], [News::BackedUp(_)]));
        assert!(matches!(t.ask(backup(false))[..], [News::FileExists]), "it asks first");
        assert!(matches!(t.ask(backup(true))[..], [News::BackedUp(_)]));

        let mut other = Test::new("other");
        other.ask(Ask::Create("the password over there".into()));
        let Some(News::BackupRead(_, package)) = other.ask(Ask::ReadBackup(path)).pop() else {
            panic!()
        };
        let wrong = other.ask(Ask::OpenBackup(package, "the password over there".into())).pop();
        let Some(News::BackupWrong(package)) = wrong else { panic!() };
        assert!(other.book.lock().wait(Instant::now()).is_none());
        let opened = other.ask(Ask::OpenBackup(package, PASSWORD.into())).pop();
        let Some(News::BackupOpened(content_of)) = opened else { panic!() };
        let news = other.ask(Ask::Import(content_of, Choice::Keep));
        assert!(matches!(news[..], [News::Imported(1)]), "{news:?}");
        let vault = other.book.vault().unwrap();
        let (customers, _) = other.store.customers(&vault).unwrap();
        let file = &customers[0].profiles[0].files[0];
        assert_eq!(*other.store.file(&vault, file.id).unwrap(), content);
    }
}

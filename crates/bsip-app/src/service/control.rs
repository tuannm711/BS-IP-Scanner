//! What the window asks of Windows about the background service. Tests and the demonstration put
//! a fake in its place, so that they never install anything.

use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    NotInstalled,
    Stopped,
    Running,
}

pub trait Control: Send + Sync {
    fn status(&self) -> Status;
    /// The folder that the user and the service share. None where nothing may be installed.
    fn home(&self) -> Option<PathBuf>;
    /// The same when the data is there and this user can use it.
    fn shared(&self) -> Option<PathBuf> {
        self.home().filter(|home| home.join(crate::DATA_FILE).is_file())
    }
    /// Another user of this computer turned it on. This one cannot read its data.
    fn is_foreign(&self) -> bool {
        false
    }
    /// Puts the service in, or a newer one in its place, and makes the shared folder. Windows asks
    /// for administrator rights. The service does not run afterwards.
    fn install(&self) -> Result<(), String>;
    /// Stops the service and takes it out. Windows asks for administrator rights.
    fn remove(&self) -> Result<(), String>;
    fn start(&self) -> Result<(), String>;
    /// Starts the icon in the corner now and at every sign-in, or ends it for good.
    fn tray(&self, on: bool) -> Result<(), String>;
}

/// For a data folder that somebody chose: monitoring cannot be turned on there.
pub struct Never;

impl Control for Never {
    fn status(&self) -> Status {
        Status::NotInstalled
    }
    fn home(&self) -> Option<PathBuf> {
        None
    }
    fn install(&self) -> Result<(), String> {
        Err(crate::i18n::tr(
            "Phần mềm đang dùng thư mục dữ liệu riêng (BSIP_DATA_DIR).",
            "The app uses its own data folder (BSIP_DATA_DIR).",
        )
        .into())
    }
    fn remove(&self) -> Result<(), String> {
        Ok(())
    }
    fn start(&self) -> Result<(), String> {
        self.install()
    }
    fn tray(&self, _: bool) -> Result<(), String> {
        Ok(())
    }
}

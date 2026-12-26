//! Monitoring while the window is closed: the background service, how it is installed, and the
//! icon in the corner of the screen.

pub mod control;
pub mod glance;
pub mod host;
pub mod install;
pub mod log;
pub mod place;
pub mod secret;
pub mod switch;
pub mod telegram;
pub mod toast;
pub mod tray;
pub mod watch;

/// What this start of the exe is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    Window,
    /// The window of this exe, whatever is installed.
    Here,
    /// Remove the app; Windows or the settings asked for it.
    Uninstall,
    Service,
    Tray,
    /// With administrator rights, for the user with this SID.
    Install(String),
    Remove,
    /// A button of a notice was clicked.
    Link(String),
    /// Can this version read this copy of the data? Asked by the one before it.
    Check(String),
}

impl Start {
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Self {
        let mut args = args.into_iter();
        let (first, second) = (args.next().unwrap_or_default(), args.next().unwrap_or_default());
        match first.as_str() {
            crate::setup::HERE => Self::Here,
            crate::setup::UNINSTALL => Self::Uninstall,
            "--service" => Self::Service,
            "--tray" => Self::Tray,
            "--install" => Self::Install(second),
            "--remove" => Self::Remove,
            "--check" => Self::Check(second),
            "--link" => Self::Link(second),
            _ => Self::Window,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_say_what_to_do() {
        let start = |text: &str| Start::from_args(text.split_whitespace().map(str::to_string));
        assert_eq!(start(""), Start::Window);
        assert_eq!(start("--unknown"), Start::Window);
        assert_eq!(start("--here"), Start::Here);
        assert_eq!(start("--uninstall"), Start::Uninstall);
        assert_eq!(start("--service"), Start::Service);
        assert_eq!(start("--install S-1-5-21-1"), Start::Install("S-1-5-21-1".into()));
        assert_eq!(start("--link bsip-scanner:open"), Start::Link("bsip-scanner:open".into()));
    }
}

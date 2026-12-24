//! Starts programs of Windows for one device. They get only an address that the app itself has
//! read, never a name from the network, and the user signs in there, not here.

use std::net::Ipv4Addr;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const CREATE_NEW_CONSOLE: u32 = 0x10;

/// A program in the folder of Windows, so that no other one with the same name can be started.
fn path(file: &str) -> PathBuf {
    let folder = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(folder).join(file)
}

fn windows(file: &str) -> Command {
    Command::new(path(file))
}

fn start(command: &mut Command) {
    let _ = command.spawn();
}

/// The port of the web page to open, a secure one first.
pub fn web_port(ports: &[u16]) -> Option<u16> {
    [443, 8443, 80, 8080].into_iter().find(|n| ports.contains(n))
}

fn web_address(ip: Ipv4Addr, port: u16) -> String {
    match port {
        443 => format!("https://{ip}/"),
        8443 => format!("https://{ip}:8443/"),
        80 => format!("http://{ip}/"),
        _ => format!("http://{ip}:{port}/"),
    }
}

pub fn web(ip: Ipv4Addr, port: u16) {
    page(&web_address(ip, port));
}

/// `url` comes from [`web_address`] or [`typed_web`].
pub fn page(url: &str) {
    let handler = "url.dll,FileProtocolHandler";
    start(windows("System32\\rundll32.exe").args([handler, url]));
}

pub fn remote_desktop(ip: Ipv4Addr) {
    start(windows("System32\\mstsc.exe").arg(format!("/v:{ip}")));
}

/// In a window of its own, which stays open to show what went wrong.
pub fn ssh(ip: Ipv4Addr) {
    let mut command = windows("System32\\cmd.exe");
    command.arg("/k").arg(path("System32\\OpenSSH\\ssh.exe")).arg(ip.to_string());
    start(command.creation_flags(CREATE_NEW_CONSOLE));
}

pub fn shared_folders(ip: Ipv4Addr) {
    start(windows("explorer.exe").arg(format!("\\\\{ip}")));
}

/// The address of a web page that the user typed, or nothing when it is something else: Windows
/// would also start programs with it.
pub fn typed_web(text: &str) -> Option<String> {
    let text = text.trim();
    let rest = text.strip_prefix("https://").or(text.strip_prefix("http://"));
    let allowed = |c: char| c.is_ascii_alphanumeric() || "-._~:/?=&%#[]@+,".contains(c);
    let host = rest.unwrap_or(text);
    if host.is_empty() || !host.chars().all(allowed) || !host.starts_with(|c: char| c != '/') {
        return None;
    }
    // Something like `mailto:` or `file:` instead of a host with a port.
    let other = host.split('/').next().and_then(|h| h.rsplit_once(':'));
    let is_port = |p: &str| p.parse::<u16>().is_ok() || p.ends_with(']');
    if rest.is_none() && other.is_some_and(|(_, port)| !is_port(port)) {
        return None;
    }
    Some(if rest.is_some() { text.into() } else { format!("https://{text}") })
}

/// A path as people know it, without the name of the user.
pub fn shown(path: &Path) -> String {
    let own = std::env::var_os("LOCALAPPDATA").unwrap_or_default();
    match path.strip_prefix(&own) {
        Ok(rest) if !own.is_empty() => format!("%LOCALAPPDATA%\\{}", rest.display()),
        _ => path.display().to_string(),
    }
}

/// A text file, shown and not run.
pub fn text(path: &Path) {
    start(windows("System32\\notepad.exe").arg(path));
}

pub fn folder(path: &Path) {
    start(windows("explorer.exe").arg(path));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_pages_prefer_the_secure_port() {
        let ip = Ipv4Addr::new(10, 0, 0, 5);
        let address = |ports: &[u16]| web_port(ports).map(|p| web_address(ip, p));
        assert_eq!(address(&[22, 80, 443]).as_deref(), Some("https://10.0.0.5/"));
        assert_eq!(address(&[80, 8443]).as_deref(), Some("https://10.0.0.5:8443/"));
        assert_eq!(address(&[8080]).as_deref(), Some("http://10.0.0.5:8080/"));
        assert_eq!(address(&[22, 9100]), None);
    }

    #[test]
    fn only_web_pages_are_opened_from_typed_text() {
        let page = |text: &str| typed_web(text);
        assert_eq!(page(" https://192.168.1.1 ").as_deref(), Some("https://192.168.1.1"));
        assert_eq!(page("192.168.1.1:8443").as_deref(), Some("https://192.168.1.1:8443"));
        assert_eq!(page("http://nvr.example/a?b=1").as_deref(), Some("http://nvr.example/a?b=1"));
        let bad = ["", "calc.exe & x", "file:///C:/a.exe", "\\\\pc\\x", "C:\\a.exe", "mailto:a"];
        assert!(bad.iter().all(|text| page(text).is_none()));
    }
}

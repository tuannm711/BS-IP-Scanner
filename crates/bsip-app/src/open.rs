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
    let handler = "url.dll,FileProtocolHandler";
    start(windows("System32\\rundll32.exe").args([handler, &web_address(ip, port)]));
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
}

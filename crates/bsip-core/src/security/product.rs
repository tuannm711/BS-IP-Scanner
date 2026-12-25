//! The name and the version of a program, read out of what it says about itself.

/// A program or a device with its version, which is empty when it does not tell.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Product {
    pub name: String,
    pub version: String,
}

impl Product {
    pub fn new(name: &str, version: &str) -> Self {
        Self { name: name.into(), version: version.into() }
    }

    /// The name in the file of weaknesses.
    pub fn key(&self) -> String {
        key(&self.name)
    }

    pub fn text(&self) -> String {
        [self.name.as_str(), &self.version].join(" ").trim().into()
    }
}

/// Letters and digits only, in small letters.
pub fn key(name: &str) -> String {
    name.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}

/// How programs call themselves, and how the app calls them.
const KNOWN: [(&str, &str); 34] = [
    ("OpenSSH_for_Windows", "OpenSSH"),
    ("OpenSSH", "OpenSSH"),
    ("dropbear", "Dropbear"),
    ("ROSSSH", "MikroTik RouterOS"),
    ("libssh", "libssh"),
    ("Apache-Coyote", "Tomcat"),
    ("Apache", "Apache"),
    ("nginx", "nginx"),
    ("lighttpd", "lighttpd"),
    ("Microsoft-IIS", "IIS"),
    ("OpenSSL", "OpenSSL"),
    ("PHP", "PHP"),
    ("GoAhead", "GoAhead"),
    ("mini_httpd", "mini_httpd"),
    ("thttpd", "thttpd"),
    ("Boa", "Boa"),
    ("RomPager", "RomPager"),
    ("Jetty", "Jetty"),
    ("micro_httpd", "micro_httpd"),
    ("vsFTPd", "vsftpd"),
    ("ProFTPD", "ProFTPD"),
    ("Pure-FTPd", "Pure-FTPd"),
    ("FileZilla Server", "FileZilla Server"),
    ("Serv-U", "Serv-U"),
    ("Microsoft FTP Service", "IIS"),
    ("MikroTik FTP server", "MikroTik RouterOS"),
    ("MikroTik", "MikroTik RouterOS"),
    ("Exim", "Exim"),
    ("Postfix", "Postfix"),
    ("Sendmail", "Sendmail"),
    ("Microsoft ESMTP", "Microsoft SMTP"),
    ("Dovecot", "Dovecot"),
    ("MariaDB", "MariaDB"),
    ("Hipcam", "Hipcam"),
];

/// Systems that repair errors without giving the program a new number.
const PATCHING: [(&str, &str); 9] = [
    ("Ubuntu", "Ubuntu"),
    ("Debian", "Debian"),
    ("deb", "Debian"),
    ("Raspbian", "Debian"),
    ("Red Hat", "Red Hat"),
    ("CentOS", "Red Hat"),
    ("Rocky", "Red Hat"),
    ("AlmaLinux", "Red Hat"),
    ("Fedora", "Fedora"),
];

/// Does this system repair errors without a new number?
pub fn patches_quietly(system: &str) -> bool {
    PATCHING.iter().any(|(_, name)| *name == system)
}

/// Where `word` stands in `text` on its own, whatever the size of the letters.
fn find(text: &str, word: &str) -> Option<usize> {
    let (text, word) = (text.to_ascii_lowercase(), word.to_ascii_lowercase());
    let is_letter = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphabetic());
    text.match_indices(&word).map(|(at, _)| at).find(|at| {
        !is_letter(text[..*at].chars().next_back())
            && !is_letter(text[at + word.len()..].chars().next())
    })
}

/// A version directly behind a name: `/2.4.52`, `_8.9p1`, ` 3.0.3)`, ` v1.2`.
fn version(rest: &str) -> String {
    let rest = rest.trim_start_matches(['/', '_', ' ', '-']);
    let lower = rest.get(..8).map(str::to_ascii_lowercase);
    let rest = if lower.as_deref() == Some("version ") { &rest[8..] } else { rest };
    let rest = rest.strip_prefix(['v', 'V']).unwrap_or(rest);
    if !rest.starts_with(|c: char| c.is_ascii_digit()) {
        return String::new();
    }
    let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '~');
    let end = rest.find(|c| !is_part(c)).unwrap_or(rest.len());
    rest[..end].trim_end_matches(['.', '_']).chars().take(40).collect()
}

/// The system that is named in a greeting.
pub fn system(text: &str) -> String {
    let named = PATCHING.iter().find(|(word, _)| {
        // "+deb12u3" is how Debian marks its own packages.
        if *word == "deb" { text.contains("+deb") } else { find(text, word).is_some() }
    });
    match named {
        Some((_, system)) => (*system).into(),
        None if text.contains("Windows") || text.contains("Win32") || text.contains("Win64") => {
            "Windows".into()
        }
        None => String::new(),
    }
}

/// Every known program in a text, in the order in which it names them.
pub fn known(text: &str) -> Vec<Product> {
    let mut found: Vec<(usize, Product)> = vec![];
    for (word, name) in KNOWN {
        let Some(at) = find(text, word) else { continue };
        if !found.iter().any(|(_, p)| p.name == name) {
            // Coyote counts its versions apart from Tomcat, and has said 1.1 for twenty years.
            let rest = if word == "Apache-Coyote" { "" } else { &text[at + word.len()..] };
            found.push((at, Product::new(name, &version(rest))));
        }
    }
    found.sort_by_key(|(at, _)| *at);
    // "Apache-Coyote" is not the Apache that everybody means.
    if found.iter().any(|(_, p)| p.name == "Tomcat") {
        found.retain(|(_, p)| p.name != "Apache");
    }
    found.into_iter().map(|(_, product)| product).collect()
}

/// The programs in the header `Server`. One that is not known keeps the name it gives itself.
pub fn server(header: &str) -> Vec<Product> {
    let out = known(header);
    if !out.is_empty() {
        return out;
    }
    let first = header.split([' ', '(', ',']).next().unwrap_or_default();
    let (name, rest) = first.split_once('/').unwrap_or((first, ""));
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let is_name = (2..=40).contains(&name.len())
        && name.chars().all(plain)
        && name.starts_with(|c: char| c.is_ascii_alphabetic());
    if is_name { vec![Product::new(name, &version(rest))] } else { vec![] }
}

/// The program in the first line of SSH, such as `SSH-2.0-OpenSSH_8.9p1 Ubuntu-3`.
pub fn ssh(line: &str) -> Vec<Product> {
    let out = known(line);
    if !out.is_empty() {
        return out;
    }
    let name = line.splitn(3, '-').nth(2).and_then(|rest| rest.split_whitespace().next());
    name.map(|name| {
        let (name, rest) = name.split_once('_').unwrap_or((name, ""));
        Product::new(name, &version(rest))
    })
    .into_iter()
    .collect()
}

/// What a device itself runs, from the maker and the firmware that it names.
pub fn device(vendor: &str, model: &str, firmware: &str) -> Vec<Product> {
    let lower = vendor.to_ascii_lowercase();
    let mut out = vec![];
    if lower.contains("hikvision") {
        // What counts there is the day of the build: "V5.5.82 build 190120".
        let build = find(firmware, "build").map(|at| version(&firmware[at + 5..]));
        out.push(Product::new("Hikvision", &build.unwrap_or_default()));
    }
    if lower.contains("mikrotik") {
        out.push(Product::new("MikroTik RouterOS", &version(firmware)));
    }
    if lower.contains("synology") {
        let dsm = find(firmware, "DSM").map_or(firmware, |at| &firmware[at + 3..]);
        out.push(Product::new("Synology DSM", &version(dsm)));
    }
    // Everything else is looked up by its model.
    if !model.is_empty() {
        let number = [firmware, firmware.rsplit(' ').next().unwrap_or_default()];
        let number = number.iter().map(|text| version(text)).find(|v| !v.is_empty());
        let maker = vendor.split([' ', '-']).next().unwrap_or_default();
        let bare = model.strip_prefix(maker).filter(|_| !maker.is_empty()).unwrap_or(model);
        out.push(Product::new(&format!("{} firmware", bare.trim()), &number.unwrap_or_default()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(products: Vec<Product>) -> Vec<String> {
        products.iter().map(Product::text).collect()
    }

    #[test]
    fn greetings_name_programs() {
        assert_eq!(texts(ssh("SSH-2.0-OpenSSH_8.9p1 Ubuntu-3ubuntu0.10")), ["OpenSSH 8.9p1"]);
        assert_eq!(texts(ssh("SSH-2.0-OpenSSH_for_Windows_8.1")), ["OpenSSH 8.1"]);
        assert_eq!(texts(ssh("SSH-2.0-dropbear_2012.55")), ["Dropbear 2012.55"]);
        assert_eq!(texts(ssh("SSH-2.0-dropbear")), ["Dropbear"]);
        assert_eq!(texts(ssh("SSH-2.0-Cisco-1.25")), ["Cisco-1.25"]);
        assert_eq!(texts(ssh("SSH-2.0-")), [""; 0]);
        let ftp = |text: &str| texts(known(text));
        assert_eq!(ftp("220 (vsFTPd 3.0.3)"), ["vsftpd 3.0.3"]);
        assert_eq!(ftp("220 ProFTPD 1.3.5e Server (Debian)"), ["ProFTPD 1.3.5e"]);
        assert_eq!(ftp("220 mail.firma.example ESMTP Exim 4.94.2 Fri"), ["Exim 4.94.2"]);
        assert_eq!(ftp("220 Approximate service"), [""; 0]);
    }

    #[test]
    fn a_web_server_names_all_it_has() {
        let all = server("Apache/2.4.52 (Ubuntu) OpenSSL/1.1.1f PHP/7.4.3");
        assert_eq!(texts(all), ["Apache 2.4.52", "OpenSSL 1.1.1f", "PHP 7.4.3"]);
        assert_eq!(texts(server("nginx")), ["nginx"]);
        assert_eq!(texts(server("Apache-Coyote/1.1")), ["Tomcat"]);
        assert_eq!(texts(server("DNVRS-Webs")), ["DNVRS-Webs"]);
        assert_eq!(texts(server("ACME-Web/4.2b (x)")), ["ACME-Web 4.2b"]);
        assert_eq!(texts(server("--- hidden ---")), [""; 0]);
    }

    #[test]
    fn systems_that_repair_quietly_are_known() {
        assert_eq!(system("SSH-2.0-OpenSSH_8.9p1 Ubuntu-3ubuntu0.10"), "Ubuntu");
        assert_eq!(system("SSH-2.0-OpenSSH_9.2p1+deb12u3"), "Debian");
        assert_eq!(system("Apache/2.4.6 (CentOS)"), "Red Hat");
        assert_eq!(system("Apache/2.4.58 (Win64)"), "Windows");
        assert_eq!(system("nginx"), "");
        assert!(patches_quietly("Red Hat") && !patches_quietly("Windows"));
        assert!(!patches_quietly(""));
    }

    #[test]
    fn devices_are_looked_up_by_build_or_model() {
        let build = device("Hikvision", "DS-2CD2043", "V5.5.82 build 190120");
        assert_eq!(texts(build), ["Hikvision 190120", "DS-2CD2043 firmware 5.5.82"]);
        assert_eq!(texts(device("Hikvision", "", "")), ["Hikvision"]);
        let router = device("DrayTek", "DrayTek Vigor2927", "4.4.2");
        assert_eq!((router[0].key().as_str(), router[0].version.as_str()),
            ("vigor2927firmware", "4.4.2"));
        assert_eq!(texts(device("Synology", "", "DSM 7.2-64570")), ["Synology DSM 7.2"]);
    }
}

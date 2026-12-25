//! The handover sheet and the paper with the recovery key: texts with their places on pages.
//! The preview and the printer paint the same pages.

use crate::i18n::{date, now, tr};
use crate::model::Row;
use crate::screens::profiles::{place, row_of};
use crate::trf;
use bsip_core::profile::vault::RecoveryKey;
use bsip_core::profile::{Customer, Profile, Secret};
use bsip_core::site::Site;

/// A4 in points, 72 to an inch.
pub const WIDTH: f32 = 595.0;
pub const HEIGHT: f32 = 842.0;
const LEFT: f32 = 48.0;
const RIGHT: f32 = WIDTH - 48.0;
const TOP: f32 = 48.0;
/// The number of the page stands below.
const BOTTOM: f32 = HEIGHT - 64.0;
const VALUE: f32 = LEFT + 142.0;
const LINE: f32 = 17.0;
/// The room for both signatures.
const SIGN: f32 = 110.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Style {
    Title,
    Head,
    Body,
    Code,
    Small,
    Key,
    /// One large number.
    Score,
}

/// The colours of areas on paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    /// Behind a text or a bar.
    Pale,
    Good,
    Warning,
    Bad,
}

impl Ink {
    /// Red, green and blue.
    pub fn rgb(self) -> (u8, u8, u8) {
        match self {
            Ink::Pale => (0xEE, 0xF0, 0xFA),
            Ink::Good => (0x0F, 0x8A, 0x55),
            Ink::Warning => (0xC8, 0x6A, 0x0A),
            Ink::Bad => (0xC9, 0x2A, 0x3E),
        }
    }
}

impl Style {
    pub fn size(self) -> f32 {
        match self {
            Style::Title => 16.0,
            Style::Head => 12.5,
            Style::Body => 10.5,
            Style::Code => 10.0,
            Style::Small => 9.5,
            Style::Key => 17.0,
            Style::Score => 30.0,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Piece {
    /// Left edge, middle of the line, whether it is grey.
    Text { x: f32, y: f32, text: Secret, style: Style, grey: bool },
    /// From the left to the right edge of the text.
    Line { y: f32 },
    /// A filled area: its left upper corner and its size.
    Area { x: f32, y: f32, width: f32, height: f32, ink: Ink },
}

#[derive(Debug, Clone, Default)]
pub struct Sheet {
    pub name: String,
    pub pages: Vec<Vec<Piece>>,
}

/// What goes onto the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parts {
    pub customer: bool,
    pub internet: bool,
    pub items: bool,
    pub wifi: bool,
    pub ranges: bool,
    pub access: bool,
    pub wifi_passwords: bool,
    pub passwords: bool,
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            customer: true,
            internet: true,
            items: true,
            wifi: true,
            ranges: true,
            access: false,
            wifi_passwords: true,
            passwords: false,
        }
    }
}

impl Parts {
    /// Whether a password will be printed, so that the master password is needed.
    pub fn need_password(&self) -> bool {
        let all = self.internet || self.items || self.access;
        self.wifi && self.wifi_passwords || self.passwords && all
    }
}

/// The width of a text in points.
type Measure<'a> = &'a dyn Fn(&str, Style) -> f32;

/// Puts texts on pages of A4, one below the other.
pub struct Writer<'a> {
    sheet: Sheet,
    y: f32,
    measure: Measure<'a>,
    /// At the right end below every page.
    foot: String,
}

impl<'a> Writer<'a> {
    pub fn new(name: &str, measure: Measure<'a>) -> Self {
        let sheet = Sheet { name: name.into(), pages: vec![vec![]] };
        Self { sheet, y: TOP, measure, foot: String::new() }
    }

    /// The title, what it is about, and the day at the right.
    pub fn top(&mut self, title: &str, below: &str, day: &str) {
        self.put(LEFT, TOP + 8.0, title, Style::Title, false);
        self.put(LEFT, TOP + 30.0, below, Style::Body, true);
        let x = RIGHT - (self.measure)(day, Style::Small);
        self.put(x, TOP + 30.0, day, Style::Small, true);
        self.y = TOP + 42.0;
    }

    /// Words over the whole width.
    pub fn text(&mut self, text: &str, style: Style) {
        for line in self.wrap(text, RIGHT - LEFT, style) {
            self.need(LINE);
            self.put(LEFT, self.y + LINE / 2.0, &line, style, style == Style::Small);
            self.y += LINE;
        }
    }

    fn new_page(&mut self) {
        self.sheet.pages.push(vec![]);
        self.y = TOP;
    }

    /// Starts another page when so much does not fit any more.
    fn need(&mut self, height: f32) {
        if self.y + height > BOTTOM {
            self.new_page();
        }
    }

    fn put(&mut self, x: f32, y: f32, text: &str, style: Style, grey: bool) {
        let piece = Piece::Text { x, y, text: text.into(), style, grey };
        if let Some(page) = self.sheet.pages.last_mut() {
            page.push(piece);
        }
    }

    fn line(&mut self) {
        let y = self.y;
        self.sheet.pages.last_mut().into_iter().for_each(|p| p.push(Piece::Line { y }));
    }

    pub fn head(&mut self, title: &str) {
        // Never alone at the end of a page.
        self.need(60.0);
        self.y += 5.0;
        self.line();
        self.put(LEFT, self.y + 15.0, title, Style::Head, false);
        self.y += 28.0;
    }

    /// Breaks a text between words, and inside a word that is longer than the line.
    fn wrap(&self, text: &str, width: f32, style: Style) -> Vec<Secret> {
        // Letters are a little wider on some printers and in some sizes of the preview.
        let width = width * 0.98;
        let mut lines = vec![];
        for part in text.lines() {
            let mut line = Secret::default();
            for word in part.split_whitespace() {
                let gap = if line.is_empty() { "" } else { " " };
                let longer = Secret(format!("{}{gap}{word}", *line));
                if (self.measure)(&longer, style) <= width {
                    line = longer;
                    continue;
                }
                if !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                for c in word.chars() {
                    line.push(c);
                    if (self.measure)(&line, style) > width {
                        line.pop();
                        lines.push(std::mem::take(&mut line));
                        line.push(c);
                    }
                }
            }
            lines.push(line);
        }
        lines
    }

    pub fn row(&mut self, name: &str, value: &str, style: Style) {
        if value.trim().is_empty() {
            return;
        }
        let names = self.wrap(name, VALUE - LEFT - 10.0, Style::Body);
        let values = self.wrap(value.trim(), RIGHT - VALUE, style);
        let lines = names.len().max(values.len());
        // Short ones stay on one page.
        self.need(LINE * lines.min(4) as f32);
        for i in 0..lines {
            self.need(LINE);
            let y = self.y + LINE / 2.0;
            if let Some(name) = names.get(i) {
                self.put(LEFT, y, name, Style::Body, true);
            }
            if let Some(value) = values.get(i) {
                self.put(VALUE, y, value, style, false);
            }
            self.y += LINE;
        }
    }

    fn area(&mut self, x: f32, y: f32, width: f32, height: f32, ink: Ink) {
        let piece = Piece::Area { x, y, width, height, ink };
        self.sheet.pages.last_mut().into_iter().for_each(|p| p.push(piece.clone()));
    }

    /// A large number in a box, with some lines beside it. The first one is a headline.
    pub fn score(&mut self, number: &str, of: &str, lines: &[String]) {
        let left = LEFT + 128.0;
        let texts: Vec<_> = lines
            .iter()
            .enumerate()
            .flat_map(|(i, text)| {
                let style = if i == 0 { Style::Head } else { Style::Body };
                let lines = self.wrap(text, RIGHT - left - 16.0, style);
                lines.into_iter().map(move |line| (line, style))
            })
            .collect();
        let height = (texts.len() as f32 * LINE + 24.0).max(66.0);
        self.need(height + 10.0);
        self.y += 8.0;
        let top = self.y;
        self.area(LEFT, top, RIGHT - LEFT, height, Ink::Pale);
        let middle = top + height / 2.0;
        self.put(LEFT + 16.0, middle, number, Style::Score, false);
        let x = LEFT + 22.0 + (self.measure)(number, Style::Score);
        self.put(x, middle + 8.0, of, Style::Body, true);
        let first = middle - (texts.len() as f32 - 1.0) * LINE / 2.0;
        for (i, (line, style)) in texts.iter().enumerate() {
            self.put(left, first + i as f32 * LINE, line, *style, false);
        }
        self.y += height + 10.0;
    }

    /// A name, a bar that is filled to a share, and the numbers at the right.
    pub fn bar(&mut self, name: &str, share: f32, ink: Ink, numbers: &str) {
        self.need(LINE + 2.0);
        let y = self.y + LINE / 2.0;
        self.put(LEFT, y, name, Style::Body, false);
        let width = RIGHT - VALUE - 60.0;
        self.area(VALUE, y - 3.5, width, 7.0, Ink::Pale);
        if share > 0.0 {
            self.area(VALUE, y - 3.5, width * share.min(1.0), 7.0, ink);
        }
        let x = RIGHT - (self.measure)(numbers, Style::Body);
        self.put(x, y, numbers, Style::Body, false);
        self.y += LINE + 2.0;
    }

    /// Some room before the next thing.
    pub fn gap(&mut self) {
        self.y += 12.0;
    }

    /// A headline with a word at the right end, and a text below.
    pub fn point(&mut self, title: &str, end: &str, text: &str) {
        let room = (self.measure)(end, Style::Body) + 14.0;
        let titles = self.wrap(title, RIGHT - LEFT - room, Style::Head);
        let texts = self.wrap(text, RIGHT - LEFT, Style::Body);
        // The headline is never left alone at the end of a page.
        self.need(LINE * (titles.len() + texts.len().min(4) + 1) as f32);
        for (i, line) in titles.iter().enumerate() {
            self.put(LEFT, self.y + LINE / 2.0, line, Style::Head, false);
            if i == 0 {
                let x = RIGHT - (self.measure)(end, Style::Body);
                self.put(x, self.y + LINE / 2.0, end, Style::Body, false);
            }
            self.y += LINE;
        }
        for line in texts {
            self.need(LINE);
            self.put(LEFT, self.y + LINE / 2.0, &line, Style::Body, true);
            self.y += LINE;
        }
        self.y += 5.0;
    }

    /// The same words at the bottom of every page.
    pub fn sign(&mut self, text: &str) {
        self.foot = text.into();
    }

    fn centred(&mut self, middle: f32, y: f32, text: &str, style: Style, grey: bool) {
        let width = (self.measure)(text, style);
        self.put(middle - width / 2.0, y, text, style, grey);
    }

    pub fn finish(mut self) -> Sheet {
        let count = self.sheet.pages.len();
        for (i, page) in self.sheet.pages.iter_mut().enumerate() {
            let text = trf!("Trang {} trên {}", "Page {} of {}", i + 1, count);
            let (x, y) = (LEFT, HEIGHT - 36.0);
            let text = text.as_str().into();
            page.push(Piece::Text { x, y, text, style: Style::Small, grey: true });
            if !self.foot.is_empty() {
                let x = RIGHT - (self.measure)(&self.foot, Style::Small);
                let text = self.foot.as_str().into();
                page.push(Piece::Text { x, y, text, style: Style::Small, grey: true });
            }
        }
        self.sheet
    }
}

fn join(parts: &[&str]) -> String {
    let parts: Vec<_> = parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
    parts.join(", ")
}

pub fn handover(
    customer: &Customer,
    one: &Profile,
    (sites, rows): (&[Site], &[Row]),
    parts: Parts,
    measure: Measure,
) -> Sheet {
    let place = place(sites, one);
    let title = tr("Phiếu bàn giao hệ thống mạng", "Network handover sheet");
    let name = join(&[title, &place, &customer.name]);
    let sheet = Sheet { name, pages: vec![] };
    let mut w = Writer { sheet, y: 0.0, measure, foot: String::new() };
    let hidden = tr("Không in, hỏi người lắp đặt", "Not printed, ask the installer");
    let secret = |text: &Secret, print: bool| -> (Secret, Style) {
        match (text.is_empty(), print) {
            (true, _) => (Secret::default(), Style::Body),
            (_, true) => (text.clone(), Style::Code),
            (_, false) => (hidden.into(), Style::Body),
        }
    };
    w.new_page();
    w.put(LEFT, TOP + 8.0, title, Style::Title, false);
    let below = join(&[&place, &customer.name]);
    w.put(LEFT, TOP + 30.0, &below, Style::Body, true);
    let day = trf!("Ngày in {}", "Printed {}", date(now()));
    let x = RIGHT - measure(&day, Style::Small);
    w.put(x, TOP + 30.0, &day, Style::Small, true);
    w.y = TOP + 42.0;

    if parts.customer {
        w.head(tr("Khách hàng", "Customer"));
        w.row(tr("Địa chỉ", "Address"), &customer.address, Style::Body);
        for c in &customer.contacts {
            let text = join(&[&c.name, &c.role, &c.phone, &c.email]);
            w.row(tr("Liên hệ", "Contact"), &text, Style::Body);
        }
        let until = match one.warranty.trim() {
            "" => String::new(),
            day => trf!("bảo hành đến {}", "warranty until {}", day),
        };
        let text = join(&[&one.installed, &one.installer, &until]);
        w.row(tr("Lắp đặt", "Installed"), &text, Style::Body);
        w.row(tr("Ghi chú", "Notes"), &one.notes, Style::Body);
    }
    if parts.internet && !one.lines.is_empty() {
        w.head("Internet");
        for (i, l) in one.lines.iter().enumerate() {
            if i > 0 {
                w.y += 6.0;
            }
            let provider = join(&[&l.provider, &l.plan]);
            w.row(tr("Nhà cung cấp", "Provider"), &provider, Style::Body);
            w.row(tr("Số hợp đồng", "Contract"), &l.contract, Style::Code);
            w.row(tr("Hỗ trợ", "Support"), &l.support, Style::Code);
            let account = trf!("Tài khoản {}", "{} account", l.way);
            w.row(account.trim(), &l.user, Style::Code);
            let (text, style) = secret(&l.password, parts.passwords);
            w.row(tr("Mật khẩu", "Password"), &text, style);
            w.row(tr("IP tĩnh", "Static IP"), &l.address, Style::Code);
            w.row("Gateway, DNS", &join(&[&l.gateway, &l.dns]), Style::Code);
        }
    }
    if parts.wifi && !one.network.wifi.is_empty() {
        w.head("Wi-Fi");
        for wifi in &one.network.wifi {
            let (text, style) = secret(&wifi.password, parts.wifi_passwords);
            let none = tr("Không có mật khẩu", "No password");
            let text = if text.is_empty() { none.into() } else { text };
            w.row(&wifi.name, &text, style);
        }
    }
    let site = sites.iter().find(|s| one.site != 0 && s.key == one.site);
    let vlans = site.map(|s| s.vlans.as_slice()).unwrap_or_default();
    if parts.ranges && !(vlans.is_empty() && one.network.dhcp.is_empty()) {
        w.head(tr("VLAN và dải DHCP", "VLANs and DHCP ranges"));
        for v in vlans {
            let text = join(&[&v.name, &v.subnet, &v.purpose]);
            w.row(&format!("VLAN {}", v.number), &text, Style::Body);
        }
        for d in &one.network.dhcp {
            w.row(&format!("DHCP {}", d.vlan), &d.range, Style::Code);
        }
    }
    if parts.items && !one.items.is_empty() {
        w.head(tr("Thiết bị", "Devices"));
        for item in &one.items {
            let ip = row_of(item, rows).map_or(item.address.clone(), |r| r.ip.to_string());
            w.row(&item.name, &join(&[&item.model, &ip, &item.place]), Style::Body);
            for a in item.accounts.iter().filter(|_| parts.passwords) {
                let text = Secret(join(&[&a.user, &a.password]));
                w.row(tr("Tài khoản", "Account"), &text, Style::Code);
            }
        }
    }
    let net = &one.network;
    if parts.access {
        w.head(tr("Mở cổng, truy cập từ xa", "Open ports, remote access"));
        for f in &net.forwards {
            let name = trf!("Cổng {}", "Port {}", f.outside);
            w.row(&name, &f.inside, Style::Code);
        }
        let way = join(&[&net.remote.way, &net.remote.host]);
        w.row(tr("Truy cập từ xa", "Remote access"), &way, Style::Body);
        w.row(tr("Tài khoản", "Account"), &net.remote.user, Style::Code);
        let (text, style) = secret(&net.remote.password, parts.passwords);
        w.row(tr("Mật khẩu", "Password"), &text, style);
    }
    w.need(SIGN);
    let y = w.y + 26.0;
    let sign = tr("Ký và ghi rõ họ tên", "Signature and name");
    let sides = [
        (WIDTH * 0.29, tr("Bên bàn giao", "Handed over by")),
        (WIDTH * 0.71, tr("Bên nhận", "Received by")),
    ];
    for (middle, name) in sides {
        w.centred(middle, y, name, Style::Head, false);
        w.centred(middle, y + 62.0, sign, Style::Small, true);
    }
    w.finish()
}

/// The paper for the safe.
pub fn recovery(key: &RecoveryKey, measure: Measure) -> Sheet {
    let title = tr("Khoá khôi phục BS IP Scanner", "BS IP Scanner recovery key");
    let sheet = Sheet { name: title.into(), pages: vec![] };
    let mut w = Writer { sheet, y: 0.0, measure, foot: String::new() };
    w.new_page();
    w.put(LEFT, TOP + 8.0, title, Style::Title, false);
    let day = trf!("Tạo ngày {}", "Made on {}", date(now()));
    w.put(LEFT, TOP + 30.0, &day, Style::Body, true);
    w.y = TOP + 50.0;
    w.line();
    let groups = key.groups();
    for (i, half) in groups.chunks(4).enumerate() {
        let text = Secret(half.join("-"));
        w.centred(WIDTH / 2.0, w.y + 44.0 + 30.0 * i as f32, &text, Style::Key, false);
    }
    w.y += 110.0;
    w.line();
    w.y += 14.0;
    let text = tr(
        "Khoá này mở được hồ sơ khách hàng khi quên mật khẩu chính. Hãy cất ở nơi an toàn, không \
         để cùng máy tính. Khi khoá mới được tạo, tờ giấy này hết hiệu lực.",
        "This key opens the customer profiles when the master password is forgotten. Keep it in \
         a safe place, away from the computer. It stops working when a new key is made.",
    );
    for line in w.wrap(text, RIGHT - LEFT, Style::Body) {
        w.put(LEFT, w.y + LINE / 2.0, &line, Style::Body, false);
        w.y += LINE;
    }
    w.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsip_core::profile::vault::{Cost, Vault};
    use bsip_core::profile::{Account, Internet, Item, Wifi};

    fn measure(text: &str, style: Style) -> f32 {
        text.chars().count() as f32 * style.size() * 0.5
    }

    fn texts(sheet: &Sheet) -> Vec<String> {
        let all = sheet.pages.iter().flatten().filter_map(|p| match p {
            Piece::Text { text, .. } => Some(text.to_string()),
            Piece::Line { .. } | Piece::Area { .. } => None,
        });
        all.collect()
    }

    fn profile(items: usize) -> Profile {
        let mut one = Profile::new(0, "Văn phòng");
        let (user, password) = ("admin".into(), "mau-GW".into());
        let account = Account { user, password, ..Account::default() };
        one.items = (0..items)
            .map(|i| Item {
                name: format!("THIET-BI-{i}"),
                address: format!("10.0.0.{i}"),
                accounts: vec![account.clone()],
                ..Item::default()
            })
            .collect();
        let password: Secret = "mau-Wifi".into();
        one.network.wifi.push(Wifi { name: "Mẫu".into(), password, ..Wifi::default() });
        let password: Secret = "mau-PPPoE".into();
        one.lines.push(Internet { way: "PPPoE".into(), password, ..Internet::default() });
        one
    }

    #[test]
    fn only_chosen_passwords_are_printed() {
        let customer = Customer::new("Công ty Mẫu");
        let one = profile(2);
        let print = |parts| {
            let sheet = handover(&customer, &one, (&[], &[]), parts, &measure);
            texts(&sheet).join("|")
        };
        let usual = print(Parts::default());
        assert!(usual.contains("mau-Wifi"), "{usual}");
        assert!(!usual.contains("mau-PPPoE") && !usual.contains("mau-GW"), "{usual}");
        let all = print(Parts { passwords: true, wifi_passwords: false, ..Parts::default() });
        assert!(all.contains("mau-PPPoE") && all.contains("admin, mau-GW"), "{all}");
        assert!(!all.contains("mau-Wifi"));
        let none = Parts { wifi_passwords: false, ..Parts::default() };
        assert!(!none.need_password() && Parts::default().need_password());
    }

    #[test]
    fn a_short_row_is_not_cut_by_the_end_of_a_page() {
        // Every letter is ten units wide, so that the value needs three lines.
        let measure = |text: &str, _: Style| text.chars().count() as f32 * 10.0;
        for before in 0..60 {
            let mut w = Writer::new("Test", &measure);
            (0..before).for_each(|_| w.row("x", "y", Style::Body));
            w.row("name", &"abcdefghi ".repeat(9), Style::Body);
            let is_part = |p: &Piece| {
                matches!(p, Piece::Text { text, .. } if text.contains("abcdefghi"))
            };
            let sheet = w.finish();
            let pages = sheet.pages.iter().filter(|p| p.iter().any(is_part)).count();
            assert_eq!(pages, 1, "after {before} rows");
        }
    }

    #[test]
    fn long_lists_go_on_with_the_next_page() {
        let mut one = profile(90);
        one.notes = "từ ".repeat(300) + &"x".repeat(400);
        let customer = Customer::new("Công ty Mẫu");
        let sheet = handover(&customer, &one, (&[], &[]), Parts::default(), &measure);
        assert!(sheet.pages.len() >= 3);
        for piece in sheet.pages.iter().flatten() {
            if let Piece::Text { x, y, text, style, .. } = piece {
                assert!(*y < HEIGHT - 30.0 && *x >= LEFT);
                assert!(x + measure(text, *style) <= RIGHT + 1.0, "{}", **text);
            }
        }
        let all = texts(&sheet);
        assert!((0..90).all(|i| all.contains(&format!("THIET-BI-{i}"))));
        let last = format!("Trang {0} trên {0}", sheet.pages.len());
        assert!(all.contains(&last), "{last}");
    }

    #[test]
    fn the_paper_has_the_whole_key() {
        let (_, _, key) = Vault::create("mot cau du dai", Cost { kib: 8, passes: 1 }).unwrap();
        let all = texts(&recovery(&key, &measure)).join(" ");
        assert!(key.groups().iter().all(|g| all.contains(g)));
    }
}

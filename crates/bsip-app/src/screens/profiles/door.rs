//! What stands in place of the profiles while they are locked, and before the first password.

use super::{parts, Act};
use crate::app::{App, Screen, Then};
use crate::book::Ask;
use crate::i18n::tr;
use crate::screens::dialogs::{action, actions, field, violet};
use crate::screens::scan::hint_box;
use crate::theme::{self, pal, Kind, Tone};
use crate::{icons, trf};
use bsip_core::profile::vault::{strength, RecoveryKey, SHORTEST_PASSWORD};
use bsip_core::profile::Secret;
use eframe::egui::{vec2, CornerRadius, Frame, Id, Margin, Rect, Sense, Stroke, Ui};
use std::time::Duration;

/// What the user types to get in.
#[derive(Default)]
pub struct Door {
    pub password: Secret,
    pub again: Secret,
    pub key: Secret,
    /// The user has forgotten the master password.
    pub recover: bool,
    pub wrong: bool,
    /// Whether the recovery key opens the profiles, once that is known, and for which text.
    pub fits: Option<bool>,
    asked: bool,
}

/// The state of the book that the door needs.
#[derive(Clone, Copy)]
pub struct State {
    pub exists: bool,
    pub busy: bool,
    pub wait: Option<Duration>,
}

/// A card in the middle of the screen. It scrolls when the window is too low.
fn card(ui: &mut Ui, rect: Rect, width: f32, name: &str, add: impl FnOnce(&mut Ui)) {
    let id = Id::new(("door", name));
    let height = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(400.0);
    theme::page(ui, rect, name, |ui| {
        ui.add_space(((rect.height() - height) / 2.0).max(0.0));
        ui.horizontal(|ui| {
            ui.add_space(((rect.width() - width) / 2.0).max(0.0));
            let frame = Frame::new()
                .fill(pal().surface)
                .stroke(Stroke::new(1.0_f32, pal().border))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(28));
            let shown = frame.show(ui, |ui| {
                ui.set_width(width - 58.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 16.0;
                    add(ui);
                });
            });
            ui.data_mut(|d| d.insert_temp(id, shown.response.rect.height()));
        });
    });
}

/// Four bars and a word for how good a new password is.
fn strength_bars(ui: &mut Ui, password: &str) {
    let p = pal();
    let level = usize::from(strength(password));
    let count = password.chars().count();
    let words = [
        tr("Chưa nhập", "Nothing typed"),
        tr("Quá ngắn", "Too short"),
        tr("Yếu", "Weak"),
        tr("Khá mạnh", "Fairly strong"),
        tr("Mạnh", "Strong"),
    ];
    let word = match (level, count >= SHORTEST_PASSWORD) {
        (1, true) => words[2],
        _ => words[level],
    };
    let text = trf!("{}, {} ký tự", "{}, {} characters", word, count);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let text_w = theme::width_of(ui, &text, theme::regular(12.5)).max(110.0) + 10.0;
    let width = (rect.width() - text_w - 30.0) / 4.0;
    for i in 0..4 {
        let min = rect.left_center() + vec2((width + 10.0) * i as f32, -2.0);
        let color = if i < level { p.accent_fill } else { p.border };
        let bar = Rect::from_min_size(min, vec2(width, 4.0));
        ui.painter().rect_filled(bar, CornerRadius::same(2), color);
    }
    let at = rect.right_center() - vec2(text_w - 10.0, 0.0);
    theme::text(ui.painter(), at, text_w, &text, theme::regular(12.5), p.text2);
}

/// Both fields for a new master password. True when it can be used.
pub fn new_password(ui: &mut Ui, password: &mut Secret, again: &mut Secret, bars: bool) -> bool {
    let label = tr("Mật khẩu chính mới", "New master password");
    parts::master_field(ui, if bars { master() } else { label }, password, false);
    if bars {
        strength_bars(ui, password);
    }
    let label = tr("Nhập lại mật khẩu chính mới", "The new master password again");
    let first = tr("Nhập lại mật khẩu chính", "The master password again");
    let width = ui.available_width();
    parts::secret_field(ui, if bars { first } else { label }, again, width);
    let long = password.chars().count() >= SHORTEST_PASSWORD;
    let same = **password == **again;
    let (text, bad) = if !again.is_empty() && !same {
        (tr("Hai lần nhập chưa giống nhau.", "The two are not the same yet."), long)
    } else {
        let text = tr(
            "Ít nhất 12 ký tự. Một câu dài dễ nhớ tốt hơn một từ khó nhớ.",
            "At least 12 characters. A long sentence is better than a difficult word.",
        );
        (text, false)
    };
    let color = if bad { Tone::Bad.colors().1 } else { pal().text2 };
    theme::label(ui, text, theme::regular(12.5), color);
    long && same
}

pub fn master() -> &'static str {
    tr("Mật khẩu chính", "Master password")
}

/// The line below a wrong password, with the time to wait.
pub fn wrong_line(ui: &mut Ui, wrong: bool, wait: Option<Duration>) {
    if !wrong {
        return;
    }
    let text = match wait {
        Some(left) => trf!(
            "Mật khẩu chính chưa đúng. Thử lại sau {} giây.",
            "This is not the master password. Try again in {} seconds.",
            left.as_secs() + 1
        ),
        None => tr("Mật khẩu chính chưa đúng.", "This is not the master password.").into(),
    };
    ui.horizontal(|ui| {
        let color = Tone::Bad.colors().1;
        let (at, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
        theme::icon(ui.painter(), icons::ERROR, at.center(), 16.0, color);
        theme::label(ui, &text, theme::regular(13.5), color);
    });
}

impl App {
    /// The part of the Profiles screen below its head, while nothing is open.
    pub fn door(&mut self, ui: &mut Ui, rect: Rect, state: State) -> Vec<Act> {
        let mut door = std::mem::take(&mut self.profiles_ui.door);
        let mut acts = vec![];
        // A question above the screen gets the keyboard and the Enter key.
        ui.add_enabled_ui(self.dialog.is_none(), |ui| match (state.exists, door.recover) {
            (false, _) => first(ui, rect, &mut door, state, &mut acts),
            (true, true) => recover(ui, rect, &mut door, state, &mut acts),
            (true, false) => locked(ui, rect, &mut door, state, &mut acts),
        });
        self.profiles_ui.door = door;
        acts
    }
}

fn first(ui: &mut Ui, rect: Rect, door: &mut Door, state: State, acts: &mut Vec<Act>) {
    card(ui, rect, 560.0, "first", |ui| {
        let about = tr(
            "Hồ sơ giữ tài khoản và mật khẩu của khách hàng nên được mã hoá. Mật khẩu chính là \
             chìa để mở.",
            "Profiles hold accounts and passwords of customers, so they are encrypted. The \
             master password opens them.",
        );
        let title = tr("Tạo mật khẩu chính", "Create the master password");
        parts::head(ui, icons::LOCK, violet(), title, about);
        let ready = new_password(ui, &mut door.password, &mut door.again, true);
        let text = tr(
            "Phần mềm không lưu mật khẩu này. Nếu quên mật khẩu chính và mất cả khoá khôi phục \
             thì không ai mở lại được hồ sơ, kể cả người viết phần mềm.",
            "The app does not store this password. If you forget it and lose the recovery key \
             as well, nobody can open the profiles again, not even the maker of the app.",
        );
        hint_box(ui, Tone::Warning, Some(icons::WARNING), text);
        let text = tr(
            "Phần mềm độc hại trên chính máy này vẫn đọc được hồ sơ trong lúc hồ sơ đang mở. \
             Bước tiếp theo: cất khoá khôi phục.",
            "Malware on this computer can still read the profiles while they are open. Next \
             step: keep the recovery key.",
        );
        theme::label(ui, text, theme::regular(12.5), pal().text2);
        let go = action(Kind::Primary, tr("Tiếp tục", "Continue"), true);
        let later = action(Kind::Secondary, tr("Để sau", "Later"), true);
        match actions(ui, &[later, go.enabled(ready && !state.busy)]) {
            Some(0) => {
                (door.password, door.again) = Default::default();
                acts.push(Act::Go(Then::Go(Screen::Scan)));
            }
            Some(_) => acts.push(Act::Slow(Ask::Create(door.password.clone()))),
            None => {}
        }
    });
}

fn locked(ui: &mut Ui, rect: Rect, door: &mut Door, state: State, acts: &mut Vec<Act>) {
    card(ui, rect, 480.0, "locked", |ui| {
        let title = tr("Hồ sơ đang khoá", "The profiles are locked");
        let about = tr(
            "Nhập mật khẩu chính để xem thông tin khách hàng và tài khoản.",
            "Enter the master password to see customers and accounts.",
        );
        parts::head(ui, icons::LOCK, violet(), title, about);
        let before = door.password.clone();
        parts::master_field(ui, master(), &mut door.password, door.wrong);
        // The message stays while the user has to wait.
        door.wrong &= state.wait.is_some() || before == door.password;
        wrong_line(ui, door.wrong, state.wait);
        let ready = !door.password.is_empty() && !state.busy && state.wait.is_none();
        let label = match state.busy {
            true => tr("Đang mở", "Opening"),
            false => tr("Mở khoá", "Unlock"),
        };
        if actions(ui, &[action(Kind::Primary, label, true).enabled(ready)]).is_some() {
            acts.push(Act::Slow(Ask::Unlock(door.password.clone())));
        }
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
        let text = tr("Quên mật khẩu chính?", "Forgot the master password?");
        let at = line.left_center();
        theme::text(ui.painter(), at, 200.0, text, theme::regular(13.5), pal().text2);
        let label = tr("Dùng khoá khôi phục", "Use the recovery key");
        let button = theme::button(Kind::Soft, label).icon(icons::KEY);
        if theme::at_right(ui, line, |ui| ui.add(button)).clicked() {
            *door = Door { recover: true, ..Door::default() };
        }
        let text = match door.wrong {
            true => tr(
                "Mỗi lần sai, thời gian chờ dài thêm, tối đa 60 giây. Hồ sơ không bao giờ bị xoá \
                 vì nhập sai.",
                "After each wrong password the wait gets longer, up to 60 seconds. Profiles are \
                 never deleted for wrong passwords.",
            ),
            false => tr(
                "Vẫn quét mạng, xem thiết bị và địa điểm được khi hồ sơ đang khoá.",
                "Scanning, devices and sites work while the profiles are locked.",
            ),
        };
        theme::label(ui, text, theme::regular(12.5), pal().text2);
    });
}

fn recover(ui: &mut Ui, rect: Rect, door: &mut Door, state: State, acts: &mut Vec<Act>) {
    card(ui, rect, 560.0, "recover", |ui| {
        let title = tr("Dùng khoá khôi phục", "Use the recovery key");
        let about = tr(
            "Nhập khoá đã cất, rồi đặt mật khẩu chính mới.",
            "Enter the key that you kept, then set a new master password.",
        );
        parts::head(ui, icons::KEY, violet(), title, about);
        let before = door.key.clone();
        let label = tr("Khoá khôi phục", "Recovery key");
        let hint = "XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX";
        let width = ui.available_width();
        field(ui, label, &mut door.key, hint, width, true);
        if before != door.key {
            (door.fits, door.asked) = (None, false);
        }
        let key = RecoveryKey::read(&door.key);
        if let (Some(key), None, false) = (&key, door.fits, door.asked || state.busy) {
            door.asked = true;
            acts.push(Act::Slow(Ask::TryKey(key.clone())));
        }
        let (icon, tone, text) = match (door.fits, &key) {
            (Some(true), _) => (Some(icons::CHECK), Tone::Good, tr("Khoá đúng", "The key fits")),
            (Some(false), _) => {
                (Some(icons::ERROR), Tone::Bad, tr("Khoá chưa đúng", "The key does not fit"))
            }
            (None, Some(_)) => (None, Tone::Neutral, tr("Đang kiểm tra", "Checking")),
            (None, None) => {
                (None, Tone::Neutral, tr("Khoá có 32 chữ và số", "The key has 32 characters"))
            }
        };
        ui.horizontal(|ui| {
            let color = if tone == Tone::Neutral { pal().text2 } else { tone.colors().1 };
            if let Some(icon) = icon {
                let (at, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
                theme::icon(ui.painter(), icon, at.center(), 16.0, color);
            }
            theme::label(ui, text, theme::regular(13.5), color);
        });
        let fits = door.fits == Some(true);
        let ready = ui
            .add_enabled_ui(fits, |ui| {
                ui.spacing_mut().item_spacing.y = 16.0;
                new_password(ui, &mut door.password, &mut door.again, false)
            })
            .inner;
        let text = tr(
            "Khoá cũ hết hiệu lực sau bước này. Phần mềm tạo khoá khôi phục mới để bạn cất lại.",
            "The old key stops working after this. The app makes a new recovery key for you.",
        );
        theme::label(ui, text, theme::regular(12.5), pal().text2);
        let set = action(Kind::Primary, tr("Đặt mật khẩu mới", "Set the new password"), true);
        let back = action(Kind::Secondary, tr("Quay lại", "Back"), true);
        match (actions(ui, &[back, set.enabled(fits && ready && !state.busy)]), key) {
            (Some(0), _) => *door = Door::default(),
            (Some(_), Some(key)) => {
                acts.push(Act::Slow(Ask::Recover(key, door.password.clone())));
            }
            _ => {}
        }
    });
}

//! Drives the real app through steps and saves a picture after each. Only in debug builds:
//! `BSIP_SHOTS="scan,devices,dark"` with `BSIP_SHOT_DIR`. A window with a graphics card cannot be
//! photographed from outside.

use crate::app::{App, Dialog, Screen, Then};
use crate::book::Ask;
use crate::screens::infra;
use bsip_core::security::judge::Issue;
use crate::screens::monitor::asks::{Bot, Choice, Plan as Schedule};
use crate::screens::monitor::View;
use crate::screens::profiles::asks::{self, Question};
use crate::screens::profiles::{Act, Tab};
use crate::settings::Theme;
use crate::sheet::Parts;
use crate::worker::End;
use bsip_core::monitor::Goal;
use bsip_core::profile::vault::{Cost, Vault};
use eframe::egui::{self, Event, PointerButton, ViewportCommand};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub struct Plan {
    folder: PathBuf,
    steps: VecDeque<String>,
    number: usize,
    /// Raw input to feed in, one batch per frame.
    input: VecDeque<Vec<Event>>,
    frames: u32,
    asked: bool,
}

impl Plan {
    pub fn from_env() -> Option<Self> {
        let steps = std::env::var("BSIP_SHOTS").ok()?;
        let folder = PathBuf::from(std::env::var("BSIP_SHOT_DIR").ok()?);
        let _ = std::fs::create_dir_all(&folder);
        let steps = steps.split(',').map(|s| s.trim().to_string()).collect();
        Some(Self { folder, steps, number: 0, input: [].into(), frames: 0, asked: false })
    }
}

impl Plan {
    /// Saves the picture that has come, and goes on to the next step.
    fn keep(&mut self, ctx: &egui::Context) {
        let picture = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        let Some(image) = picture else { return };
        let name = self.steps.pop_front().unwrap_or_default();
        let name: String =
            name.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        let file = self.folder.join(format!("{:02}-{name}.png", self.number));
        let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
        let _ = crate::png::write(&file, image.size[0], image.size[1], &pixels);
        self.number += 1;
        (self.frames, self.asked) = (0, false);
    }

    /// The same for a window with one card.
    pub fn drive_card(&mut self, ctx: &egui::Context, mut step: impl FnMut(&str)) {
        ctx.request_repaint();
        self.keep(ctx);
        let Some(now) = self.steps.front() else {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        };
        if self.frames == 0 {
            step(now);
        }
        self.frames += 1;
        if self.frames > 20 && !self.asked {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
            self.asked = true;
        }
    }
}

impl App {
    pub fn shot_input(&mut self, raw: &mut egui::RawInput) {
        if let Some(events) = self.shots.as_mut().and_then(|plan| plan.input.pop_front()) {
            raw.events.extend(events);
        }
    }

    /// `click@700:300` and `type@text` go through the same way as real input.
    fn step(&mut self, step: &str, ctx: &egui::Context) -> Vec<Vec<Event>> {
        let (name, value) = step.split_once(['@', '=']).unwrap_or((step, ""));
        let modifiers = egui::Modifiers::default();
        match name {
            "scan" => self.go(Screen::Scan),
            "devices" => self.go(Screen::Devices),
            "changes" => self.go(Screen::Changes),
            "compare" => {
                self.go(Screen::Changes);
                self.compare_ui.on = true;
            }
            "tools" => {
                self.go(Screen::Tools);
                self.tools_ui.tab = crate::screens::tools::Tab::Ping;
                value.split('+').for_each(|ip| self.add_ping(ip));
            }
            "place" => {
                self.go(Screen::Tools);
                self.tools_ui.tab = crate::screens::tools::Tab::Place;
                self.tools_ui.search.ask(value);
            }
            "trace" => self.start_trace(value),
            "minute" => crate::demo::fill_minute(&mut self.tools_ui.targets),
            "way" => {
                self.attempt(Then::Tool(crate::screens::tools::Tab::Way));
                self.tools_ui.way = Some(crate::demo_rate::way());
            }
            "servers" => self.attempt(Then::Tool(crate::screens::tools::Tab::Servers)),
            "speed" => self.attempt(Then::Tool(crate::screens::tools::Tab::Speed)),
            "assess" => {
                use crate::screens::assess::View;
                let check = bsip_core::assess::Check::from_code(value);
                self.attempt(crate::app::Then::Rate(match value {
                    "checks" => View::Checks,
                    "history" => View::History,
                    "" => View::Overview,
                    _ => View::Tasks,
                }));
                self.assess_ui.task = check;
            }
            "wish" => self.ask_assessment(),
            "assessing" => self.begin_assessing(&crate::screens::assess::asks::Wish {
                allowed: true,
                security: true,
                servers: true,
                ..Default::default()
            }),
            "scale" => self.dialog = Some(Dialog::Points),
            "leave" => {
                let check = bsip_core::assess::Check::Watched;
                self.dialog = Some(Dialog::LeaveOut { check, reason: String::new() });
            }
            "reportscore" => self.dialog = Some(Dialog::ExportAssessment(Default::default())),
            "partner" => self.dialog = Some(Dialog::Partner(Default::default())),
            "waiting" => self.wait_for_partner(),
            "internet" => {
                self.dialog = Some(Dialog::Internet { remember: true, then: None });
            }
            "allow" => {
                let server = std::net::Ipv4Addr::new(192, 168, 1, 88);
                self.dialog = Some(Dialog::AllowServer { server, note: String::new() });
            }
            "range" => {
                let text = "192.168.1.100-192.168.1.140".into();
                self.dialog = Some(Dialog::AddressRange { text });
            }
            "firewall" => self.dialog = Some(Dialog::Firewall),
            "sites" => self.go(Screen::Sites),
            "monitor" => self.go(Screen::Monitor),
            "infra" => {
                self.go(Screen::Infra);
                let (part, about) = value.split_once(':').unwrap_or((value, ""));
                let device = self.data.devices.iter().find(|d| d.ip.to_string() == about);
                let device = device.map_or(0, |d| d.id);
                let all = infra::View::default();
                self.show_infra(match part {
                    "gears" => infra::View::Gears,
                    "switch" => infra::View::Switch(device, None),
                    "vlans" => infra::View::Vlans,
                    "vlan" => infra::View::Vlan(about.parse().unwrap_or(1)),
                    _ => all,
                });
                self.infra_ui.gear = Some(device).filter(|d| *d > 0);
            }
            "shade" => {
                self.infra_ui.shade = match value.parse() {
                    Ok(vlan) => infra::Shade::Vlan(vlan),
                    Err(_) => infra::Shade::Speed,
                };
            }
            "safe" => {
                use crate::screens::security::View;
                let issue = Issue::from_code(value);
                self.attempt(crate::app::Then::Shield(match value {
                    "services" => View::Services,
                    "certificates" => View::Certificates,
                    "flaws" => View::Flaws,
                    _ => issue.map_or(View::Issues, View::Issue),
                }));
            }
            "accepted" => self.security_ui.accepted = true,
            "check" => {
                use crate::screens::security::asks::Wish;
                let wish = Wish { allowed: true, ..Wish::default() };
                self.dialog = Some(Dialog::Check(Box::new(wish)));
            }
            "checking" => {
                self.check_security(None, Default::default());
                self.dialog = Some(Dialog::Checking);
            }
            "stopcheck" => {
                self.guarding.iter().for_each(|r| r.stop.stop());
            }
            "risk" => {
                let issue = Issue::from_code(value).unwrap_or(Issue::Telnet);
                let title = crate::issues::title(issue).to_string();
                let risk = crate::screens::security::asks::Risk::new(issue, title);
                self.dialog = Some(Dialog::AcceptRisk(risk));
            }
            "dangernote" => {
                self.dialog = Some(Dialog::DangerNote { issue: Issue::Telnet, text: "".into() });
            }
            "said" => {
                let (ip, port) = value.split_once(':').unwrap_or_default();
                let device = self.data.devices.iter().find(|d| d.ip.to_string() == ip);
                let (device, port) = (device.map_or(0, |d| d.id), port.parse().unwrap_or(22));
                self.dialog = Some(Dialog::Service { device, port });
            }
            "flawfile" => self.open_file_dialog(),
            "reportsafe" => self.dialog = Some(Dialog::ExportSecurity(Default::default())),
            "update" => self.check_update(true),
            "stage" => {
                use crate::screens::update::Stage;
                use crate::update::Fault;
                self.update.stage = match value {
                    "loading" => Stage::Loading { have: 7_400_000, stop: Default::default() },
                    "ready" => Stage::Ready,
                    "installing" => Stage::Installing,
                    "untrusted" => Stage::Failed(Fault::Untrusted),
                    "readonly" => Stage::Failed(Fault::ReadOnly),
                    "broken" => {
                        let fault = Fault::DoesNotStart("reason.txt".into());
                        self.update_news(crate::update::News::Installed(Err(fault.clone())));
                        Stage::Failed(fault)
                    }
                    _ => Stage::Idle,
                };
                self.dialog = Some(Dialog::Update);
            }
            "offline" => {
                let answer = Err(crate::update::Fault::NoAnswer);
                self.update_news(crate::update::News::Checked(answer));
            }
            "updated" => {
                self.settings.update_notes = "Xem switch, cổng và VLAN qua SNMP\nSơ đồ mạng".into();
                self.dialog = Some(Dialog::Updated);
            }
            "install" => self.ask_to_install(),
            // Installs the app, and removes the one that is installed.
            "turn" if self.setup.state.as_ref().is_some_and(|s| s.here) => self.uninstall(),
            "turn" => self.install(true),
            "notinstalled" => self.show_failed_setup(),
            "installed" => self.dialog = Some(Dialog::Installed),
            "removebusy" => self.dialog = Some(Dialog::RemoveBusy { stopping: false }),
            "none" => self.dialog = None,
            "accesses" => self.dialog = Some(Dialog::Accesses),
            "access" => {
                let mut form = infra::asks::Form::new(self);
                form.version = value.parse().unwrap_or(2);
                self.dialog = Some(Dialog::Access(Box::new(form)));
            }
            "answers" => {
                self.ask_switches(None);
                self.dialog = Some(Dialog::Answers);
            }
            "record" => self.dialog = Some(Dialog::Record(infra::asks::Joint::new(None))),
            "export" => self.dialog = Some(Dialog::ExportInfra(Default::default())),
            "setup" => self.attempt(crate::app::Then::Watch(View::Setup)),
            "history" => {
                let ip = value.parse().ok();
                let device = self.data.devices.iter().find(|d| Some(d.ip) == ip);
                let goal = device.map_or(Goal::Internet, |d| Goal::Device(d.id));
                self.attempt(crate::app::Then::Watch(View::History(goal)));
            }
            "days" => self.monitor_ui.days = value.parse().unwrap_or(7),
            "turnon" => {
                let site = self.settings.site;
                self.dialog = Some(Dialog::TurnOn { site, allowed: true });
            }
            "turnoff" => {
                self.worker.read_history_size();
                self.dialog = Some(Dialog::TurnOff { only: None, delete: false });
            }
            "choose" => {
                let chosen = Choice::of(&self.watching.devices());
                self.dialog = Some(Dialog::Watched(chosen));
            }
            "plan" => {
                let form = Schedule::default();
                self.dialog = Some(Dialog::Schedule { index: None, form });
            }
            "telegram" => {
                self.dialog = Some(Dialog::Telegram(Bot::of(&self.settings)));
            }
            // What the service says, as if it had said it.
            "service" => {
                let service = &mut self.service.service;
                match value {
                    "old" => service.version = "0.0.1".into(),
                    "scan" => (service.done, service.total) = (62, 100),
                    "gone" => service.alive = crate::i18n::now() - 4_000,
                    "paused" => {
                        service.state = bsip_core::store::State::Paused;
                        service.paused_until = crate::i18n::now() + 50_000;
                    }
                    _ => service.state = bsip_core::store::State::Unclear,
                }
            }
            // Turns the wheel over the right half of the window.
            "scroll" => {
                let (far, side) = value.split_once(':').unwrap_or((value, "300"));
                let delta = egui::vec2(0.0, -far.parse().unwrap_or(400.0));
                let side = side.parse().unwrap_or(300.0);
                let at = ctx.screen_rect().center() + egui::vec2(side, 60.0);
                let unit = egui::MouseWheelUnit::Point;
                let wheel = Event::MouseWheel { unit, delta, modifiers };
                return vec![vec![Event::PointerMoved(at)], vec![wheel]];
            }
            "settings" => self.go(Screen::Settings),
            "start" => self.go(Screen::Start),
            "profiles" => self.go(Screen::Profiles),
            "ask" | "tab" | "find" | "item" | "locks" | "edit" => self.profile_step(name, value),
            "unlock" => self.worker.ask(Ask::Unlock(crate::demo::PASSWORD.into())),
            "lock" => self.perform(ctx, vec![Act::Lock]),
            "dark" => self.settings.theme = Theme::Dark,
            "light" => self.settings.theme = Theme::Light,
            "en" => self.settings.english = true,
            "vi" => self.settings.english = false,
            "name" => self.start_ui.name = value.into(),
            "search" => self.scan_ui.search = value.into(),
            "pick" => {
                value.parse().into_iter().for_each(|ip| self.scan_ui.choose(ip));
                let row = self.rows.iter().find(|r| Some(r.ip) == self.scan_ui.selected);
                self.devices_ui.selected = row.and_then(|r| r.device);
            }
            "run" | "running" => self.scan_clicked(),
            "targets" => self.scan_ui.targets = value.replace('+', ", "),
            "close" => self.attempt(crate::app::Then::Close),
            "lost" | "stopped" | "full" => {
                let end = if name == "lost" { End::NetworkLost } else { End::Stopped };
                if let Some(ended) = &mut self.ended {
                    ended.end = end;
                    if name == "full" {
                        ended.saved = Err("database or disk is full".into());
                    }
                }
            }
            "size" => {
                let size = value.split_once('x').and_then(|(w, h)| {
                    Some(egui::vec2(w.parse().ok()?, h.parse().ok()?))
                });
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(size.unwrap_or_default()));
            }
            "click" | "menu" => {
                let (x, y) = value.split_once(':').unwrap_or(("0", "0"));
                let pos = egui::pos2(x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0));
                let button = match name {
                    "menu" => PointerButton::Secondary,
                    _ => PointerButton::Primary,
                };
                let press = |pressed| Event::PointerButton { pos, button, pressed, modifiers };
                let moved = Event::PointerMoved(pos);
                return vec![vec![moved], vec![press(true)], vec![press(false)], vec![]];
            }
            "type" => return vec![vec![Event::Text(value.into())], vec![]],
            _ => {}
        }
        vec![]
    }

    /// Steps inside the open profiles.
    fn profile_step(&mut self, name: &str, value: &str) {
        let shared = self.book.clone();
        let mut book = shared.lock();
        if name == "locks" {
            let ago = book.idle.saturating_sub(Duration::from_secs(value.parse().unwrap_or(20)));
            return book.used(Instant::now() - ago);
        }
        let Some(open) = &mut book.open else { return };
        let Some((customer, profile)) = open.ui.chosen else { return };
        let saved = open.customer(customer).cloned();
        let Some((saved, one)) = saved.and_then(|c| Some((c.clone(), c.profile(profile)?.clone())))
        else {
            return;
        };
        let parts = Parts::default();
        let question = match (name, value) {
            ("tab", _) => {
                let all = [Tab::Overview, Tab::Internet, Tab::Items, Tab::Network, Tab::Files];
                let at: usize = value.parse().unwrap_or(0);
                open.ui.tab = all.get(at).copied().unwrap_or(Tab::History);
                return;
            }
            ("find", _) => return open.ui.search = value.into(),
            ("edit", _) => return open.edit = Some(saved),
            ("item", _) => {
                let item = one.items.iter().find(|i| i.name == value);
                return open.ui.item = item.map_or(0, |i| i.id);
            }
            (_, "key") => {
                let made = Vault::create("a password to look at", Cost { kib: 8, passes: 1 });
                let Ok((_, _, key)) = made else { return };
                Question::Key { key, kept: false }
            }
            (_, "password") => Question::Password,
            (_, "newkey") => Question::NewKey,
            (_, "customer") => asks::new_customer(&self.sites, &open.customers, None),
            (_, "item") => asks::new_item(self.rows.iter().find(|r| r.ip.octets()[3] == 88)),
            (_, "delete") => Question::Delete { customer, profile },
            (_, "file") => {
                let Some(f) = one.files.first() else { return };
                Question::DeleteFile { profile, file: f.id, name: f.name.clone() }
            }
            (_, "sheet") => Question::Sheet { parts, allowed: false },
            (_, "preview") => Question::Sheet { parts, allowed: true },
            (_, "backup") => asks::backup(),
            (_, "draft") => Question::Draft(Box::new(saved)),
            _ => {
                // A backup of the profiles, opened again.
                drop(book);
                let path = std::env::temp_dir().join("bsip-picture.bsip");
                let to = path.clone();
                let ask = Ask::Backup { customer: None, files: false, path: to, replace: true };
                self.worker.ask(ask);
                self.worker.ask(Ask::ReadBackup(path));
                return;
            }
        };
        open.ui.ask(question);
    }

    pub fn drive_shots(&mut self, ctx: &egui::Context) {
        let Some(mut plan) = self.shots.take() else { return };
        ctx.request_repaint();
        plan.keep(ctx);
        let Some(step) = plan.steps.front().cloned() else {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        };
        if plan.frames == 0 {
            plan.input = self.step(&step, ctx).into();
        }
        plan.frames += 1;
        // `running` is a picture in the middle of the scan, the others wait for its end.
        let busy = match step.as_str() {
            "running" => self.running.as_ref().is_none_or(|r| r.started.elapsed().as_secs() < 2),
            "close" | "removebusy" => false,
            _ => self.running.is_some() || self.wanted.is_some(),
        };
        let ready = plan.frames > 20 && plan.input.is_empty();
        if ready && !plan.asked && (!busy || plan.frames > 5_000) {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
            plan.asked = true;
        }
        self.shots = Some(plan);
    }
}

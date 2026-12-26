use super::alone::Card;
use super::{Gone, Met};
use crate::service::control::Status;
use crate::service::switch::tests::Fake;
use crate::setup::made_up::Pretend;
use crate::setup::{self, Remover, HERE};
use crate::worker::Outside;
use crate::{theme, DATA_FILE};
use bsip_core::store::{Peek, Store};
use eframe::egui::{self, vec2, Event, Key, Rect};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Test {
    ctx: egui::Context,
    folder: PathBuf,
    place: Arc<Pretend>,
    control: Arc<Fake>,
}

impl Test {
    fn new(name: &str, place: impl FnOnce(&std::path::Path) -> Pretend) -> Self {
        let folder = std::env::temp_dir().join(format!("bsip-card-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("own")).unwrap();
        crate::demo::fill(&folder.join("own").join(DATA_FILE)).unwrap();
        crate::i18n::set_english(true);
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let place = Arc::new(place(&folder));
        let control = Arc::new(Fake::new(folder.join("shared")));
        Self { ctx, folder, place, control }
    }

    fn outside(&self) -> Outside {
        let shelf = crate::update::made_up::Shelf::new(&self.folder.join("shelf"));
        shelf.takes(&setup::made_up::exe(crate::update::Version::own()));
        Outside {
            network: Arc::new(crate::demo::Demo { elsewhere: false, quick: true }),
            control: self.control.clone(),
            post: Arc::new(crate::demo::Nowhere),
            shop: Arc::new(shelf),
            place: self.place.clone(),
            own: self.folder.join("own"),
        }
    }

    /// Paints until a text is there, and checks that every one is English. The last button has
    /// the focus of the Enter key when it is a primary one.
    fn until(&self, card: &mut impl Card, text: &str, press: bool) -> bool {
        let start = Instant::now();
        let mut stays = true;
        let mut frame = |events: Vec<Event>| {
            let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(640.0, 600.0));
            let raw = egui::RawInput { screen_rect: Some(rect), events, ..Default::default() };
            let output = self.ctx.run(raw, |ctx| stays = card.show(ctx));
            let texts = output.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            });
            texts.collect::<Vec<_>>()
        };
        loop {
            let texts = frame(vec![]);
            assert!(texts.iter().all(|t| t.replace(crate::NAME, "").is_ascii()), "{texts:?}");
            if texts.iter().any(|t| t.contains(text)) {
                break;
            }
            assert!(start.elapsed().as_secs() < 30, "{text} in {texts:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
        if press {
            let event = |pressed| Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            };
            frame(vec![event(true), event(false)]);
        }
        stays
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn an_older_installed_one_is_replaced_and_opened() {
    let t = Test::new("older", |f| Pretend::with(f, "0.0.1"));
    let outside = t.outside();
    let own = outside.own.clone();
    *t.control.status.lock().unwrap() = Status::Running;
    let mut met = Met::new(setup::meet(t.place.as_ref()), &outside, own.clone()).unwrap();
    t.until(&mut met, "Monitoring is on", false);
    // The window of the installed one is open.
    let lock = crate::lock(&own).unwrap();
    t.until(&mut met, "Version 0.0.1 is installed", true);
    t.until(&mut met, "The installed app is open", false);
    drop(lock);
    assert!(!met.is_working());
    t.until(&mut met, "The installed app is open", true);
    let start = Instant::now();
    while !setup::waits() {
        assert!(start.elapsed().as_secs() < 30);
        let _ = t.ctx.run(Default::default(), |ctx| _ = met.show(ctx));
    }
    let (exe, argument) = setup::next().unwrap();
    assert_eq!(argument, Some(HERE));
    assert!(matches!(setup::meet(t.place.as_ref()), setup::Meeting::Same(same) if same == exe));
    assert!(own.join("backup").exists());
}

#[test]
fn a_newer_installed_one_is_only_opened() {
    let t = Test::new("newer", |f| Pretend::with(f, "99.0.0"));
    let outside = t.outside();
    let mut met = Met::new(setup::meet(t.place.as_ref()), &outside, outside.own.clone()).unwrap();
    for (step, text) in [("failed", "not affected"), ("trial", "does not start")] {
        met.step(step);
        t.until(&mut met, text, false);
    }
    met.step("");
    assert!(!t.until(&mut met, "This file is an old version", true));
    assert!(setup::next().unwrap().0.ends_with("BSIPScanner.exe"));
    assert!(!outside.own.join("backup").exists());
}

#[test]
fn the_app_is_removed_and_says_where_the_data_is() {
    let version = crate::update::Version::own().to_string();
    let t = Test::new("gone", |f| Pretend::with(f, &version).installed_runs());
    let outside = t.outside();
    let own = outside.own.clone();
    let remover =
        Remover { place: outside.place, control: outside.control, own: own.clone() };
    let mut gone = Gone::new(remover);
    t.until(&mut gone, "Delete the data on this computer as well", false);
    for (step, text) in [
        ("sure", "Delete the data for good?"),
        ("sure", "3 sites"),
        ("removing", "Removing"),
        ("all", "No data of the app is left"),
        ("refused", "not allowed to take the service out"),
        ("open", "The app is open"),
        ("files", "Access is denied"),
    ] {
        gone.step(step);
        t.until(&mut gone, text, false);
    }
    // "Try again" is the primary button.
    t.until(&mut gone, "Access is denied", true);
    t.until(&mut gone, "The data is still on this computer.", false);
    assert!(setup::installed(t.place.as_ref()).is_none());
    assert!(own.join(DATA_FILE).exists());
}

#[test]
fn the_wish_for_a_backup_reaches_the_app() {
    let t = Test::new("wish", |f| Pretend::with(f, "0.0.1").installed_runs());
    let path = t.folder.join("own").join(DATA_FILE);
    drop(Store::open(&path).unwrap());
    let outside = t.outside();
    let remover = Remover { place: outside.place, control: outside.control, own: outside.own };
    let mut gone = Gone::new(remover);
    t.until(&mut gone, "Delete the data on this computer as well", false);
    gone.make_backup(&t.ctx);
    let start = Instant::now();
    while !setup::waits() {
        assert!(start.elapsed().as_secs() < 30);
        let _ = t.ctx.run(Default::default(), |ctx| _ = gone.show(ctx));
    }
    let wish = Peek::open(&path).unwrap().setting(crate::service::tray::GO);
    assert_eq!(wish.as_deref(), Some("profiles"));
    setup::next();
}

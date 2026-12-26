//! A small window with one card, which opens instead of the app.

use crate::settings::{Settings, Theme};
use crate::theme::{self, pal};
use crate::{i18n, titlebar, DATA_FILE, NAME};
use bsip_core::store::Peek;
use eframe::egui::{self, Frame, ViewportCommand};
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};

/// What such a window shows.
pub trait Card {
    /// Paints the card. False when the window is no longer needed.
    fn show(&mut self, ctx: &egui::Context) -> bool;
    /// Something is being changed that must come to its end.
    fn is_working(&self) -> bool;
    /// One step for a picture.
    #[cfg(debug_assertions)]
    fn step(&mut self, step: &str);
}

/// Language and theme of the user. The data itself is only looked at.
struct Looks {
    english: bool,
    theme: Theme,
}

struct Window<T> {
    card: T,
    looks: Looks,
    dark: Option<bool>,
    #[cfg(debug_assertions)]
    shots: Option<crate::shot::Plan>,
}

impl<T: Card> eframe::App for Window<T> {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        pal().canvas.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let dark = match self.looks.theme {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => ctx.system_theme() == Some(egui::Theme::Dark),
        };
        if self.dark != Some(dark) {
            self.dark = Some(dark);
            i18n::set_english(self.looks.english);
            theme::apply(ctx, dark);
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.card.is_working() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        let frame = Frame::new().fill(pal().canvas);
        egui::CentralPanel::default().frame(frame).show(ctx, |_| {});
        if !self.card.show(ctx) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        titlebar::controls(ctx, true);
        titlebar::resize_edges(ctx);
        #[cfg(debug_assertions)]
        if let Some(plan) = &mut self.shots {
            let (card, looks) = (&mut self.card, &mut self.looks);
            plan.drive_card(ctx, |step| match step {
                "dark" => looks.theme = Theme::Dark,
                "english" => {
                    looks.english = true;
                    i18n::set_english(true);
                }
                step => card.step(step),
            });
        }
    }
}

/// Opens the window and waits for its end. `folder` has the data, when there is some.
pub fn open(
    (vi, en): (&'static str, &'static str),
    folder: &Path,
    card: impl Card + 'static,
) -> eframe::Result<()> {
    let peek = Peek::open(&folder.join(DATA_FILE)).ok();
    let settings = Settings::load(|key| peek.as_ref()?.setting(key));
    drop(peek);
    let looks = Looks { english: settings.english, theme: settings.theme };
    i18n::set_english(looks.english);
    let viewport = egui::ViewportBuilder::default()
        .with_title(i18n::tr(vi, en))
        .with_decorations(false)
        .with_inner_size([760.0, 680.0])
        .with_min_inner_size([640.0, 600.0])
        .with_icon(crate::window_icon());
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    let make = |cc: &eframe::CreationContext<'_>| {
        theme::install_fonts(&cc.egui_ctx);
        titlebar::round_corners(cc);
        Ok(Box::new(Window {
            card,
            looks,
            dark: None,
            #[cfg(debug_assertions)]
            shots: crate::shot::Plan::from_env(),
        }) as Box<dyn eframe::App>)
    };
    eframe::run_native(NAME, options, Box::new(make))
}

/// Work on a thread of its own.
pub struct Job<T>(Option<Receiver<T>>);

impl<T: Send + 'static> Job<T> {
    pub const fn none() -> Self {
        Self(None)
    }

    pub fn start(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> Self {
        let ((tx, rx), ctx) = (channel(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
        Self(Some(rx))
    }

    /// The result, once.
    pub fn done(&mut self) -> Option<T> {
        let result = self.0.as_ref()?.try_recv().ok()?;
        self.0 = None;
        Some(result)
    }

    pub fn runs(&self) -> bool {
        self.0.is_some()
    }
}

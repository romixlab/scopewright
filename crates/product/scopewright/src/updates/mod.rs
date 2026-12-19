//! The update bar in the bottom bar and the app's updater (PLAT-48).
//!
//! vhrd_egui's `ve_update::UpdateBar` draws what an [UpdateSource] shows: the running version, whose menu switches
//! between the kept releases, the update check's state and Restart once a newer release is installed. In the app the
//! source is `ve_self_update`'s updater ([start]), which does every file and network step on its own thread, so no
//! network or a hanging server never delays a frame; a build that does not update itself shows its version only.
//! The same source answers the `updates` commands, so an agent and the palette do what the bar does.

mod source;
mod updater;

use std::sync::Arc;

use egui::{Rect, UiBuilder, vec2};
use sw_commands::Commands;
use ve_dash::Item;
use ve_update::{Relaunch, Running, UpdateBar};

#[cfg(target_os = "linux")]
pub use source::{LINUX_INSTALL, place};
pub use source::{MANIFESTS_URL, UpdateSource, config, keys, launched, relaunch, settings_of, start};

/// The bottom bar's slot of the update bar.
pub(crate) const SLOT: &str = "updates";
/// The slot's name, as accessibility and the bottom bar's fold give it.
pub const SLOT_NAME: &str = "Updates";
/// Why Restart asks first while a capture of any open session records.
pub const RECORDING: &str = "A capture records: a restart now stops it.";
/// The widest the slot grows, in points.
const WIDTH_MAX_PX: f32 = 720.0;
/// The slot's width before the bar was drawn once, in points.
const WIDTH_FIRST_PX: f32 = 120.0;

/// The main window's update bar over its source, and the restart it plans.
pub struct Updates {
    source: Arc<dyn UpdateSource>,
    relaunch: Relaunch,
    /// Whether a capture records, for Restart to ask first.
    commands: Commands,
    /// Transient: the width the bar took in the last frame.
    width: f32,
    /// The `[updates]` settings the source last took.
    given: sw_settings::UpdatesSettings,
    /// The clock ages count to, in seconds since 1970; the system's when `None`.
    now_unix: Option<i64>,
    /// Transient: the running release's trial was ended.
    marked: bool,
    /// Transient: the running release was compared with the last one, once the updater read the install.
    told: bool,
}

impl Updates {
    /// The bar over `source`, which runs with `given`; Restart plans into `relaunch` and asks first while a capture
    /// of `commands` records.
    pub fn new(source: Arc<dyn UpdateSource>, given: sw_settings::UpdatesSettings, relaunch: Relaunch, commands: Commands) -> Self {
        Self {
            source,
            relaunch,
            commands,
            given,
            now_unix: None,
            width: WIDTH_FIRST_PX,
            marked: false,
            told: false,
        }
    }

    /// Counts ages to the fixed time `now`, in seconds since 1970, such as for a test.
    #[must_use]
    pub fn now_unix(mut self, now: i64) -> Self {
        self.now_unix = Some(now);
        self
    }

    /// The `updates` commands over the same source; a restart closes `ctx`'s window.
    pub(crate) fn updater(&self, ctx: &egui::Context) -> Arc<dyn sw_commands::Updater> {
        Arc::new(updater::AppUpdater {
            source: self.source.clone(),
            relaunch: self.relaunch.clone(),
            ctx: ctx.clone(),
        })
    }

    /// The bottom bar's entry, as wide as the bar was in the last frame.
    pub(crate) fn item(&self) -> Item {
        Item::slot(SLOT, SLOT_NAME, self.width)
    }

    /// Draws the bar into its slot; a change of its width shows in the next frame.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let busy = self.commands.any_records().then_some(RECORDING);
        let room = Rect::from_min_size(ui.max_rect().min, vec2(WIDTH_MAX_PX, ui.max_rect().height()));
        let drawn = ui.scope_builder(UiBuilder::new().max_rect(room).layout(*ui.layout()), |ui| {
            let bar = UpdateBar::new(&*self.source, &self.relaunch).busy(busy);
            let bar = match self.now_unix {
                Some(now) => bar.now_unix(now),
                None => bar,
            };
            bar.show(ui).rect.width()
        });
        let width = drawn.inner.ceil().min(WIDTH_MAX_PX);
        if (width - self.width).abs() >= 1.0 {
            self.width = width;
            ui.ctx().request_repaint();
        }
    }

    /// Gives the source the `[updates]` settings when they changed.
    pub(crate) fn follow(&mut self, settings: sw_settings::UpdatesSettings) {
        if settings != self.given {
            self.given = settings;
            self.source.set_settings(&settings);
        }
    }

    /// After the first frame: ends the running release's trial, its window having drawn; once the updater read the
    /// install, gives "Updated to VERSION" when another release than `last`, the one that ran before, runs, and
    /// `last` becomes it.
    pub(crate) fn take_start(&mut self, last: &mut Option<String>) -> Option<String> {
        if !self.marked {
            self.marked = true;
            self.source.mark_good();
        }
        if self.told {
            return None;
        }
        let view = self.source.view();
        let Running::Release(id) = &view.running else {
            self.told = true;
            return None;
        };
        let release = view.release(id)?;
        self.told = true;
        let before = last.replace(id.clone());
        before.filter(|before| before != id).map(|_| format!("Updated to {}", release.label()))
    }
}

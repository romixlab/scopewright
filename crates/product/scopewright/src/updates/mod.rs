//! The updates in the top bar's build badge and the app's updater (PLAT-48).
//!
//! vhrd_egui's `ve_update::UpdateBadge` adds what an [UpdateSource] shows to the badge of the running version: the
//! channel, a mark and Restart once a newer release is installed, the update check's state beside it with a
//! download's speed, time left and Pause, and the check, the newest and the kept releases first in its menu. In the app the
//! source is `ve_self_update`'s updater ([start]), which does every file and network step on its own thread, so no
//! network or a hanging server never delays a frame; a build that does not update itself says so in the menu. The
//! same source answers the `updates` commands, so an agent and the palette do what the badge does.

mod source;
mod updater;

use std::sync::Arc;

use sw_commands::Commands;
use ve_dash::Message;
use ve_theme::Tone;
use ve_theme::topbar::BadgeExtra;
use ve_update::{CrashNotice, Relaunch, Running, UpdateBadge};

pub use source::{KeyTexts, MANIFESTS_URL, UpdateSource, UpdatesRead, config, keys, launched, relaunch, settings_of, start, usable_keys};
#[cfg(target_os = "linux")]
pub use source::{LINUX_INSTALL, place};

/// Why Restart asks first while a capture of any open session records.
pub const RECORDING: &str = "A capture records: a restart now stops it.";
/// The message action that restarts into the installed newer release, for a project of a newer build.
const RESTART_FOR_PROJECT: &str = "updates.restart_for_project";
/// The message action that checks for a newer release, for a project of a newer build.
const CHECK_FOR_PROJECT: &str = "updates.check_for_project";
/// The main window's updates over their source, and the restart they plan.
pub struct Updates {
    source: Arc<dyn UpdateSource>,
    relaunch: Relaunch,
    /// Whether a capture records, for Restart to ask first.
    commands: Commands,
    /// The `[updates]` settings the source last took.
    given: UpdatesRead,
    /// The clock ages count to, in seconds since 1970; the system's when `None`.
    now_unix: Option<i64>,
    /// Transient: how the last run ended, when it crashed.
    crash: Option<CrashNotice>,
    /// Transient: the running release's trial was ended.
    marked: bool,
    /// Transient: the running release was compared with the last one, once the updater read the install.
    told: bool,
}

impl Updates {
    /// The updates over `source`, which runs with `given`; Restart plans into `relaunch` and asks first while a capture
    /// of `commands` records.
    pub fn new(source: Arc<dyn UpdateSource>, given: UpdatesRead, relaunch: Relaunch, commands: Commands) -> Self {
        Self {
            source,
            relaunch,
            commands,
            given,
            now_unix: None,
            crash: None,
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
            now_unix: self.now_unix,
        })
    }

    /// Shows the crash `notice` beside the badge; its report opens in `ctx`'s app.
    pub(crate) fn crashed(&mut self, ctx: &egui::Context, notice: CrashNotice) {
        let (ctx, text) = (ctx.clone(), notice.text());
        self.crash = Some(notice.report(move || crate::report::open_crash(&ctx, text.clone())));
    }

    /// Forgets the restart planned, as the app stays open: the next quit only quits.
    pub fn cancel_restart(&self) {
        self.relaunch.cancel();
    }

    /// What the top bar's build badge gets this frame; Restart asks first while a capture records.
    pub fn badge(&self, ctx: &egui::Context) -> BadgeExtra<'_> {
        let busy = self.commands.any_records().then_some(RECORDING);
        let badge = UpdateBadge::new(&*self.source, &self.relaunch).busy(busy).crash(self.crash.as_ref());
        let badge = match self.now_unix {
            Some(now) => badge.now_unix(now),
            None => badge,
        };
        badge.extra(ctx)
    }

    /// What follows the refusal of a project of a newer build: a restart where a newer release is installed, else a
    /// check for one.
    pub(crate) fn newer_project(&self) -> Message {
        let view = self.source.view();
        if view.newer().is_some() {
            let text = "A newer Scopewright is installed: restart, then open the project again.";
            return Message::new(Tone::Warn, text).action("Restart", RESTART_FOR_PROJECT).lasting();
        }
        if view.updates.as_ref().is_some_and(|updates| updates.check.is_ok()) {
            let text = "Get the newer Scopewright to open the project.";
            return Message::new(Tone::Warn, text).action("Check for updates", CHECK_FOR_PROJECT).lasting();
        }
        let text = "This build does not check for updates: install a newer Scopewright to open the project.";
        Message::new(Tone::Warn, text).lasting()
    }

    /// Follows the message action `id`; why it was not done. Nothing for any other action.
    pub(crate) fn fire(&self, ctx: &egui::Context, id: &str) -> Result<(), String> {
        let done = match id {
            RESTART_FOR_PROJECT if self.commands.any_records() => return Err(RECORDING.to_owned()),
            RESTART_FOR_PROJECT => self.updater(ctx).restart(),
            CHECK_FOR_PROJECT => self.updater(ctx).check(),
            _ => return Ok(()),
        };
        done.map_err(|why| why.to_string())
    }

    /// Gives the source the `[updates]` settings when they changed.
    pub(crate) fn follow(&mut self, settings: UpdatesRead) {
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

//! The settings from their layers (PLAT-18), and their pages in the Settings window: each value with the place it
//! came from. The rows are vhrd_egui's `ve_settings`; a change goes into the user's file, which keeps its comments,
//! and the layers load again.

use crate::export_modules::PATH_PROGRAMS;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_across::Across;
use sw_settings::VideoSettings;
use vc_settings::Entry;
use ve_theme::settings::SettingsUi;

pub use ve_settings::Sources;

/// The settings from their layers, and the rows of the Settings window that show and change them.
pub type Layered = ve_settings::Layered<sw_settings::Settings>;

/// The setting of the update channel; the web build has its row too, but no updater.
pub(crate) const UPDATE_CHANNEL: &str = "updates.channel";

/// The Settings window's pages: the section of the settings each shows, its title and what it is about.
const PAGES: [(&str, &str, &str); 8] = [
    ("mcp", "Agents", "How agents reach this app over MCP, and how much one tool call may ask for"),
    (
        "session",
        "Sessions",
        "How a session groups its runs into tapes, how much it keeps in RAM, and when it moves to disk",
    ),
    (
        "projects",
        "Projects",
        "How the window opens projects: a project similar to an open one in a tab or compared",
    ),
    (
        "share",
        "Sharing",
        "How a project is shared by a link: the relay, how long a link lives, and how much its guests may take",
    ),
    (
        "updates",
        "Updates",
        "Whether and how often the app looks for a new release, on which channel, and how many releases it keeps",
    ),
    (
        "start",
        "Start page",
        "What the start page plays while the session has no track: the demo, your own script, or nothing; and whether the demo project has its tour",
    ),
    (
        "timeline",
        "Timeline",
        "How the timeline draws its lanes, the levels a spectrogram shows, and the light on what the pointer is over",
    ),
    ("log", "Device log", "How the firmware file that gives a device's log its words is found"),
];

/// Why the person's file can't change `key` of `layered`: a later layer says it. `None` where it can.
pub(crate) fn fixed(layered: &Layered, key: &str) -> Option<String> {
    let entry = layered.entries().iter().find(|entry| entry.key == key)?;
    let is_later = entry.origin.layer > vc_settings::Layer::User;
    is_later.then(|| format!("Comes from the {}, which wins over your settings file: change it there", entry.origin))
}

/// The settings all windows share, with the one writer of their files. A window reads them from its [Copy].
#[derive(Clone)]
pub(crate) struct Shared(Arc<Held>);

struct Held {
    layered: Mutex<Layered>,
    /// Counts the changes.
    version: AtomicU64,
    /// Why changes were not saved, until the main window says so.
    failed: Mutex<Vec<String>>,
}

impl Shared {
    /// `layered`, for the windows to share.
    pub(crate) fn new(layered: Layered) -> Self {
        Self(Arc::new(Held {
            // stable in the file is a choice to leave nightly, no line at all is none
            layered: Mutex::new(layered.reset_writes(UPDATE_CHANNEL)),
            version: AtomicU64::new(0),
            failed: Mutex::default(),
        }))
    }

    /// The settings with their layers. A window whose Settings show holds them while it draws those pages.
    pub(crate) fn layered(&self) -> MutexGuard<'_, Layered> {
        self.0.layered.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A window's copy of the values.
    pub(crate) fn copy(&self) -> Copy {
        let version = self.version();
        Copy {
            version,
            values: self.layered().settings().clone(),
            shared: self.clone(),
        }
    }

    /// Why changes since the last call were not saved.
    pub(crate) fn take_failed(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.failed.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Keeps whether the cursors of the others show and whether the own one is sent (SHR-3) in the user's file. A change reaches
    /// every window in its next frame, and one that is not saved is told as [Self::take_failed].
    pub(crate) fn keep_cursors(&self, ctx: &egui::Context, choice: sw_timeline_ui::CursorChoice) {
        let mut layered = self.layered();
        let before = layered.settings().share().map(sw_timeline_ui::CursorChoice::from).unwrap_or_default();
        let kept = [
            (choice.show != before.show).then(|| layered.set("share.show_cursors", choice.show)),
            (choice.send != before.send).then(|| layered.set("share.send_cursor", choice.send)),
        ];
        drop(layered);
        let failed = kept.into_iter().flatten().filter_map(Result::err).map(|error| error.to_string());
        self.0.failed.lock().unwrap_or_else(PoisonError::into_inner).extend(failed);
        self.0.version.fetch_add(1, Ordering::Release);
        Across::of(ctx).wake_all();
    }

    /// Keeps the choices of the film tool in the user's file. A change reaches every window in its next frame, and one that
    /// is not saved is told as [Self::take_failed].
    pub(crate) fn keep_video(&self, ctx: &egui::Context, video: &VideoSettings) {
        let mut layered = self.layered();
        let before = layered.settings().video.clone();
        let VideoSettings { frame_rate, pointer, sound, card } = video;
        let kept = [
            (*frame_rate != before.frame_rate).then(|| layered.set("video.frame_rate", frame_rate)),
            (*pointer != before.pointer).then(|| layered.set("video.pointer", pointer)),
            (*sound != before.sound).then(|| layered.set("video.sound", sound)),
            (*card != before.card).then(|| layered.set("video.card", card)),
        ];
        drop(layered);
        let failed = kept.into_iter().flatten().filter_map(Result::err).map(|error| error.to_string());
        self.0.failed.lock().unwrap_or_else(PoisonError::into_inner).extend(failed);
        self.0.version.fetch_add(1, Ordering::Release);
        Across::of(ctx).wake_all();
    }

    /// Chooses the start page in the person's file (SCR-13). It takes the switch of older versions out, which would keep the
    /// page plain.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn choose_start(&self, plays: sw_settings::StartPlays) -> Result<(), ve_settings::WriteError> {
        let mut layered = self.layered();
        layered.set("start.page", plays)?;
        if !layered.settings().start.demo_loop {
            layered.unset("start.demo_loop")?;
        }
        drop(layered);
        self.0.version.fetch_add(1, Ordering::Release);
        Ok(())
    }

    fn version(&self) -> u64 {
        self.0.version.load(Ordering::Acquire)
    }

    /// Declares the pages of the settings on the Settings window, and those of the devices and the page `ctx` keeps. `below`
    /// draws under the control of each setting's row, and takes no settings: they are held meanwhile. A change reaches every
    /// window in its next frame.
    pub(crate) fn declare(&self, ctx: &egui::Context, s: &mut SettingsUi<'_>, below: &mut dyn FnMut(&mut egui::Ui, &Entry)) {
        let mut layered = self.layered();
        let before = layered.settings().clone();
        for (section, title, about) in PAGES {
            layered.category_with_below(s, (section, title, about), below);
        }
        let not_saved = crate::undo::declare(&mut layered, s);
        let on_path = (layered.settings().exports.path_programs, fixed(&layered, PATH_PROGRAMS));
        let is_changed = *layered.settings() != before;
        let failed = layered.take_failed().into_iter().map(|failed| failed.to_string());
        let failed: Vec<String> = failed.chain(not_saved).collect();
        drop(layered);
        if is_changed || !failed.is_empty() {
            self.0.failed.lock().unwrap_or_else(PoisonError::into_inner).extend(failed);
            self.0.version.fetch_add(1, Ordering::Release);
            Across::of(ctx).wake_all();
        }
        crate::always::declare(ctx, s);
        crate::skill_page::declare(ctx, s);
        crate::puck::declare(s);
        crate::drawing::declare(ctx, s);
        if let Some(is_on) = crate::export_modules::declare(ctx, s, on_path) {
            self.list_path_programs(ctx, is_on);
        }
    }

    /// Lists the module programs on PATH or not, in the person's file (DATA-24). A change that is not saved is told as
    /// [Self::take_failed].
    fn list_path_programs(&self, ctx: &egui::Context, is_on: bool) {
        let saved = self.layered().set(PATH_PROGRAMS, is_on);
        let failed = saved.err().map(|error| error.to_string());
        self.0.failed.lock().unwrap_or_else(PoisonError::into_inner).extend(failed);
        self.0.version.fetch_add(1, Ordering::Release);
        Across::of(ctx).wake_all();
    }
}

/// The values of the settings as a window last read them: it takes no lock while nothing changes.
pub(crate) struct Copy {
    shared: Shared,
    version: u64,
    values: sw_settings::Settings,
}

impl Copy {
    /// Reads the values again when a window changed one; whether one did.
    pub(crate) fn follow(&mut self) -> bool {
        let is_old = self.version != self.shared.version();
        if is_old {
            *self = self.shared.copy();
        }
        is_old
    }

    /// The values, read again when a window changed one.
    pub(crate) fn now(&mut self) -> &sw_settings::Settings {
        self.follow();
        &self.values
    }

    /// The values as last read.
    pub(crate) fn values(&self) -> &sw_settings::Settings {
        &self.values
    }

    /// The settings all windows share.
    pub(crate) fn shared(&self) -> &Shared {
        &self.shared
    }
}

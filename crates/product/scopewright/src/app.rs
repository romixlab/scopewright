//! The window: a top bar with the app name and build info, the content below.
//!
//! State comes in three kinds (`vhrd_egui` AGENTS.md): *settings* the user configured (persisted),
//! *visual* layout state (persisted), *transient* caches and connections (rebuilt at start, never saved).

use eframe::egui;
use ve_basics::{AppMenu, AppMenuAction, BuildInfo, StartupGuard, copyable_label};
use ve_shell::{ResumeGuard, ResumeSettings};

use crate::DISPLAY_NAME;

/// What the user configured; persisted between runs through eframe storage (`app.ron`).
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {}

/// The eframe app.
pub struct App {
    settings: Settings,
    build: BuildInfo,
    guard: Option<StartupGuard>,
    /// Where the previous, broken state went when the last start failed (shown once in the top bar).
    recovered: Option<std::path::PathBuf>,
    /// The return from hidden or swapped out: presence, prefetch, the warm gate behind `ve_shell::resume::part`
    /// (`vhrd_egui` CHR-32). Transient: never saved.
    resume: ResumeGuard,
}

impl App {
    /// Builds the app from eframe's creation context.
    ///
    /// `guard` is the startup crash guard from `main` (`None` in tests). `build` is the binary's build info, which
    /// the top bar shows.
    pub fn new(cc: &eframe::CreationContext<'_>, guard: Option<StartupGuard>, build: BuildInfo) -> Self {
        let settings = cc.storage.and_then(|s| eframe::get_value(s, eframe::APP_KEY)).unwrap_or_default();
        let recovered = guard.as_ref().and_then(|g| g.recovered.clone());
        Self {
            settings,
            build,
            guard,
            recovered,
            resume: ResumeGuard::new(ResumeSettings::default()),
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(DISPLAY_NAME).on_hover_text(format!("{DISPLAY_NAME}: {}", self.build.short()));
            if let Some(moved) = &self.recovered {
                ve_theme::status_icon(
                    ui,
                    "warning",
                    "The last start failed before the window appeared, so the saved state was moved aside and the app \
                     started with defaults. The old state is kept at the path shown here.",
                );
                ui.label("Settings reset");
                copyable_label(ui, moved.display().to_string());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // version · sha · debug|release, spelled out on hover; a click opens the app menu shared by every
                // vhrd egui app (about, build, reset storage to defaults)
                let menu = AppMenu::new(&self.build).title(DISPLAY_NAME).resets("the settings");
                if menu.badge(ui).action == Some(AppMenuAction::ResetStorage) {
                    self.settings = Settings::default();
                    ve_basics::reset_egui_memory(ui.ctx());
                }
            });
        });
    }

    fn content(ui: &mut egui::Ui) {
        // While the app comes back from being hidden or swapped out, parts are drawn one by one under a frame
        // budget. Each costly part (a plot, a big table) is wrapped the same way.
        ve_shell::resume::part(ui, egui::Id::new("content"), |ui| {
            ui.centered_and_justified(|ui| {
                ui.label("No device connected")
                    .on_hover_text("Devices found on USB are listed here once one is plugged in");
            });
        });
    }
}

impl eframe::App for App {
    // eframe calls `logic` before every `ui`, and alone while the window is occluded or minimized.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // presence, the return's stages and the trim of a long hide (`ResumeSettings::trim_after`)
        self.resume.frame(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if let Some(guard) = self.guard.take() {
            guard.first_frame_done(); // this start reached its first frame: a good start
        }
        egui::Panel::top("top_bar").show(ui, |ui| self.top_bar(ui));
        // spirit-level: allow(egui-panel-api) egui 0.36.2 renamed show_inside back to show, which takes a Ui here
        egui::CentralPanel::default().show(ui, Self::content);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, &self.settings);
    }
}

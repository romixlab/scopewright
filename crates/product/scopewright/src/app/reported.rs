//! The bug reports of the app (PLAT-80): what the main window gives them, and a file the command line names.

use super::App;
use crate::report::{ReportFacts, With};
use eframe::egui;
use std::path::{Path, PathBuf};

impl App {
    /// Reads what each report says of the app and this PC from `facts`, such as a test's.
    pub fn use_report_facts(&mut self, facts: impl Fn() -> ReportFacts + 'static) {
        self.reports.use_facts(facts);
    }

    /// Keeps the file of each public issue in `folder`, for the person to drop into it; `show` shows them the folder.
    pub fn use_report_folder(&mut self, folder: PathBuf, show: impl Fn(&Path) -> std::io::Result<()> + 'static) {
        self.reports.use_folder(folder, show);
    }

    /// Opens `path` as a drop on the window does: a project, a sound file, or a saved bug report to look at.
    pub fn open_file(&mut self, path: PathBuf) {
        self.main.files.open(path, None);
    }

    /// Draws the report window and follows it.
    pub(super) fn follow_reports(&mut self, ctx: &egui::Context) {
        let with = With {
            commands: self.session.commands(),
            calls: &self.host.calls,
            picker: self.dialogs.picker.clone(),
        };
        let notices = self.reports.frame(ctx, &with);
        self.main.tell(notices);
    }
}

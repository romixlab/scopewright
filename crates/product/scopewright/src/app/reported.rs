//! The bug reports of the app (PLAT-80): what the main window gives them, and a file or a link the command line names.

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

    /// Lets a private report go to the inbox at `to` when the person sends it, such as a test's inbox on this machine.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn use_report_inbox(&mut self, to: vhrd_report::Address) {
        self.reports.use_inbox(to);
    }

    /// Opens the ways out of a report: the `folder` for the files of issues, and the developers' inbox.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn let_reports_out(&mut self, folder: Option<PathBuf>) {
        if let Some(folder) = folder {
            self.use_report_folder(folder, sw_commands::show_folder);
        }
        match vhrd_report::Address::new(crate::report::INBOX) {
            Ok(to) => self.use_report_inbox(to),
            Err(why) => self.warn(format!("No report can be sent privately: {why}")),
        }
    }

    /// Opens `path` as a drop on the window does: a project, a sound file, or a saved bug report to look at.
    pub fn open_file(&mut self, path: PathBuf) {
        self.main.files.open(path, None);
    }

    /// Opens the recording at the place that the link `text` names (PLAT-86). A file it names is opened only after a question,
    /// except for a project that is open or was opened here before; a text that is no link is a warning.
    pub fn open_link(&mut self, text: &str) {
        self.main.links.open(text);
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

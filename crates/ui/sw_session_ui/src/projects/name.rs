//! The small window that asks for the file name of a download, where the browser gives the page no save dialog (PLAT-6).

use crate::saves::{EXTENSION, NoDialog, file_name, stem};
use egui::{TextEdit, Ui};
use sw_api::sw_session_api::SESSION_NAME_MAX;
use ve_theme::{ActionButton, Dialog, DialogOutcome, Tip, Tokens, Tone};

/// The window's title.
pub const NAME_TITLE: &str = "Save as a download";
/// The name field, for a screen reader and a test.
pub const NAME_FIELD: &str = "File name";
/// The button that downloads.
pub const DOWNLOAD: &str = "Download";
/// The button that saves nothing.
pub const NAME_CANCEL: &str = "Cancel";

/// The name field's width in points; the extension stands after it.
const FIELD_WIDTH: f32 = 300.0;

/// The question for a name, while it is open.
pub(super) struct NameAsk {
    /// The name typed, without its extension.
    name: String,
    /// Why there is no save dialog.
    why: NoDialog,
    /// The field has not had the keyboard yet.
    fresh: bool,
}

impl NameAsk {
    /// Asks with the name of `suggested` filled in.
    pub(super) fn new(suggested: &str, why: NoDialog) -> Self {
        Self { name: stem(suggested).to_owned(), why, fresh: true }
    }

    /// Draws the window. Once the person answered: the file's name, or `None` for no save.
    pub(super) fn ui(&mut self, ctx: &egui::Context) -> Option<Option<String>> {
        let outcome = Dialog::new("sw_session_ui_file_name", NAME_TITLE).show(ctx, |ui, answers| {
            let file = self.body_ui(ui);
            let why = file.as_ref().err().cloned();
            answers.button(ActionButton::new(NAME_CANCEL, "Close this window and save nothing (Esc)"), None);
            let download = ActionButton::new(DOWNLOAD, "Give the session to the browser as a file of this name; a recording goes on");
            answers.button(download.primary().disabled_because(why), file.ok());
        })?;
        match outcome {
            DialogOutcome::Answer(file) => Some(file),
            DialogOutcome::Dismissed => Some(None),
        }
    }

    /// The field and why the app asks; the file named, or why it is none.
    fn body_ui(&mut self, ui: &mut Ui) -> Result<String, String> {
        let space = Tokens::of_ui(ui).space;
        ui.label(self.why.why());
        ui.label("The project goes to the browser's downloads.");
        ui.add_space(space.m);
        ui.horizontal(|ui| {
            // One past the limit can be typed, so the refusal shows.
            let field = TextEdit::singleline(&mut self.name).char_limit(SESSION_NAME_MAX + EXTENSION.len() + 1);
            let about = "The name of the downloaded file; .wwt is added";
            let field = Tip::new(NAME_FIELD).text(about).show(ui.add(field.desired_width(FIELD_WIDTH)));
            field.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, NAME_FIELD));
            if core::mem::take(&mut self.fresh) {
                field.request_focus();
            }
            ui.weak(EXTENSION);
        });
        let file = file_name(&self.name);
        if let Err(why) = &file {
            ve_theme::props::notice(ui, Tone::Warn, why.as_str());
        }
        file
    }
}

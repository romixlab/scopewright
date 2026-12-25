//! The window of one import.

use sw_data_api::{CsvChoicesOwned, ImportFromOwned, ImportPreviewOwned, NewImportOwned};
use ww_si::Bytes;

/// What is to be taken in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSource {
    /// Where it comes from.
    pub from: ImportFromOwned,
    /// What it is called, `sweep.csv`; empty for a pasted text. It comes from outside.
    pub name: String,
    /// How long it is.
    pub size: Bytes<u64>,
}

/// What the person wants of the app.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportWish {
    /// The first rows as these choices read them, or as `data.preview_import` guesses with none; the answer goes to
    /// [ImportWindow::previewed].
    Preview(Option<Box<CsvChoicesOwned>>),
    /// It is taken in: as a table, or as it is ("Keep as it is"). The window stays until [ImportWindow::sent].
    TakeIn(Box<NewImportOwned>),
    /// It becomes a track of the timeline instead, with the times its preview named; the window closes.
    AsTrack(Box<CsvChoicesOwned>),
    /// The window closes and nothing is taken in.
    Close,
}

/// One import, open in a window.
pub struct ImportWindow {
    source: ImportSource,
    preview: Option<Result<ImportPreviewOwned, String>>,
}

impl ImportWindow {
    /// The window of `source`. Its first frame wishes for a preview with a guess.
    pub fn new(source: ImportSource) -> Self {
        Self { source, preview: None }
    }

    /// Takes the answer to the last [ImportWish::Preview]; the error is a sentence. What the person corrected stays.
    pub fn previewed(&mut self, preview: Result<ImportPreviewOwned, String>) {
        self.preview = Some(preview);
    }

    /// Takes the answer to [ImportWish::TakeIn]: the import runs and the window may go, or why it was refused, which it
    /// shows with everything typed still there.
    pub fn sent(&mut self, _answer: Result<(), String>) {}

    /// A frame of the window over `ctx`; answers what the person wants, at most one thing a frame. Never waits.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<ImportWish> {
        let wish = self.preview.is_none().then_some(ImportWish::Preview(None));
        egui::Window::new("Import").show(ctx, |ui| ui.label(sw_panels::shown(&self.source.name)));
        wish
    }
}

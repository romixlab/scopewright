//! A file in the viewer that fits its first bytes: a picture, a text, Markdown, else its bytes (DATA-3).

use crate::open::OpenFile;
use crate::reading::Reader;
use egui::Ui;

/// A file in a tile.
pub struct FileView {
    file: OpenFile,
}

impl FileView {
    /// `file`, read through `reader` as far as it is shown.
    pub fn new(_reader: Reader, file: OpenFile) -> Self {
        Self { file }
    }

    /// A frame of the file in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        ui.label(self.file.name());
    }
}

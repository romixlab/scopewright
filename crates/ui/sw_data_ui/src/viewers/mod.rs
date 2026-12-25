//! A file in the viewer that fits its first bytes: a picture, a text, Markdown, else its bytes (DATA-3).
//!
//! What a file holds comes from a stranger. Nothing in it runs, opens or loads anything by itself; characters that do
//! not show are written out, and each viewer has a limit on what it reads and decodes.

mod bytes;
mod head;
mod lines;
mod markdown;
mod note;
mod picture;
mod strip;
mod text;
mod words;

use crate::open::OpenFile;
use crate::reading::Reader;
use bytes::BytesView;
use egui::Ui;
use note::{NoteView, Said};
use picture::PictureView;
use text::TextView;
use ve_theme::props::{hint, notice};
use ve_theme::{ActionButton, Tone};
use words::{sized, words};

/// What shows a kind of file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Picture,
    Note,
    Text,
    /// Nothing does: its bytes are shown.
    Unknown,
}

/// What shows files of `media_type`, such as `text/plain; charset=utf-8`. The name of a file says nothing here.
fn kind_of(media_type: &str) -> Kind {
    let essence = media_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    match essence.as_str() {
        "image/png" | "image/jpeg" => Kind::Picture,
        "text/markdown" => Kind::Note,
        "application/json" | "application/xml" | "application/toml" | "application/yaml" | "application/javascript" => Kind::Text,
        other if other.starts_with("text/") || other.ends_with("+xml") || other.ends_with("+json") => Kind::Text,
        _ => Kind::Unknown,
    }
}

/// The viewer of a file.
enum Shown {
    Picture(PictureView),
    Note(NoteView),
    Text(TextView),
    Unknown,
}

/// A file in a tile.
pub struct FileView {
    reader: Reader,
    file: OpenFile,
    shown: Shown,
    /// The bytes, once they were asked for or nothing else shows the file.
    bytes: Option<BytesView>,
    /// The person wants the bytes of a file that has a viewer.
    wants_bytes: bool,
    /// Why the viewer is not the one of its kind.
    instead: Option<String>,
    link: Option<String>,
}

impl FileView {
    /// `file`, read through `reader` as far as it is shown.
    pub fn new(reader: Reader, file: OpenFile) -> Self {
        let shown = match kind_of(&file.media_type) {
            _ if file.size.get() == 0 => Shown::Unknown,
            Kind::Picture => Shown::Picture(PictureView::new(reader.clone(), file.clone())),
            Kind::Note => Shown::Note(NoteView::new(reader.clone(), file.clone())),
            Kind::Text => Shown::Text(TextView::new(reader.clone(), file.clone())),
            Kind::Unknown => Shown::Unknown,
        };
        Self {
            reader,
            file,
            shown,
            bytes: None,
            wants_bytes: false,
            instead: None,
            link: None,
        }
    }

    /// The address of the link in a note that was clicked since the last call. The viewer opens nothing: whoever
    /// calls this decides, and shows the person the address before anything leaves the app. It is text of a stranger,
    /// as it stands in the note: a web address, a path of the project, or anything else.
    pub fn take_link(&mut self) -> Option<String> {
        self.link.take()
    }

    /// A frame of the file in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.head(ui);
        if self.file.size.get() == 0 {
            hint(ui, "This file is empty.");
            return;
        }
        if let Some(why) = &self.instead {
            notice(ui, Tone::Warn, why);
        }
        if self.wants_bytes {
            self.bytes(ui);
            return;
        }
        match &mut self.shown {
            Shown::Picture(picture) => {
                let room = ui.available_size();
                picture.ui(ui, room);
            }
            Shown::Note(note) => match note.ui(ui) {
                Some(Said::Link(address)) => self.link = Some(address),
                Some(Said::NoNote(why)) => {
                    self.instead = Some(why);
                    let mut text = TextView::new(self.reader.clone(), self.file.clone());
                    // Drawn at once, since its first frame asks for the text. It can't have been read yet.
                    let _unread = text.ui(ui);
                    self.shown = Shown::Text(text);
                }
                None => {}
            },
            Shown::Text(text) => {
                if let Some(encoding) = text.ui(ui) {
                    self.instead = Some(format!("This text is {encoding}, not UTF-8. It is not shown as text; these are its bytes."));
                    self.shown = Shown::Unknown;
                    self.bytes(ui);
                }
            }
            Shown::Unknown => self.bytes(ui),
        }
    }

    fn bytes(&mut self, ui: &mut Ui) {
        self.bytes.get_or_insert_with(|| BytesView::new(self.reader.clone(), self.file.clone())).ui(ui);
    }

    /// The kind and the length of the file, and the way to its bytes.
    fn head(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            let kind = words(&self.file.media_type);
            hint(ui, format!("{kind}, {}", sized(self.file.size)));
            if self.file.size.get() == 0 {
                return;
            }
            if matches!(self.shown, Shown::Unknown) {
                if self.instead.is_none() {
                    hint(ui, format!("No viewer shows {kind}. These are its bytes."));
                }
                return;
            }
            let (says, does) = if self.wants_bytes {
                ("Show the content", "Shows the file as what it is again.")
            } else {
                ("Show the bytes", "Shows the file byte by byte, as numbers and as letters.")
            };
            if ui.add(ActionButton::new(says, does)).clicked() {
                self.wants_bytes = !self.wants_bytes;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_media_type_alone_picks_the_viewer() {
        assert_eq!(kind_of("image/PNG"), Kind::Picture);
        assert_eq!(kind_of("text/markdown; charset=utf-8"), Kind::Note);
        assert_eq!(kind_of("text/csv"), Kind::Text);
        assert_eq!(kind_of("image/svg+xml"), Kind::Text, "never drawn, since it can hold scripts and addresses");
        assert_eq!(kind_of("application/pdf"), Kind::Unknown);
        assert_eq!(kind_of(""), Kind::Unknown);
    }
}

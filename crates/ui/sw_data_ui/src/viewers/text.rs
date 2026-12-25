//! A text by its lines, a part of it at a time (DATA-3).

use super::lines::{PART_BYTES, Part, other_encoding, range_of};
use super::strip::{Beyond, Rows, Strip};
use super::words::{failed, mono, read_part, sized};
use crate::open::OpenFile;
use crate::reading::{Reader, Reading};
use egui::text::LayoutJob;
use egui::{Label, Ui};
use std::sync::Arc;
use ve_theme::props::{hint, notice};
use ve_theme::{ActionButton, Tokens, Tone};
use ww_si::units::{Chunk, Line};
use ww_si::{Bytes, Count, Index};

/// What a read of a text gives.
enum Got {
    Part(Part),
    /// Its first bytes name an encoding that is not shown.
    Other(&'static str),
}

/// Which end of a part comes into view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lands {
    First,
    Last,
}

/// A text in a tile.
pub(super) struct TextView {
    file: OpenFile,
    name: String,
    reading: Reading<Got>,
    part: Option<Part>,
    /// The part to show.
    wanted: Index<Chunk, u64>,
    /// Where that part is to stand once it is read.
    lands: Lands,
    strip: Strip,
    failed: Option<String>,
}

impl TextView {
    /// The text in `file`, read through `reader`.
    pub(super) fn new(reader: Reader, file: OpenFile) -> Self {
        Self {
            name: format!("Text of {}", file.name()),
            file,
            reading: Reading::new(reader),
            part: None,
            wanted: Index::new(0),
            lands: Lands::First,
            strip: Strip::default(),
            failed: None,
        }
    }

    /// A frame of the text in the room `ui` has; never waits. The answer names the encoding of the text where it is one
    /// this view does not show: nothing was drawn then, and the bytes are to be shown instead.
    pub(super) fn ui(&mut self, ui: &mut Ui) -> Option<&'static str> {
        let other = self.read();
        if other.is_none() {
            self.draw(ui);
        }
        other
    }

    fn draw(&mut self, ui: &mut Ui) {
        if self.failed.as_deref().is_some_and(|why| failed(ui, why)) {
            self.failed = None;
        }
        self.parts(ui);
        if self.failed.is_some() {
            return;
        }
        // While another part is read, the one before stays.
        let Some(part) = &self.part else {
            hint(ui, "Reading the text");
            return;
        };
        if part.has_other_bytes {
            notice(
                ui,
                Tone::Warn,
                r"This text is not all UTF-8. A byte that does not fit stands as its number, such as \x{e9}.",
            );
        }
        if part.goes_on {
            hint(ui, "No line begins in this part. It shows the rest of one that began in a part before.");
        }
        let rows = Rows { name: &self.name, total: Count::new(part.total().get()) };
        let aside = self.strip.aside();
        let beyond = self.strip.ui(ui, &rows, |ui, row| {
            let line = Index::new(row.get());
            draw_line(ui, (part, line), &part.shown(line, aside));
        });
        if let Some(beyond) = beyond {
            self.go(beyond);
        }
    }

    /// Takes what was read, and asks for the part wanted where that is another.
    /// The answer names the encoding where it is no UTF-8.
    fn read(&mut self) -> Option<&'static str> {
        match self.reading.poll() {
            Some(Ok(Got::Part(part))) if part.at == self.wanted => {
                self.part = Some(part);
                self.land();
            }
            // the person went on to another part meanwhile
            Some(Ok(Got::Part(_))) => {}
            Some(Ok(Got::Other(encoding))) => return Some(encoding),
            Some(Err(why)) => self.failed = Some(why),
            None => {}
        }
        let is_there = self.part.as_ref().is_some_and(|part| part.at == self.wanted);
        if is_there || self.failed.is_some() || self.reading.is_reading() {
            return None;
        }
        let (source, at) = (Arc::clone(&self.file.source), self.wanted);
        self.reading.ask(move || {
            let (from, most) = range_of(at);
            let bytes = read_part(&*source, from, most)?;
            let other = other_encoding(&bytes).filter(|_| at.get() == 0);
            Ok(other.map_or_else(|| Got::Part(Part::of(at, &bytes)), Got::Other))
        });
        None
    }

    fn land(&mut self) {
        match self.lands {
            Lands::First => self.strip.to_first(),
            Lands::Last => self.strip.to_last(),
        }
    }

    /// The last part there is.
    fn last(&self) -> Index<Chunk, u64> {
        Index::new(self.file.size.get().div_ceil(PART_BYTES.get()).saturating_sub(1))
    }

    /// Shows the part `to`, now where it is there and else once it is read.
    fn show(&mut self, to: Index<Chunk, u64>, lands: Lands) {
        self.lands = lands;
        if to != self.wanted {
            (self.wanted, self.failed) = (to, None);
        }
        if self.part.as_ref().is_some_and(|part| part.at == to) {
            self.land();
        }
    }

    fn go(&mut self, beyond: Beyond) {
        let (at, last) = (self.wanted.get(), self.last());
        match beyond {
            Beyond::First => self.show(Index::new(0), Lands::First),
            Beyond::Last => self.show(last, Lands::Last),
            Beyond::Before if at > 0 => self.show(Index::new(at - 1), Lands::Last),
            Beyond::After if at < last.get() => self.show(Index::new(at + 1), Lands::First),
            Beyond::Before | Beyond::After => {}
        }
    }

    /// Which part is shown, and the way to the others; nothing for a text of one part.
    fn parts(&mut self, ui: &mut Ui) {
        let (at, last) = (self.wanted.get(), self.last().get());
        if last == 0 {
            return;
        }
        ui.horizontal(|ui| {
            let from = sized(Bytes::new(at.saturating_mul(PART_BYTES.get())));
            hint(ui, format!("Part {} of {}, from {from} on", at + 1, last + 1));
            let first = (at == 0).then_some("this is the first part.");
            let earlier = ActionButton::new("Earlier", "Shows the part of the text before this one.");
            if ui.add(earlier.disabled_because(first)).clicked() {
                self.show(Index::new(at.saturating_sub(1)), Lands::First);
            }
            let end = (at == last).then_some("this is the last part.");
            let later = ActionButton::new("Later", "Shows the part of the text after this one.");
            if ui.add(later.disabled_because(end)).clicked() {
                self.go(Beyond::After);
            }
            if self.reading.is_reading() {
                hint(ui, "Reading");
            }
        });
    }
}

/// Draws the line `line` of `part`, counted from 0, as `shown`, behind its number. Only the first part knows how many
/// lines stand before its own; in the others the number counts from the start of the part and has a `+`.
fn draw_line(ui: &mut Ui, (part, line): (&Part, Index<Line, u64>), shown: &str) {
    let t = Tokens::of_ui(ui);
    let sign = if part.at.get() == 0 { "" } else { "+" };
    let number = format!("{sign}{}", line.get() + 1);
    let width = part.total().get().to_string().len() + 1;
    let mut job = LayoutJob::default();
    job.append(&format!("{number:>width$}  "), 0.0, mono(&t, t.colors.text_muted));
    job.append(shown, 0.0, mono(&t, t.colors.text));
    ui.add(Label::new(job).truncate());
}

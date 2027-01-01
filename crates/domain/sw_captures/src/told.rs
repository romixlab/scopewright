//! What a person is told of a file, in sentences.

use eventfull_reader_module::api::{LeftOutOwned, RestOwned};
use eventfull_reader_module::tables::{NoteLevel, NoteOwned, Place, sentence};

/// Most sentences of each kind; the last one then says how many more there are.
const SENTENCES_MAX: usize = 32;

/// What is to be known of a file, and what of it is left out.
#[derive(Debug, Clone, Default)]
pub(crate) struct Told {
    notes: Vec<(NoteLevel, String)>,
    left_out: Vec<String>,
}

impl Told {
    /// Something that is good to know.
    pub(crate) fn note(&mut self, text: impl Into<String>) {
        self.notes.push((NoteLevel::Told, text.into()));
    }

    /// Something that makes what is shown doubtful.
    pub(crate) fn doubt(&mut self, text: impl Into<String>) {
        self.notes.push((NoteLevel::Doubtful, text.into()));
    }

    /// Something that is not read.
    pub(crate) fn left_out(&mut self, text: impl Into<String>) {
        self.left_out.push(text.into());
    }

    /// The notes and what is left out, as the app takes them.
    pub(crate) fn sentences(self) -> (Vec<NoteOwned>, Vec<LeftOutOwned>) {
        let more = self.notes.len().saturating_sub(SENTENCES_MAX);
        let last = (more > 0).then(|| (NoteLevel::Doubtful, format!("Further notes: {more}.")));
        let notes = self.notes.into_iter().take(SENTENCES_MAX).chain(last);
        let notes = notes.map(|(level, text)| NoteOwned { level, place: Place::All, text: sentence(&text) });
        let more = self.left_out.len().saturating_sub(SENTENCES_MAX);
        let last = (more > 0).then(|| format!("Further parts that are left out: {more}."));
        let left_out = self.left_out.into_iter().take(SENTENCES_MAX).chain(last);
        let left_out = left_out.map(|text| LeftOutOwned { text: sentence(&text), at: None });
        (notes.collect(), left_out.collect())
    }

    /// What only the reading of the samples showed.
    pub(crate) fn rest(self) -> RestOwned {
        let (notes, left_out) = self.sentences();
        RestOwned { notes, left_out, ..RestOwned::default() }
    }
}

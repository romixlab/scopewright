//! One text on its way into a table.

use super::convert::outcome_in;
use super::error::{ImportError, nonsense};
use super::message::{AnswerOwned, CellsOwned, OutcomeOwned, PIECE_MAX, RequestOwned, rows, size};
use super::sink::{SinkError, TableSink};
use super::talk::{Talk, values_of};
use core::ops::ControlFlow;
use eventfull_dataset::{Columns, Values};
use std::io::Read;
use sw_import_csv::{Choices, Kind, Report, RowCount};
use ww_api::prelude::*;
use ww_si::Bytes;

/// How far an import is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// The bytes of the text whose rows are in the table.
    pub read: Bytes<u64>,
    /// All its bytes.
    pub of: Bytes<u64>,
    /// The rows so far.
    pub rows: RowCount,
}

/// A table that is whole.
#[derive(Debug)]
pub struct Imported<K> {
    /// What [TableSink::whole] gave.
    pub kept: K,
    /// What was read, and what of the text is not in the table. Its lines count from 1, as an editor does.
    pub report: Report,
}

/// What a [step](Import::step) came to.
pub enum Step<R, S: TableSink> {
    /// There is more to do.
    Goes(Import<R, S>),
    /// The table is whole.
    Whole(Imported<S::Kept>),
}

/// What the import does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// It waits until the process is ready.
    Starting,
    /// It reads the next piece of the text.
    Reading,
    /// It takes the rows of the last piece.
    Taking,
    /// It takes the last row and the report.
    Ending,
}

/// A text on its way into a table. It holds one piece of the text and a few blocks of rows, however long the text is.
///
/// Dropped, it is stopped: its process is ended, and its [TableSink] is dropped without being whole.
pub struct Import<R, S> {
    talk: Talk,
    source: R,
    /// The bytes read and asked about, and those whose rows came
    sent: Bytes<u64>,
    progress: Progress,
    choices: Choices,
    columns: Columns,
    /// The kinds of the columns kept, from the left
    kinds: Vec<Kind>,
    sink: S,
    phase: Phase,
}

impl<R: Read, S: TableSink> Import<R, S> {
    /// The import of a `talk` that was asked to start.
    pub(crate) fn new(talk: Talk, (source, len): (R, Bytes<u64>), (choices, columns): (Choices, Columns), sink: S) -> Self {
        let kinds = choices.columns.iter().filter(|column| column.kept).map(|column| column.kind).collect();
        Self {
            talk,
            source,
            sent: Bytes::new(0),
            progress: Progress { read: Bytes::new(0), of: len, rows: RowCount::new(0) },
            choices,
            columns,
            kinds,
            sink,
            phase: Phase::Starting,
        }
    }

    /// How far it is.
    pub fn progress(&self) -> Progress {
        self.progress
    }

    /// Takes it all in. `go` is asked at each step, several times a second also while the process is silent;
    /// [ControlFlow::Break] stops the import.
    ///
    /// It waits for the source, the process and the sink: call it on a thread of its own.
    ///
    /// # Errors
    ///
    /// [ImportError]; [ImportError::Cancelled] when `go` stopped it. No table is there then.
    pub fn run(mut self, mut go: impl FnMut(Progress) -> ControlFlow<()>) -> Result<Imported<S::Kept>, ImportError> {
        loop {
            if go(self.progress).is_break() {
                return Err(ImportError::Cancelled);
            }
            match self.step()? {
                Step::Goes(next) => self = next,
                Step::Whole(imported) => return Ok(imported),
            }
        }
    }

    /// Does the next bounded piece of it: reads a piece of the text, or takes one answer. The web app calls it in its
    /// frames; a native app would wait in it, and calls [Self::run] on a thread.
    ///
    /// # Errors
    ///
    /// [ImportError]. The import is over then, and no table is there.
    pub fn step(mut self) -> Result<Step<R, S>, ImportError> {
        if self.phase == Phase::Reading {
            self.read()?;
            return Ok(Step::Goes(self));
        }
        let Some(answer) = self.talk.hear()? else {
            return Ok(Step::Goes(self));
        };
        if let (Phase::Ending, AnswerOwned::Whole { report }) = (self.phase, &answer) {
            return self.end(report).map(Step::Whole);
        }
        self.heard(answer)?;
        Ok(Step::Goes(self))
    }

    /// Takes an answer after which the import goes on.
    fn heard(&mut self, answer: AnswerOwned) -> Result<(), ImportError> {
        match (self.phase, answer) {
            (Phase::Starting, AnswerOwned::Ready) => {
                self.sink.begin(&self.columns)?;
                self.phase = Phase::Reading;
            }
            (Phase::Taking | Phase::Ending, AnswerOwned::Block { cells }) => self.take(cells)?,
            (Phase::Taking, AnswerOwned::Took { total }) if total == self.sent => {
                self.progress.read = total;
                self.phase = Phase::Reading;
            }
            _ => return Err(nonsense("it answers what it was not asked")),
        }
        Ok(())
    }

    /// Reads the next piece and asks for its rows; at the end asks for the last.
    fn read(&mut self) -> Result<(), ImportError> {
        let expected = self.progress.of;
        let left = expected.get().saturating_sub(self.sent.get());
        if left == 0 {
            self.check_end()?;
            self.phase = Phase::Ending;
            return self.talk.ask(RequestOwned::End);
        }
        let len = left.min(size(PIECE_MAX).get());
        let mut piece = Vec::new();
        self.source.by_ref().take(len).read_to_end(&mut piece).map_err(ImportError::Source)?;
        self.sent += size(piece.len());
        if size(piece.len()).get() != len {
            return Err(ImportError::Shorter { expected, had: self.sent });
        }
        self.phase = Phase::Taking;
        self.talk.ask(RequestOwned::Piece { bytes: MaxLen::new_unchecked(piece) })
    }

    /// Whether the text ends where it should.
    fn check_end(&mut self) -> Result<(), ImportError> {
        let mut more = Vec::new();
        self.source.by_ref().take(1).read_to_end(&mut more).map_err(ImportError::Source)?;
        if more.is_empty() {
            Ok(())
        } else {
            Err(ImportError::Longer { expected: self.progress.of })
        }
    }

    /// Hands the next rows to the sink, once there is room for them.
    fn take(&mut self, cells: CellsOwned) -> Result<(), ImportError> {
        let len = rows(usize::try_from(cells.rows.get()).unwrap_or(usize::MAX));
        let values = values_of(cells, &self.kinds, self.progress.rows, self.sent)?;
        let needs = values
            .iter()
            .fold(Bytes::new(0), |all: Bytes<u64>, values| all.saturating_add(size_of_values(values)));
        if let Some(room) = self.sink.room()?.filter(|room| *room < needs) {
            return Err(SinkError::Full { needs, room }.into());
        }
        self.sink.append(values)?;
        self.progress.rows += len;
        Ok(())
    }

    fn end(self, report: &OutcomeOwned) -> Result<Imported<S::Kept>, ImportError> {
        let report = outcome_in(report, self.progress.rows, &self.choices).map_err(ImportError::Nonsense)?;
        let kept = self.sink.whole(&report)?;
        Ok(Imported { kept, report })
    }
}

/// What cells take in a table that is not packed: 8 bytes each, and the bytes of a text.
fn size_of_values(values: &Values) -> Bytes<u64> {
    let texts: usize = match values {
        Values::Texts(texts) => texts.iter().flatten().map(|text| text.len()).sum(),
        _ => 0,
    };
    size(values.len().saturating_mul(8).saturating_add(texts))
}

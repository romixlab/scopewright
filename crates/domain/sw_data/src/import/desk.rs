//! The reader at work: it takes one request at a time and gives the answers one by one. The process of an import serves
//! it over its pipes; the web app calls it in place. An import that begins with a call of a reader is served by
//! `readers_desk` instead.

use super::convert::{cells_out, choices_in, failure_out, outcome_out};
use super::look::look;
use super::message::{AnswerOwned, RequestOwned, VERSION, size};
use super::readers_desk::{Readers, serve_calls};
use std::collections::VecDeque;
use std::io::{BufWriter, Read, Write};
use sw_data_api::CsvChoicesOwned;
use sw_import_csv::{BLOCK_CELLS_MAX, CsvError, Reader, Sample};
use sw_link::{ServeError, frame, reason};
use ww_api::prelude::*;
use ww_si::Bytes;

/// Serves one import to the app at the other end of `input` and `output`, until it is done or the app is gone.
///
/// Call it once the process is confined: what it reads comes from a stranger. It holds a piece of the text, a row and
/// the cells read from a part of the piece, so its memory does not grow with the text.
///
/// The first request decides what it is: a text of the CSV reader, or a file for any reader of the app.
///
/// # Errors
///
/// [ServeError] when the connection fails or a message of the app does not read.
pub fn serve(input: &mut impl Read, output: &mut impl Write) -> Result<(), ServeError> {
    let mut output = BufWriter::new(output);
    let mut desk = Desk::default();
    while !desk.is_over {
        let Some(message) = frame::read(input)? else {
            return Ok(());
        };
        let request = RequestOwned::from_ww_bytes_owned(&message).map_err(ServeError::Message)?;
        if matches!(request, RequestOwned::Reader { .. }) && desk.is_idle() {
            let module = sw_readers::built_in();
            let readers = Readers { id: sw_readers::MODULE, module: &module };
            return serve_calls(&readers, Some(request), input, output.get_mut());
        }
        desk.ask(request);
        answer_all(&mut desk, &mut output)?;
    }
    Ok(())
}

/// Works at what `desk` was asked for until nothing is left, and writes each answer to `output`.
fn answer_all(desk: &mut Desk, output: &mut impl Write) -> Result<(), ServeError> {
    loop {
        match desk.work() {
            Work::Said(answer) => {
                let bytes = answer.to_ww_bytes_owned().map_err(ServeError::Message)?;
                frame::write(output, &bytes)?;
            }
            Work::Goes => {}
            Work::Waits => return Ok(()),
        }
    }
}

/// What a bounded piece of work gave.
#[derive(Debug)]
pub(crate) enum Work {
    /// The next answer.
    Said(AnswerOwned),
    /// Nothing yet; there is more to do.
    Goes,
    /// Everything asked is answered.
    Waits,
}

/// The reader of one import.
#[derive(Debug, Default)]
pub(crate) struct Desk {
    reading: Option<Box<Reading>>,
    /// Answers not taken yet: the blocks of one feed, and one more
    said: VecDeque<AnswerOwned>,
    /// Whether nothing can be asked any more
    is_over: bool,
}

/// A text being read.
#[derive(Debug)]
struct Reading {
    reader: Reader,
    /// The piece at work, and how much of it is read.
    piece: Vec<u8>,
    at: usize,
    /// The most lines read at a time: their rows fill one block at most, however short they are.
    lines_max: usize,
    /// The bytes of all pieces.
    total: Bytes<u64>,
}

impl Reading {
    fn new(choices: &CsvChoicesOwned) -> Result<Self, CsvError> {
        let choices = choices_in(choices)?;
        let kept = choices.columns.iter().filter(|column| column.kept).count().max(1);
        let lines_max = (BLOCK_CELLS_MAX / kept).max(1);
        Ok(Self {
            reader: Reader::new(choices)?,
            piece: Vec::new(),
            at: 0,
            lines_max,
            total: Bytes::new(0),
        })
    }

    /// Reads the next part of the piece.
    fn feed(&mut self, said: &mut VecDeque<AnswerOwned>) -> Result<(), CsvError> {
        let left = self.piece.get(self.at..).unwrap_or_default();
        // each line has one of these bytes at its end, in every encoding
        let mut ends = (1..).zip(left).filter(|(_, byte)| matches!(**byte, b'\n' | b'\r'));
        let len = ends.nth(self.lines_max - 1).map_or(left.len(), |(behind, _)| behind);
        let part = left.get(..len).unwrap_or(left);
        self.at += part.len();
        self.reader.read(part, |block| said.push_back(AnswerOwned::Block { cells: cells_out(block) }))?;
        if self.at >= self.piece.len() {
            self.piece = Vec::new();
            said.push_back(AnswerOwned::Took { total: self.total });
        }
        Ok(())
    }
}

impl Desk {
    /// Whether no text is at work.
    fn is_idle(&self) -> bool {
        self.reading.is_none() && self.said.is_empty() && !self.is_over
    }

    /// Takes a request. Its answers come from [Self::work]; ask again once that waits.
    pub(crate) fn ask(&mut self, request: RequestOwned) {
        match request {
            RequestOwned::Preview { contract, .. } | RequestOwned::Start { contract, .. } if contract != VERSION => {
                self.refuse(&format!("it is of version {VERSION}, and the app of version {contract}"));
            }
            RequestOwned::Preview { bytes, is_whole, choices, .. } => match look(Sample { bytes: &bytes, whole: is_whole }, choices) {
                Ok(preview) => self.said.push_back(AnswerOwned::Previewed { preview }),
                Err(error) => self.fail(&error),
            },
            RequestOwned::Start { choices, .. } => match Reading::new(&choices) {
                Ok(reading) => {
                    self.reading = Some(Box::new(reading));
                    self.said.push_back(AnswerOwned::Ready);
                }
                Err(error) => self.fail(&error),
            },
            RequestOwned::Piece { bytes } => self.take(bytes.into_inner()),
            RequestOwned::End => self.end(),
            RequestOwned::Reader { .. } => self.refuse("it reads a text, and the app asks for a reader"),
            RequestOwned::Unknown(_) => self.refuse("the app asks what this version does not know"),
        }
    }

    /// Does the next piece of work, or gives the next answer.
    pub(crate) fn work(&mut self) -> Work {
        if let Some(answer) = self.said.pop_front() {
            return Work::Said(answer);
        }
        let Some(reading) = self.reading.as_mut().filter(|reading| !reading.piece.is_empty()) else {
            return Work::Waits;
        };
        if let Err(error) = reading.feed(&mut self.said) {
            self.fail(&error);
        }
        Work::Goes
    }

    fn take(&mut self, piece: Vec<u8>) {
        let Some(reading) = &mut self.reading else {
            self.refuse("no import was started");
            return;
        };
        reading.total += size(piece.len());
        reading.at = 0;
        reading.piece = piece;
        if reading.piece.is_empty() {
            self.said.push_back(AnswerOwned::Took { total: reading.total });
        }
    }

    fn end(&mut self) {
        let Some(reading) = self.reading.take() else {
            self.refuse("no import was started");
            return;
        };
        match reading.reader.finish() {
            Ok((last, report)) => {
                self.said.extend(last.map(|block| AnswerOwned::Block { cells: cells_out(block) }));
                self.said.push_back(AnswerOwned::Whole { report: outcome_out(&report) });
                self.is_over = true;
            }
            Err(error) => self.fail(&error),
        }
    }

    fn fail(&mut self, error: &CsvError) {
        self.over(AnswerOwned::Failed { why: failure_out(error) });
    }

    fn refuse(&mut self, why: &str) {
        self.over(AnswerOwned::Refused { reason: reason(why) });
    }

    fn over(&mut self, last: AnswerOwned) {
        self.reading = None;
        self.is_over = true;
        self.said.push_back(last);
    }
}

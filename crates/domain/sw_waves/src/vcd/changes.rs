//! The changes of a file: what follows its definitions.

use super::words::{Word, Words};
use crate::counts::{Counts, Pause};
use crate::keep::{Keep, Value};
use crate::signals::{Kind, Signals, count};
use crate::time::{Step, Times};
use crate::{Level, Levels};
use sw_items::wave::WAVE_TEXT_MAX;
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// Words of a strength and of a code behind a value of an extended VCD file, `p0011 6 6 !`.
const STRENGTH_WORDS: u8 = 3;

/// What the next word is.
#[derive(Debug, Default)]
enum Wants {
    #[default]
    Any,
    /// The code of the signal that has this value now, as the file writes it, with its first letter.
    Code(Vec<u8>),
    /// Something of a command that is read over to its end.
    End,
    /// So many words that are read over.
    Skip(u8),
}

/// Reads the changes.
#[derive(Debug)]
pub struct Changes {
    words: Words,
    is_last: bool,
    state: State,
}

/// Where the reading stands.
#[derive(Debug)]
struct State {
    signals: Signals,
    times: Times,
    wants: Wants,
    counts: Counts,
}

impl Changes {
    /// Reads the changes of `signals` from the byte `at` of the file on, whose times count in `step`.
    pub fn new(signals: Signals, step: Step, at: Bytes<u64>) -> Self {
        let state = State {
            signals,
            times: Times::new(step),
            wants: Wants::Any,
            counts: Counts::default(),
        };
        Self { words: Words::from(at), is_last: false, state }
    }

    /// Takes the next `piece` of the file, the last one where `is_last`, once [Self::read] wants it.
    pub fn feed(&mut self, piece: Vec<u8>, is_last: bool) {
        self.is_last = is_last;
        self.words.feed(piece, is_last);
    }

    /// Reads the piece and hands each change to `keep`, until that is full or the piece is read.
    pub fn read(&mut self, keep: &mut impl Keep) -> Pause {
        loop {
            if keep.is_full() {
                return Pause::Full;
            }
            if self.state.counts.is_over() {
                break;
            }
            let Some(word) = self.words.next() else {
                if self.is_last {
                    break;
                }
                return Pause::Piece;
            };
            self.state.word(&word, keep);
        }
        self.state.counts.is_cut |= !matches!(self.state.wants, Wants::Any);
        self.state.wants = Wants::Any;
        keep.end(self.state.times.now());
        Pause::End
    }

    /// How much of the file is read.
    pub fn at(&self) -> Bytes<u64> {
        self.words.at()
    }

    /// What was not as it should be so far.
    pub fn counts(&self) -> &Counts {
        &self.state.counts
    }

    /// The signals of the file.
    pub fn signals(&self) -> &Signals {
        &self.state.signals
    }
}

impl State {
    fn word(&mut self, word: &Word<'_>, keep: &mut impl Keep) {
        // of the last word of a file a part may be missing, which would make another time or another signal of it
        if word.is_open && word.bytes != b"$end" {
            self.counts.is_cut = true;
            return;
        }
        match core::mem::take(&mut self.wants) {
            Wants::Any => self.begin(word, keep),
            Wants::Code(value) => self.change(&value, word.bytes, keep),
            Wants::End if word.bytes != b"$end" => self.wants = Wants::End,
            Wants::Skip(left) if left > 1 => self.wants = Wants::Skip(left - 1),
            Wants::End | Wants::Skip(_) => {}
        }
    }

    /// Passes over a word that begins with `first` and is longer than any that reads.
    fn long(&mut self, first: u8) {
        if matches!(first, b'b' | b'B' | b'r' | b'R') {
            // the code of its signal comes next, and is no change of its own
            self.wants = Wants::Skip(1);
        }
        count(&mut self.counts.damaged);
    }

    /// Reads a `word` that begins something.
    fn begin(&mut self, word: &Word<'_>, keep: &mut impl Keep) {
        let Some((first, rest)) = word.bytes.split_first() else { return };
        // a long text is cut, and anything else that long is damaged
        if word.is_long && !matches!(first, b's' | b'S') {
            return self.long(*first);
        }
        match first {
            b'#' => self.time(rest),
            b'$' => self.command(rest),
            b'b' | b'B' | b'r' | b'R' | b's' | b'S' => {
                if word.is_long {
                    count(&mut self.counts.cut);
                }
                self.wants = Wants::Code(word.bytes.to_vec());
            }
            b'p' => {
                count(&mut self.counts.strengths);
                self.wants = Wants::Skip(STRENGTH_WORDS);
            }
            _ if Level::of(*first).is_none() => count(&mut self.counts.damaged),
            // some programs write a space before the code
            _ if rest.is_empty() => self.wants = Wants::Code(vec![*first]),
            _ => self.change(&[*first], rest, keep),
        }
    }

    fn command(&mut self, name: &[u8]) {
        let is_plain = matches!(name, b"end" | b"dumpvars" | b"dumpall" | b"dumpon" | b"dumpoff") || name.starts_with(b"dumpports");
        if !is_plain {
            self.wants = Wants::End;
        }
    }

    /// Goes to the time that `digits` say.
    fn time(&mut self, digits: &[u8]) {
        let said = core::str::from_utf8(digits).ok().filter(|text| text.bytes().all(|digit| digit.is_ascii_digit()));
        let Some(digits) = said.filter(|text| !text.is_empty()) else {
            return count(&mut self.counts.damaged);
        };
        // digits alone do not parse only where the number is too large
        let Ok(said) = digits.parse::<u64>().map(Count::new) else {
            self.counts.is_past = true;
            return;
        };
        if let Err(stop) = self.times.go(said) {
            self.counts.stopped(stop);
        }
    }

    /// Says that the signal with `code` has the `value` now, which the file writes so.
    fn change(&mut self, value: &[u8], code: &[u8], keep: &mut impl Keep) {
        let Some((signal, kind)) = self.signals.find(code) else {
            if self.signals.is_whole() {
                count(&mut self.counts.unknown);
            }
            return;
        };
        if let Some(value) = self.value(kind, value) {
            keep.change(signal, self.times.now(), &value);
        }
    }

    /// The `value` of a signal of `kind`; `None` for one that is not kept, which is counted.
    fn value(&mut self, kind: Kind, value: &[u8]) -> Option<Value> {
        let (first, rest) = value.split_first()?;
        match (kind, first) {
            (Kind::Levels(width), b'b' | b'B') => self.levels(Levels::of(rest, width)),
            (Kind::Levels(width), _) if Level::of(*first).is_some() => self.levels(Levels::of(value, width)),
            (Kind::Number, b'r' | b'R') => self.number(rest),
            (Kind::Text, b's' | b'S') => Some(Value::Text(self.text(rest))),
            (Kind::Event, b'1') => Some(Value::Event),
            // the value of an event before it happens says nothing
            (Kind::Event, _) if Level::of(*first).is_some() => None,
            _ => {
                count(&mut self.counts.other_kind);
                None
            }
        }
    }

    fn levels(&mut self, levels: Option<(Levels, bool)>) -> Option<Value> {
        let Some((levels, is_cut)) = levels else {
            count(&mut self.counts.damaged);
            return None;
        };
        if is_cut {
            count(&mut self.counts.cut);
        }
        Some(Value::Levels(levels))
    }

    fn number(&mut self, text: &[u8]) -> Option<Value> {
        let Some(number) = core::str::from_utf8(text).ok().and_then(|text| text.parse::<f64>().ok()) else {
            count(&mut self.counts.damaged);
            return None;
        };
        if !number.is_finite() {
            count(&mut self.counts.not_finite);
            return None;
        }
        Some(Value::Number(number))
    }

    fn text(&mut self, text: &[u8]) -> String {
        let mut text = String::from_utf8_lossy(text).into_owned();
        if text.len() > WAVE_TEXT_MAX {
            count(&mut self.counts.cut);
            text.truncate(text.floor_char_boundary(WAVE_TEXT_MAX));
        }
        text
    }
}

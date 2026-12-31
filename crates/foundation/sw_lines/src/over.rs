//! A decoder of lines as a decoder of the contract.

use crate::batch::{CHANGES_MAX, LINE_BATCH_PATH, LineBatch, LineStep, TimeBase};
use crate::filter::Clean;
use crate::level::Levels;
use crate::stage::{Filter, Setup, Stage};
use alloc::vec;
use alloc::vec::Vec;
use sw_decode_api::{Decoder, Input, ItemType, Line, NotAnItem, Output, Port, Span};
use sw_items::lines::{LINE_NOTE_PATH, LineNote, LineNoteWhat};
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// The input of every decoder of lines: all its lines, joined.
pub const LINES: Port = Port::linked("lines", ItemType::linked("sw_lines", LINE_BATCH_PATH));
/// The output with the notes on its lines, which every decoder of lines has.
pub const NOTES: Port = Port::linked("notes", ItemType::of(&sw_items::ITEMS, LINE_NOTE_PATH));

/// Fewest samples in a bit or half a clock period that a decoder reads well.
const SAMPLES_MIN: Count<Item, i64> = Count::new(4);
/// Longest note in bytes.
const NOTE_MAX: usize = 128;

/// What a [LinesDecoder] knows beside the step it is given.
#[derive(Debug, Clone, Copy)]
pub struct Reading {
    /// When ticks are.
    pub base: TimeBase,
    /// 1 for each line that is there.
    pub present: u64,
    /// The usual half period of the clock or length of a bit, in ticks.
    pub usual: Option<i64>,
}

impl Reading {
    /// Whether `line` is there.
    #[must_use]
    pub const fn has(&self, line: u8) -> bool {
        line < 64 && (self.present >> line) & 1 == 1
    }
}

/// A decoder of clean lines: what a protocol adds to [OverLines].
pub trait LinesDecoder: Send {
    /// Takes the next step. At a change, the levels before it are those of the step before: data that changes with a clock
    /// edge is read as it was.
    fn step(&mut self, reading: &Reading, step: Clean, out: &mut dyn Output);

    /// Nothing more comes: what is open is written as it is.
    fn finish(&mut self, reading: &Reading, out: &mut dyn Output);
}

/// What was taken out of one line.
#[derive(Debug, Clone, Copy, Default)]
struct TakenOut {
    pulses: u64,
    shortest: i64,
}

/// A decoder over the lines `lines`, with the [Stage] before it.
pub struct OverLines<D> {
    lines: &'static [Line],
    setup: Setup,
    decoder: D,
    begun: Option<Begun>,
    /// Kept from batch to batch.
    clean: Vec<Clean>,
}

/// What is known once the first batch came.
struct Begun {
    stage: Stage,
    reading: Reading,
    sampled: Option<i64>,
    first: i64,
    /// The last tick told.
    last: i64,
    taken_out: Vec<TakenOut>,
    is_slow: bool,
    /// A filter that was set and can take nothing out, until that is told.
    idle: Option<Nanos<u64>>,
    /// The last step said that the levels hold up to `last`.
    is_held: bool,
}

impl<D: LinesDecoder> OverLines<D> {
    /// `decoder` over `lines`, read as `setup` says.
    pub fn new(lines: &'static [Line], setup: Setup, decoder: D) -> Self {
        Self { lines, setup, decoder, begun: None, clean: Vec::new() }
    }

    /// Gives the decoder what the stage let through.
    fn pass_on(&mut self, out: &mut dyn Output) {
        let Some(begun) = &mut self.begun else { return };
        begun.reading.usual = begun.stage.usual();
        for step in self.clean.drain(..) {
            if let Clean::TakenOut { line, .. } = step
                && let Some(taken_out) = begun.taken_out.get_mut(usize::from(line))
            {
                taken_out.pulses = taken_out.pulses.saturating_add(1);
                taken_out.shortest = begun.stage.shortest(line);
            }
            self.decoder.step(&begun.reading, step, out);
        }
        begun.tell_slow(out);
        // the note spans what was read, so it waits for more than the first level
        if begun.last > begun.first {
            begun.tell_idle(out);
        }
    }
}

/// The longest filter of `setup` that was set and is no longer than the `sampled` ticks from a sample to the next: every
/// pulse of the samples lasts at least one of them.
fn idle_filter(setup: &Setup, base: &TimeBase, sampled: Option<i64>) -> Option<Nanos<u64>> {
    let sampled = sampled?;
    let idle = |filter: &Filter| match filter {
        Filter::Set(time) if time.get() > 0 && base.ticks(*time) <= sampled => Some(*time),
        _ => None,
    };
    setup.filters.iter().filter_map(idle).max()
}

impl Begun {
    fn new((lines, setup): (usize, &Setup), batch: &LineBatch<'_>, first: i64) -> Self {
        let sampled = batch.sampled.map(|ticks| i64::try_from(ticks).unwrap_or(i64::MAX));
        Self {
            stage: Stage::new(setup.clone(), batch.base),
            reading: Reading { base: batch.base, present: batch.present, usual: None },
            sampled,
            first,
            last: first,
            taken_out: vec![TakenOut::default(); lines],
            is_slow: false,
            idle: idle_filter(setup, &batch.base, sampled),
            is_held: false,
        }
    }

    /// Says once when the lines are sampled too slowly.
    fn tell_slow(&mut self, out: &mut dyn Output) {
        let (Some(sampled), Some(usual)) = (self.sampled, self.reading.usual) else {
            return;
        };
        if self.is_slow || usual >= sampled.saturating_mul(SAMPLES_MIN.get()) {
            return;
        }
        self.is_slow = true;
        let base = self.reading.base;
        self.note(LineNoteWhat::TooSlow { sample: base.lasts(sampled), bit: base.lasts(usual) }, out);
    }

    /// Says once that the filter is no longer than a sample.
    fn tell_idle(&mut self, out: &mut dyn Output) {
        if let (Some(shortest), Some(sampled)) = (self.idle.take(), self.sampled) {
            let sample = self.reading.base.lasts(sampled);
            self.note(LineNoteWhat::FilterIdle { shortest, sample }, out);
        }
    }

    /// Says how many pulses were taken out of each of `lines`.
    fn tell_taken_out(&self, lines: &'static [Line], out: &mut dyn Output) {
        for (line, taken_out) in lines.iter().zip(&self.taken_out).filter(|(_, taken_out)| taken_out.pulses > 0) {
            let what = LineNoteWhat::TakenOut {
                line: MaxLen::new_unchecked(line.name),
                pulses: Count::new(taken_out.pulses),
                shortest: self.reading.base.lasts(taken_out.shortest),
            };
            self.note(what, out);
        }
    }

    /// Writes a note over all that was read so far: notes begin where the lines do, so they come in order.
    fn note(&self, what: LineNoteWhat<'_>, out: &mut dyn Output) {
        let base = self.reading.base;
        let (start, end): (Nanos<i64>, Nanos<i64>) = (base.at(self.first), base.at(self.last.max(self.first)));
        let mut buffer = [0; NOTE_MAX];
        let note = LineNote { start, end, what };
        let bytes = note.to_ww_bytes(&mut buffer).expect("the buffer holds the longest note");
        out.put(&NOTES.name, Span { start, end }, bytes);
    }

    /// The changes of a batch, in order of time; one that is not after the tick before it is left out.
    fn change(&mut self, at: i64, levels: Levels, clean: &mut Vec<Clean>) -> bool {
        // the levels are held up to a tick at which they may change
        let is_later = at > self.last || (self.is_held && at == self.last);
        if is_later {
            self.last = at;
            self.is_held = false;
            self.stage.change(at, self.only_present(levels), clean);
        }
        is_later
    }

    /// `levels` with every line that is missing unknown.
    fn only_present(&self, levels: Levels) -> Levels {
        Levels::new(levels.value(), levels.unknown() | !self.reading.present)
    }

    /// Takes `step` in; `false` when a part of it lies before what came already.
    fn take(&mut self, step: &LineStep<'_>, clean: &mut Vec<Clean>) -> bool {
        let took = self.take_step(step, clean);
        self.is_held = matches!(step, LineStep::Held { .. });
        took
    }

    /// Takes the changes in; `false` when the columns do not fit each other or one lies before what came already.
    fn take_changes(&mut self, (ticks, value, other): Columns<'_, '_>, clean: &mut Vec<Clean>) -> bool {
        let mut others = other.map(|other| other.iter());
        let mut all = true;
        for (at, value) in ticks.iter().zip(value.iter()) {
            let (Ok(at), Ok(value)) = (at, value) else { return false };
            let other = match others.as_mut().map(Iterator::next) {
                None => 0,
                Some(Some(Ok(other))) => other,
                // a column shorter than the others
                Some(_) => return false,
            };
            all &= self.change(at, Levels::new(value, other), clean);
        }
        all && ticks.len() == value.len()
    }

    fn take_step(&mut self, step: &LineStep<'_>, clean: &mut Vec<Clean>) -> bool {
        match step {
            LineStep::Level { at, value, other } => {
                let is_later = *at >= self.last;
                if is_later {
                    self.last = *at;
                    self.stage.state(*at, self.only_present(Levels::new(*value, *other)), clean);
                }
                is_later
            }
            LineStep::Changes { ticks, value, other } => self.take_changes((ticks, value, other.as_ref()), clean),
            LineStep::Gap { from, to } => {
                let is_later = *from >= self.last && to >= from;
                if is_later {
                    self.last = *to;
                    self.stage.gap((*from, *to), clean);
                }
                is_later
            }
            LineStep::Held { to } => {
                let is_later = *to >= self.last;
                if is_later {
                    self.last = *to;
                    self.stage.hold(*to, clean);
                }
                is_later
            }
            // a host and its worker are of one build, so this is a broken batch
            LineStep::Unknown(_) => false,
        }
    }
}

/// The columns of [LineStep::Changes]: when, the levels, and which of them are neither 0 nor 1.
type Columns<'a, 'i> = (&'a Column<'i, i64>, &'a Column<'i, u64>, Option<&'a Column<'i, u64>>);
/// One of them.
type Column<'i, T> = MaxLen<RefVec<'i, T>, CHANGES_MAX>;

/// The first tick `step` names.
fn first_of(step: &LineStep<'_>) -> Option<i64> {
    match step {
        LineStep::Level { at, .. } => Some(*at),
        LineStep::Changes { ticks, .. } => ticks.iter().next()?.ok().map(|at| at.saturating_sub(1)),
        LineStep::Gap { from, .. } => Some(*from),
        LineStep::Held { to } => Some(*to),
        LineStep::Unknown(_) => None,
    }
}

impl<D: LinesDecoder> Decoder for OverLines<D> {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        let batch = LineBatch::from_ww_bytes(input.item).or(Err(NotAnItem))?;
        if self.begun.is_none() {
            let first = first_of(&batch.step).ok_or(NotAnItem)?;
            self.begun = Some(Begun::new((self.lines.len(), &self.setup), &batch, first));
        }
        let Some(begun) = &mut self.begun else { return Err(NotAnItem) };
        let all = begun.take(&batch.step, &mut self.clean);
        self.pass_on(out);
        if all { Ok(()) } else { Err(NotAnItem) }
    }

    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, out: &mut dyn Output) {
        // batches were lost, so nothing is known until the next one: it comes after the last tick told
        if let Some(begun) = &mut self.begun {
            let last = begun.last;
            begun.stage.gap((last, last), &mut self.clean);
        }
        self.pass_on(out);
    }

    fn finish(&mut self, out: &mut dyn Output) {
        if let Some(begun) = &mut self.begun {
            begun.stage.finish(&mut self.clean);
        }
        self.pass_on(out);
        if let Some(begun) = &mut self.begun {
            begun.tell_idle(out);
            self.decoder.finish(&begun.reading, out);
            begun.tell_taken_out(self.lines, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batch::encode;
    use crate::stage::PaceOf;
    use sw_decode_api::Decoded;
    use sw_items::lines::{LineNoteOwned, LineNoteWhatOwned};

    static ONE: [Line; 1] = [Line { name: "one", description: "A line.", needed: true }];

    /// Reads nothing off its line.
    struct Deaf;

    impl LinesDecoder for Deaf {
        fn step(&mut self, _reading: &Reading, _step: Clean, _out: &mut dyn Output) {}
        fn finish(&mut self, _reading: &Reading, _out: &mut dyn Output) {}
    }

    /// The notes on a quiet line of ticks of 1 ns, `sampled` that often and read with `filter`.
    fn notes(filter: Filter, sampled: Option<u64>) -> Vec<LineNoteOwned> {
        let setup = Setup { filters: vec![filter], pace: PaceOf::Bit(Nanos::new(10_000)) };
        let mut decoder = OverLines::new(&ONE, setup, Deaf);
        let head = (TimeBase { zero: Nanos::new(0), num: 1, den: 1 }, 1, sampled);
        let mut out: Vec<Decoded> = Vec::new();
        let steps = [
            LineStep::Level { at: 0, value: 1, other: 0 },
            LineStep::Held { to: 500 },
            LineStep::Held { to: 900 },
        ];
        for step in steps {
            let item = encode(head, &[], Some(step));
            let input = Input { port: "lines", span: Span::at(Nanos::new(0)), item: &item };
            decoder.feed(input, &mut out).expect("a batch");
        }
        decoder.finish(&mut out);
        out.iter()
            .map(|decoded| LineNoteOwned::from_ww_bytes_owned(&decoded.item).expect("a note"))
            .collect()
    }

    #[test]
    fn a_filter_no_longer_than_a_sample_is_told_once() {
        let set = Filter::Set(Nanos::new(50));
        let what = |sample| LineNoteWhatOwned::FilterIdle { shortest: Nanos::new(50), sample: Nanos::new(sample) };
        let note = |sample| LineNoteOwned { start: Nanos::new(0), end: Nanos::new(500), what: what(sample) };
        assert_eq!(notes(set, Some(100)), [note(100)]);
        assert_eq!(notes(set, Some(50)), [note(50)], "a pulse of one sample is as long as the filter");
        assert_eq!(notes(set, Some(49)), []);
        assert_eq!(notes(set, None), [], "exact times have no sample");
        assert_eq!(notes(Filter::Off, Some(100)), []);
        assert_eq!(notes(Filter::Auto, Some(100)), []);
    }
}

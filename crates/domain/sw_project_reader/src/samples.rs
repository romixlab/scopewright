//! The samples of a span of a series: laid out first, decoded into the caller's buffers when asked for.

use crate::notes::{Gap, Note, gap};
use crate::{NoteKind, ProjectError, Span, Track};
use std::sync::Arc;
use sw_capture::{Tick, TickSpan, Ticks};
use sw_reader::{Number, SamplePiece, SampleReader, SamplesError};
use ww_si::exact_units::Ratio64;
use ww_si::units::Item;
use ww_si::{Count, Index, Nanos};
use ww_tape::samples::Scalar;

/// Most numbers one read gives, all its channels together.
pub const SAMPLES_MAX: Count<Item, u64> = Count::new(1 << 33);
/// Ticks a second of a clock that counts nanoseconds.
const TICKS_A_SECOND: Option<Ratio64> = Ratio64::int(1_000_000_000);
/// How long a second is, for the times of samples.
const A_SECOND: Nanos<f64> = Nanos::<f64>::bounded(1e9);
/// What the two numbers of a pair are called after their channel.
const PARTS: [&str; 2] = ["I", "Q"];

/// The samples of a span of a series, laid out: how many there are, where they lie, what is missing between them.
#[derive(Clone, Debug)]
pub struct Samples {
    pub(crate) reader: Arc<SampleReader>,
    pub(crate) pieces: Vec<SamplePiece>,
    pub(crate) lanes: Vec<usize>,
    /// Where the run starts.
    pub(crate) origin: Tick,
    names: Vec<String>,
    unit: String,
    len: usize,
    gaps: Vec<Gap>,
    notes: Vec<Note>,
}

/// Lays out `lanes` of the samples of `track` in `span`; every lane without any.
pub(crate) fn lay_out(track: &Track, span: Span, lanes: Option<&[usize]>) -> Result<Samples, ProjectError> {
    let reader = track.reader()?;
    let (shift, origin) = track.place()?;
    let ticks = span.ticks(origin)?;
    let all = lane_names(&reader);
    let lanes = picked(lanes, all.len())?;
    let unfinished = track.unfinished(span, held_to(&reader, shift)?, origin)?;
    let pieces = reader.pieces(ticks, shift)?;
    let count = pieces.iter().fold(0_u64, |sum, piece| sum.saturating_add(piece.len));
    let len = usize::try_from(count)
        .ok()
        .filter(|_| count.saturating_mul(lanes.len() as u64) <= SAMPLES_MAX.get());
    let len = len.ok_or(ProjectError::TooMuch { what: "samples", max: SAMPLES_MAX.get() })?;
    let gaps = gaps(&pieces, (span, ticks), (period(&reader), len), origin);
    let mut notes = damage(&reader, &pieces)?;
    notes.extend(unfinished);
    notes.extend(Note::of_gaps(&gaps, track.name()));
    let names = lanes.iter().filter_map(|lane| all.get(*lane).cloned()).collect();
    Ok(Samples {
        reader,
        pieces,
        lanes,
        origin,
        names,
        unit: track.unit(),
        len,
        gaps,
        notes,
    })
}

/// The numbers `lanes` of a sample that has `all` of them; every one without any.
fn picked(lanes: Option<&[usize]>, all: usize) -> Result<Vec<usize>, SamplesError> {
    let lanes = lanes.map_or_else(|| (0..all).collect(), <[usize]>::to_vec);
    match lanes.iter().find(|lane| **lane >= all) {
        Some(lane) => Err(SamplesError::NoLane { lane: *lane, lanes: all }),
        None => Ok(lanes),
    }
}

impl Samples {
    /// How many samples there are, each with a number for every one of [Self::lanes].
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the span holds no sample.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The names of the numbers a sample has here, a row each.
    pub fn lanes(&self) -> &[String] {
        &self.names
    }

    /// The type of the numbers as recorded.
    pub fn scalar(&self) -> Scalar {
        self.reader.scalar()
    }

    /// The symbol of the unit of the scaled numbers; empty for none.
    pub fn unit(&self) -> &str {
        &self.unit
    }

    /// The samples a second, as a fraction in lowest terms.
    ///
    /// # Errors
    ///
    /// [ProjectError::Damaged] for a track without a rate.
    pub fn rate(&self) -> Result<(u64, u64), ProjectError> {
        rate(&self.reader)
    }

    /// When the first sample was taken, from the start of the run; none without any.
    pub fn start(&self) -> Option<Nanos<i64>> {
        self.pieces.first().map(|piece| Nanos::new(piece.start.0.saturating_sub(self.origin.0)))
    }

    /// What is missing in the span, before, between and after the samples, in order of time.
    pub fn gaps(&self) -> &[Gap] {
        &self.gaps
    }

    /// What a caller has to know of them.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// Decodes them into `rows` as recorded, a row of [Self::len] numbers for each of [Self::lanes]. Many threads write at
    /// once, each to the final place of its samples.
    ///
    /// # Errors
    ///
    /// [ProjectError::Samples] when one does not read: what `rows` hold then is not told.
    pub fn read_into<T: Number>(&self, rows: &mut [&mut [T]]) -> Result<(), ProjectError> {
        Ok(self.reader.decode_into(&self.pieces, &self.lanes, rows)?)
    }

    /// Decodes them into `rows` as [Self::read_into] does, each in the unit of the track.
    ///
    /// # Errors
    ///
    /// As [Self::read_into].
    pub fn scaled_into(&self, rows: &mut [&mut [f32]]) -> Result<(), ProjectError> {
        Ok(self.reader.scaled_into(&self.pieces, &self.lanes, rows)?)
    }

    /// Writes when each was taken into `seconds`, from the start of the run.
    ///
    /// # Errors
    ///
    /// [SamplesError::WrongRoom] unless it has room for [Self::len] times.
    // spirit-level: allow(exact-units-quantity) the caller's own array of plain doubles, as numpy has them
    pub fn times_into(&self, seconds: &mut [f64]) -> Result<(), ProjectError> {
        if seconds.len() != self.len {
            return Err(SamplesError::WrongRoom { samples: self.len }.into());
        }
        let period = period(&self.reader);
        let mut rest = seconds;
        for piece in &self.pieces {
            let start = Nanos::<f64>::bounded(piece.start.0.saturating_sub(self.origin.0) as f64);
            let count = usize::try_from(piece.len).unwrap_or(usize::MAX).min(rest.len());
            let (now, later) = rest.split_at_mut(count);
            fill_times(now.iter_mut(), start, period);
            rest = later;
        }
        Ok(())
    }
}

/// Writes `start` and every `step` after it into `times`, in seconds.
pub(crate) fn fill_times<'t>(times: impl Iterator<Item = &'t mut f64>, start: Nanos<f64>, step: Nanos<f64>) {
    let (start, step, second) = (start.get(), step.get(), A_SECOND.get());
    // spirit-level: allow(exact-units-in-bodies) one division for each of millions of samples, rounded once
    times.enumerate().for_each(|(at, time)| *time = (start + at as f64 * step) / second);
}

/// The names of the numbers a sample of `reader` has.
pub(crate) fn lane_names(reader: &SampleReader) -> Vec<String> {
    let (channels, parts) = (reader.channels(), reader.parts());
    let is_sound = sw_sound::is_sound(reader.def());
    let name = |lane: usize| {
        let channel = sw_sound::channel_name(lane / parts.max(1), (channels, is_sound));
        match PARTS.get(lane % parts.max(1)) {
            Some(part) if parts > 1 => format!("{channel} {part}"),
            _ => channel,
        }
    };
    (0..reader.lanes()).map(name).collect()
}

/// The samples a second of `reader`, whose clock counts nanoseconds, as a fraction in lowest terms.
pub(crate) fn rate(reader: &SampleReader) -> Result<(u64, u64), ProjectError> {
    let rate = TICKS_A_SECOND.and_then(|ticks| ticks.checked_div(reader.period()));
    let rate = rate.ok_or_else(|| ProjectError::Damaged("the track's rate is no rate".to_owned()))?;
    Ok(rate.parts())
}

/// How long it is from a sample to the next.
pub(crate) fn period(reader: &SampleReader) -> Nanos<f64> {
    let (num, den) = reader.period().parts();
    Nanos::<f64>::bounded(num as f64 / den.max(1) as f64)
}

/// Where the last sample the file holds ends; none without any.
fn held_to(reader: &SampleReader, shift: Ticks) -> Result<Option<Tick>, ProjectError> {
    let every = TickSpan::new(Tick(i64::MIN), Tick(i64::MAX)).unwrap_or(TickSpan::instant(Tick(0)));
    Ok(reader.pieces(every, shift)?.last().map(|piece| piece.end))
}

/// What is missing before, between and after `pieces`: at the ends only where `span` says where it starts and stops.
fn gaps(pieces: &[SamplePiece], (span, ticks): (Span, TickSpan), (period, len): (Nanos<f64>, usize), origin: Tick) -> Vec<Gap> {
    let (start, stop) = (span.start.map(|_| ticks.start()), span.stop.map(|_| ticks.end()));
    // a tick more than a period: the ends are rounded to ticks
    let longest = period.get() + 1.0;
    let is_missed = |from: Tick, to: Tick| to.0.saturating_sub(from.0) as f64 > longest;
    let (Some(first), Some(last)) = (pieces.first(), pieces.last()) else {
        let whole = start.zip(stop).filter(|(start, stop)| is_missed(*start, *stop));
        return whole.map(|(start, stop)| gap(Index::new(0), start..stop, origin)).into_iter().collect();
    };
    let mut gaps = Vec::new();
    if let Some(start) = start.filter(|start| is_missed(*start, first.start)) {
        gaps.push(gap(Index::new(0), start..first.start, origin));
    }
    let mut before = 0_u64;
    for (piece, after) in pieces.iter().zip(pieces.iter().skip(1)) {
        before = before.saturating_add(piece.len);
        if piece.is_broken_before(after) {
            gaps.push(gap(Index::new(before), piece.end..after.start, origin));
        }
    }
    // the last sample stands for a period, so all that is missing after it starts at its end
    if let Some(stop) = stop.filter(|stop| stop.0.saturating_sub(last.end.0) > 1) {
        gaps.push(gap(Index::new(len as u64), last.end..stop, origin));
    }
    gaps
}

/// Fails for samples that lie between `pieces`, or could, and have no place in time; a note for those nothing places, and
/// for other parts of the file that do not read.
fn damage(reader: &SampleReader, pieces: &[SamplePiece]) -> Result<Vec<Note>, ProjectError> {
    let first = pieces.iter().map(|piece| piece.first).min();
    let end = pieces.iter().map(|piece| piece.samples().end).max();
    let mut unplaced = 0_usize;
    for damage in reader.damage() {
        match (damage.ordinals, first.zip(end)) {
            (Some(lost), Some((first, end))) if lost.past < first || lost.first > end => {}
            (Some(_), _) => return Err(SamplesError::Damaged(*damage).into()),
            (None, _) => unplaced += 1,
        }
    }
    unplaced += reader.file_damage().iter().filter(|damage| !reader.damage().contains(damage)).count();
    let note = || Note::new(NoteKind::Damage, format!("{unplaced} damaged parts of the track: samples of this span may be lost"));
    Ok((unplaced > 0).then(note).into_iter().collect())
}

//! The lines a decoder reads (DEC-8): channels of one digital lane or of several, joined into one signal.
//!
//! Ticks are nanoseconds of the session. The joined signal is known where every lane is: a gap of one lane is a gap of the
//! signal, and it begins and ends where the least of the lanes does.

use crate::inputs::{Progress, bytes_of};
use crate::levels::{self, LevelReads, State};
use crate::outputs::Break;
use crate::pass::DecodeError;
use crate::tracks::channels_of;
use core::fmt;
use std::borrow::Cow;
use std::collections::VecDeque;
use sw_capture::{Captures, RunId, Ticks, TrackId};
use sw_decode_api::{About, Port};
use sw_lines::{CHANGES_MAX, Levels, LineStep, TimeBase, encode};
use sw_link::{BATCH_BYTES_MAX, BATCH_MAX, WorkOwned};
use ww_api::prelude::MaxLen;
use ww_si::units::{Channel, Item};
use ww_si::{Count, Index, Nanos};

/// Most samples or changes read for one step, of all lanes together: at most as many changes, which fit one step of a worker.
const SAMPLES_MAX: Count<Item, u64> = Count::new(1 << 18);

/// The channels of a lane that is asked only how far it is known.
const NO_CHANNELS: &[usize] = &[];

/// Where a line of a decoder comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wire {
    /// The line, by its place in the decoder's list.
    pub line: Index<Item, u8>,
    /// The source, by its place in the list of sources.
    pub source: Index<Item, u8>,
    /// The channel of that source.
    pub channel: Index<Channel, u16>,
}

/// Why wires do not fit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireError {
    /// The decoder reads items, not lines.
    NoLines,
    /// The decoder reads lines, and none is given.
    OnlyLines,
    /// The decoder has no line at that place.
    UnknownLine {
        /// The place.
        line: Index<Item, u8>,
    },
    /// The decoder has no line of that name.
    NoSuchLine {
        /// The name.
        name: String,
    },
    /// Two channels are given for one line.
    Twice {
        /// The line's name.
        line: String,
    },
    /// The decoder cannot do without a line that is not given.
    Needed {
        /// The line's name.
        line: String,
    },
    /// No source stands at that place of the list.
    UnknownSource {
        /// The place.
        source: Index<Item, u8>,
    },
    /// The lane has fewer channels.
    NoChannel {
        /// The one asked for.
        channel: Index<Channel, u16>,
        /// How many there are.
        channels: Count<Channel, u16>,
    },
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoLines => f.write_str("this decoder reads items, not lines"),
            Self::OnlyLines => f.write_str("this decoder reads lines: choose a channel for each of them"),
            Self::UnknownLine { line } => write!(f, "the decoder has no line {}", line.get()),
            Self::NoSuchLine { name } => write!(f, "the decoder has no line {name}"),
            Self::Twice { line } => write!(f, "two channels are given for the line {line}"),
            Self::Needed { line } => write!(f, "the decoder needs the line {line}"),
            Self::UnknownSource { source } => write!(f, "no source {} is given", source.get()),
            Self::NoChannel { channel, channels } => {
                write!(f, "the lane has {} channels, and channel {} was asked for", channels.get(), channel.get())
            }
        }
    }
}

impl core::error::Error for WireError {}

/// Whether `wires` give the decoder `about` what it needs, out of so many `sources`. Whether a lane has the channel shows
/// when it is read.
///
/// # Errors
///
/// [WireError].
pub fn check_wires(about: &About, wires: &[Wire], sources: usize) -> Result<(), WireError> {
    match (about.lines.is_empty(), wires.is_empty()) {
        (true, true) => return Ok(()),
        (true, false) => return Err(WireError::NoLines),
        (false, true) => return Err(WireError::OnlyLines),
        (false, false) => {}
    }
    let mut given = 0_u64;
    for wire in wires {
        let line = about.lines.get(usize::from(wire.line.get())).ok_or(WireError::UnknownLine { line: wire.line })?;
        let bit = 1_u64 << wire.line.get();
        if given & bit != 0 {
            return Err(WireError::Twice { line: line.name.to_owned() });
        }
        given |= bit;
        if usize::from(wire.source.get()) >= sources {
            return Err(WireError::UnknownSource { source: wire.source });
        }
    }
    let missing = about.lines.iter().enumerate().find(|(at, line)| line.needed && (given >> at) & 1 == 0);
    missing.map_or(Ok(()), |(_, line)| Err(WireError::Needed { line: line.name.to_owned() }))
}

/// Whether the lanes `tracks` of `run`, one for each source, have the channels `wires` ask for.
///
/// # Errors
///
/// [DecodeError::Wires] when one has not, [DecodeError::Store] when the run does not read.
pub fn check_channels(captures: &Captures, (run, tracks): (RunId, &[TrackId]), wires: &[Wire]) -> Result<(), DecodeError> {
    let described = captures.store().described(run)?;
    for wire in wires {
        let track = tracks.get(usize::from(wire.source.get())).ok_or(WireError::UnknownSource { source: wire.source })?;
        let channels = described.track_by_id(*track).and_then(channels_of).unwrap_or(Count::new(0));
        if wire.channel.get() >= channels.get() {
            return Err(WireError::NoChannel { channel: wire.channel, channels }.into());
        }
    }
    Ok(())
}

/// The ports of the decoder `about` that so many `sources` stand for: its inputs, or its one input of lines for each.
#[must_use]
pub fn ports_for(about: &About, sources: usize) -> Cow<'_, [Port]> {
    if about.lines.is_empty() {
        return Cow::Borrowed(&about.inputs);
    }
    Cow::Owned(
        about
            .inputs
            .iter()
            .cycle()
            .take(if about.inputs.is_empty() { 0 } else { sources })
            .cloned()
            .collect(),
    )
}

/// How far a decoder of lines that is done up to `decoded_to` is behind the levels on `tracks` of `run`.
///
/// # Errors
///
/// [DecodeError] when the lanes do not read.
pub fn lines_behind(
    captures: &Captures,
    (run, tracks): (RunId, &[TrackId]),
    decoded_to: Option<Nanos<i64>>,
) -> Result<Nanos<u64>, DecodeError> {
    let shift = captures.place_of(run)?.ok_or(DecodeError::Unplaced)?.shift;
    let lanes = open((captures, run, shift), tracks.iter().map(|track| (*track, NO_CHANNELS)))?;
    let end = lanes.iter().map(|lane| lane.end()).min().unwrap_or(i64::MIN);
    let begin = lanes.iter().filter_map(|lane| lane.begin()).max().unwrap_or(end);
    let from = decoded_to.map_or(begin, |to| to.get().max(begin));
    Ok(Nanos::new(u64::try_from(end.saturating_sub(from)).unwrap_or(0)))
}

/// What `tracks` of `run` hold now, each for its channels in use.
fn open<'a>(
    (captures, run, shift): (&Captures, RunId, Ticks),
    tracks: impl Iterator<Item = (TrackId, &'a [usize])>,
) -> Result<Vec<Box<dyn LevelReads>>, DecodeError> {
    let lane = |(track, channels)| Ok(levels::open(captures.store(), (run, track), (channels, shift))?);
    tracks.map(lane).collect()
}

/// A lane, and what is read of it.
struct Lane {
    track: TrackId,
    /// Its channels in use, and the line each is.
    channels: Vec<usize>,
    lines: Vec<u8>,
}

impl Lane {
    /// The levels of its lines, for those of its channels.
    fn spread(&self, levels: Levels) -> Levels {
        let place = |plane: u64| {
            let line = |(bit, line): (usize, &u8)| ((plane >> bit) & 1) << line;
            self.lines.iter().enumerate().map(line).fold(0, |all, line| all | line)
        };
        Levels::new(place(levels.value()), place(levels.unknown()))
    }

    /// Its track, and its channels in use.
    fn wired(&self) -> (TrackId, &[usize]) {
        (self.track, &self.channels)
    }
}

/// The joined lines of a decoder over one run.
pub(crate) struct Lines {
    run: RunId,
    shift: Ticks,
    lanes: Vec<Lane>,
    reads: Vec<Box<dyn LevelReads>>,
    /// Whether `reads` are of the run as it ended.
    is_whole: bool,
    present: u64,
    /// The first tick not read yet; `None` before the begin is known.
    next: Option<i64>,
    /// The levels at `next`; `None` where they are not known.
    last: Option<Levels>,
    /// Where the gap that is open began.
    gap: Option<i64>,
    /// Steps read and not given yet.
    queue: VecDeque<WorkOwned>,
    /// The gaps read and not told yet.
    breaks: Vec<Break>,
}

impl Lines {
    /// The lines `wires` say, of `tracks` of `run`.
    pub(crate) fn of(captures: &Captures, (run, tracks): (RunId, &[TrackId]), wires: &[Wire]) -> Result<Self, DecodeError> {
        let shift = captures.place_of(run)?.ok_or(DecodeError::Unplaced)?.shift;
        let mut lanes = Vec::new();
        for (source, track) in (0..=u8::MAX).zip(tracks) {
            let of: Vec<&Wire> = wires.iter().filter(|wire| wire.source.get() == source).collect();
            // a source without a wire says nothing, and is not waited for
            if !of.is_empty() {
                lanes.push(Lane {
                    track: *track,
                    channels: of.iter().map(|wire| usize::from(wire.channel.get())).collect(),
                    lines: of.iter().map(|wire| wire.line.get()).collect(),
                });
            }
        }
        check_channels(captures, (run, tracks), wires)?;
        let reads = open((captures, run, shift), lanes.iter().map(Lane::wired))?;
        let present = wires.iter().fold(0, |present, wire| present | (1_u64 << wire.line.get()));
        Ok(Self {
            run,
            shift,
            lanes,
            reads,
            is_whole: false,
            present,
            next: None,
            last: None,
            gap: None,
            queue: VecDeque::new(),
            breaks: Vec::new(),
        })
    }

    /// The next steps of the lines, up to all the run holds now. Empty when nothing can be fed yet.
    pub(crate) fn next(&mut self, captures: &Captures, grows: bool) -> Result<Vec<WorkOwned>, DecodeError> {
        if self.queue.is_empty() {
            self.read(captures, grows)?;
        }
        let (mut batch, mut bytes) = (Vec::new(), 0);
        while batch.len() < BATCH_MAX
            && let Some(work) = self.queue.pop_front_if(|work| batch.is_empty() || bytes + bytes_of(work) <= BATCH_BYTES_MAX)
        {
            bytes += bytes_of(&work);
            batch.push(work);
        }
        Ok(batch)
    }

    /// Reads the next stretch of the lanes into the queue, up to all the run holds now.
    fn read(&mut self, captures: &Captures, grows: bool) -> Result<(), DecodeError> {
        if !self.is_whole {
            // the index of a run that is written tells what it held when it was opened
            self.reads = open((captures, self.run, self.shift), self.lanes.iter().map(Lane::wired))?;
            self.is_whole = !grows;
        }
        if self.next.is_none() {
            // all lanes have to have begun
            let begins: Option<Vec<i64>> = self.reads.iter().map(|reads| reads.begin()).collect();
            self.next = begins.and_then(|begins| begins.into_iter().max());
        }
        let Some(from) = self.next else { return Ok(()) };
        let samples = Count::new(SAMPLES_MAX.get() / self.reads.len().max(1) as u64);
        let mut to = self.reads.iter().map(|reads| reads.end()).min().unwrap_or(from);
        if to <= from {
            return Ok(());
        }
        for reads in &self.reads {
            to = to.min(reads.reach(from, samples)?);
        }
        let states = self.joined((from, to))?;
        self.next = Some(to);
        let work = self.work_of(&states, (from, to));
        self.queue.extend(work);
        Ok(())
    }

    /// The joined levels from `span.0` up to `span.1`: a level for each line, `None` where a lane has none.
    fn joined(&mut self, span: (i64, i64)) -> Result<Vec<State>, DecodeError> {
        let mut parts = Vec::new();
        for (lane, reads) in self.lanes.iter().zip(&mut self.reads) {
            let mut states = Vec::new();
            reads.states(span, &mut states)?;
            for (_, state) in &mut states {
                *state = state.map(|levels| lane.spread(levels));
            }
            parts.push(states);
        }
        if let [_] = parts.as_slice() {
            return Ok(parts.pop().unwrap_or_default());
        }
        let mut ticks: Vec<i64> = parts.iter().flatten().map(|(at, _)| *at).collect();
        ticks.sort_unstable();
        ticks.dedup();
        let mut at = vec![0_usize; parts.len()];
        let mut joined = Vec::new();
        for tick in ticks {
            let mut all = Some(Levels::new(0, 0));
            for (states, at) in parts.iter().zip(&mut at) {
                while states.get(*at).is_some_and(|(from, _)| *from <= tick) {
                    *at += 1;
                }
                let state = at.checked_sub(1).and_then(|before| states.get(before)).and_then(|(_, state)| *state);
                all = all.zip(state).map(|(all, state)| {
                    let (value, unknown) = (all.value() | state.value(), all.unknown() | state.unknown());
                    Levels::new(value, unknown)
                });
            }
            joined.push((tick, all));
        }
        Ok(joined)
    }

    /// `states` as the steps a decoder is fed.
    fn work_of(&mut self, states: &[State], (from, to): (i64, i64)) -> Vec<WorkOwned> {
        let mut steps = Steps {
            present: self.present,
            sampled: self.reads.iter().filter_map(|reads| reads.sampled()).max(),
            changes: Vec::new(),
            work: Vec::new(),
        };
        if self.last.is_none() && self.gap.is_none() {
            // the run begins; the state of its first tick states the levels
            self.gap = Some(from);
        }
        for (at, state) in states {
            match (self.last, *state) {
                (Some(last), Some(levels)) if last != levels => steps.change(*at, levels),
                (Some(_), None) => {
                    steps.step(LineStep::Held { to: *at }, *at);
                    self.gap = Some(*at);
                }
                (None, Some(levels)) => {
                    if let Some(gap) = self.gap.take().filter(|gap| gap < at) {
                        steps.step(LineStep::Gap { from: gap, to: *at }, *at);
                        self.breaks.push(Break { from: gap, to: Some(*at) });
                    }
                    let (value, other) = (levels.value(), levels.unknown());
                    steps.step(LineStep::Level { at: *at, value, other }, *at);
                }
                _ => {}
            }
            self.last = *state;
        }
        if self.last.is_some() {
            steps.step(LineStep::Held { to }, to);
        }
        steps.flush();
        steps.work
    }

    /// The gaps read since the last call.
    pub(crate) fn take_breaks(&mut self) -> Vec<Break> {
        core::mem::take(&mut self.breaks)
    }

    /// The time up to which it is read; `i64::MIN` before the first.
    pub(crate) fn taken(&self) -> Nanos<i64> {
        Nanos::new(self.next.unwrap_or(i64::MIN))
    }

    /// Whether everything its lanes held at the last look was taken.
    pub(crate) fn is_empty(&self) -> bool {
        let end = self.reads.iter().map(|reads| reads.end()).min();
        self.queue.is_empty() && self.next.is_none_or(|next| end.is_none_or(|end| next >= end))
    }

    /// How far it is read, in samples, and in ticks of a bank.
    pub(crate) fn progress(&self) -> Progress {
        let to = self.next.unwrap_or(i64::MIN);
        let (mut read, mut held) = (Count::new(0_u64), Count::new(0_u64));
        for reads in &self.reads {
            let (before, all) = reads.held(to);
            read = read.saturating_add(before);
            held = held.saturating_add(all);
        }
        // what a lane holds before all have begun, or after one ended, is passed over: no joined level lies there
        Progress { read: if self.is_empty() { held } else { read }, held }
    }
}

/// Steps in the making.
struct Steps {
    present: u64,
    sampled: Option<u64>,
    changes: Vec<(i64, Levels)>,
    work: Vec<WorkOwned>,
}

impl Steps {
    fn change(&mut self, at: i64, levels: Levels) {
        self.changes.push((at, levels));
        if self.changes.len() >= CHANGES_MAX {
            self.flush();
        }
    }

    /// Puts the changes before `step`, then it.
    fn step(&mut self, step: LineStep<'_>, at: i64) {
        self.flush();
        self.put(&[], Some(step), (at, at));
    }

    fn flush(&mut self) {
        let changes = core::mem::take(&mut self.changes);
        if let (Some((first, _)), Some((last, _))) = (changes.first(), changes.last()) {
            self.put(&changes, None, (*first, *last));
        }
    }

    fn put(&mut self, changes: &[(i64, Levels)], step: Option<LineStep<'_>>, (start, end): (i64, i64)) {
        const BASE: TimeBase = TimeBase { zero: Nanos::new(0), num: 1, den: 1 };
        let item = encode((BASE, self.present, self.sampled), changes, step);
        self.work.push(WorkOwned::Item {
            port: 0,
            start: Nanos::new(start),
            end: Nanos::new(end),
            item: MaxLen::new(item).expect("a batch of lines is shorter than an item may be"),
        });
    }
}

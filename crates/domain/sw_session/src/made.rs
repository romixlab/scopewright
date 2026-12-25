//! Tracks a caller makes and fills (SCR-1): a run of its own per call, its items told by the caller in order of time.
//! The run is listed on its tape by an entry of the caller, so an undo takes it back: [Tapes::resync] then sets the
//! run aside, closed and hidden, and a redo takes it out again.

use crate::tape_error::{AddedFull, TapeError};
use core::num::NonZeroU16;
use sw_api_types::{ActorId, EntryRef, RunId, SessionTime, TapeRun, TrackId};
use sw_capture::eventfull_store::{EventsWriter, SeriesWriter, StoreError};
use sw_capture::{Capture, CaptureError, Captures, EventsTrack, PacedTrack, Tick, TrackHints, TrackShape};
use sw_items::script::SCRIPT_ITEM_PATH;
use sw_items::{ITEMS_VERSION, WIRE};
use ww_si::exact_units::{Ratio64, Rounding};
use ww_si::units::{Byte, Item, Sample};
use ww_si::{Count, Magnitude, Nanos};
use ww_tape::Element;

/// Bytes an item takes beside its payload, at most: its start, its end and its length.
pub(crate) const ITEM_HEAD_BYTES: u64 = 24;
/// The dimension that tells the tracks of one call apart: their place in it.
const INDEX_DIMENSION: &str = "index";
/// The dimension that tells how the items of a track lie in time, for a project opened again.
const KIND_DIMENSION: &str = "kind";
/// The dimension that tells the tracks of two calls apart: the nonce of their run.
const MADE_DIMENSION: &str = "made";

/// The shapes of made tracks, by the name their definition keeps. An app before 0.37 kept a series of events too, told
/// from one of samples by its definition.
const KINDS: [(&str, TrackShape); 4] = [
    ("points", TrackShape::Points),
    ("spans", TrackShape::Spans),
    ("series", TrackShape::Series),
    ("state", TrackShape::State),
];

/// The shape of a made track by the dimensions its run defines it with, of which `dimension` tells the value by name;
/// `None` for a track no caller made. It holds after the run closed and the project was opened again.
pub fn made_shape<'d>(dimension: impl Fn(&str) -> Option<&'d str>) -> Option<TrackShape> {
    dimension(MADE_DIMENSION)?;
    let kind = dimension(KIND_DIMENSION)?;
    KINDS.iter().find(|(name, _)| *name == kind).map(|(_, shape)| *shape)
}

/// Where the items of closed run `run` of `captures` end, for one of tracks a caller made: on the run's own clock.
/// The outer `None` for a run of other tracks, or one that does not read; the inner for one without items.
pub(crate) fn stored_reach(captures: &Captures, run: RunId) -> Option<Option<Tick>> {
    let described = captures.store().described(run).ok()?;
    let mut tracks = described.tracks.values();
    let is_made = tracks.any(|def| def.dimensions.iter().any(|dimension| dimension.name == MADE_DIMENSION));
    if !is_made {
        return None;
    }
    let ends = captures.store().read_run(run).ok()?.ends().ok()?;
    Some(ends.values().max().copied())
}

/// The name a definition keeps for `shape`.
fn kind_name(shape: TrackShape) -> &'static str {
    match shape {
        TrackShape::Points => "points",
        TrackShape::Spans => "spans",
        TrackShape::Series => "series",
        TrackShape::State => "state",
    }
}

/// Items could not be appended to a track, or its run not finished.
#[derive(Debug)]
pub enum MadeError {
    /// No caller made the track, or its run ended.
    NotMade,
    /// Another actor made the track.
    NotOwner,
    /// What the call gives does not go on the track.
    Unfit(Unfit),
    /// Scripts and agents added what they may to the session.
    Full(AddedFull),
    /// The store refused an item.
    Store {
        /// How many items of the call it took before.
        kept: usize,
        /// Why it refused the next one.
        error: StoreError,
    },
    /// The run did not close.
    Tape(TapeError),
}

impl From<Unfit> for MadeError {
    fn from(unfit: Unfit) -> Self {
        Self::Unfit(unfit)
    }
}

impl core::fmt::Display for MadeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NotMade => f.write_str("no caller made the track, or its run ended"),
            Self::NotOwner => f.write_str("another actor made the track"),
            Self::Unfit(unfit) => write!(f, "{unfit}"),
            Self::Full(full) => write!(f, "{full}"),
            Self::Store { kept, .. } => write!(f, "the store refused an item; the {kept} of the call before it are kept"),
            Self::Tape(_) => f.write_str("the run did not close"),
        }
    }
}

impl core::error::Error for MadeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Store { error, .. } => Some(error),
            Self::Tape(error) => Some(error),
            // the text of what is wrapped here is this error's already
            Self::Unfit(_) | Self::Full(_) | Self::NotMade | Self::NotOwner => None,
        }
    }
}

/// Why items or samples do not go on a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    /// The track holds samples, not items.
    IsSeries,
    /// The track holds items, not samples.
    NotSeries,
    /// Numbers that are no whole count of samples of this many channels.
    PartOfSample(NonZeroU16),
    /// Samples go on past the end of the session's clock.
    PastClock,
    /// An item starts before the one it follows.
    OutOfOrder,
    /// An item has an end on a track that holds no spans.
    NoSpans,
    /// An item ends before it starts.
    Backward,
}

impl core::fmt::Display for Unfit {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::IsSeries => f.write_str("the track holds samples: append_samples fills it"),
            Self::NotSeries => f.write_str("the track holds items, not samples: append fills it"),
            Self::PartOfSample(channels) => {
                write!(f, "a sample holds {channels} numbers, one a channel: the last is not whole")
            }
            Self::PastClock => f.write_str("the samples go on past the end of the session's clock"),
            Self::OutOfOrder => f.write_str("an item starts before the one it follows"),
            Self::NoSpans => f.write_str("only an item on a track of spans has an end"),
            Self::Backward => f.write_str("an item ends before it starts"),
        }
    }
}

impl core::error::Error for Unfit {}

/// A track to make.
#[derive(Clone, Debug)]
pub struct NewMade {
    /// Its name.
    pub name: String,
    /// What it holds.
    pub kind: NewKind,
    /// The unit of its values as text; empty for texts and plain numbers.
    pub unit: String,
}

/// What a track to make holds.
#[derive(Clone, Debug)]
pub enum NewKind {
    /// Items at instants.
    Points,
    /// Items with a start and an end.
    Spans,
    /// Values that hold until the next one.
    State,
    /// Samples at a fixed pace.
    Series(Box<NewSeries>),
}

impl NewKind {
    /// How its items lie in time.
    pub fn shape(&self) -> TrackShape {
        match self {
            Self::Points => TrackShape::Points,
            Self::Spans => TrackShape::Spans,
            Self::State => TrackShape::State,
            Self::Series(_) => TrackShape::Series,
        }
    }
}

/// The samples of a series to make.
#[derive(Clone, Debug)]
pub struct NewSeries {
    /// When the first is taken.
    pub start: SessionTime,
    /// The nanoseconds from one to the next, exact.
    pub period: Ratio64,
    /// The numbers of each.
    pub channels: NonZeroU16,
    /// What a number is worth in [Self::unit].
    pub scale: Magnitude,
    /// The unit's name in `ww_si`, without a prefix: `Volt`; `None` for plain numbers.
    pub unit: Option<String>,
}

/// An item to append: when it lies, and the bytes of its `sw_items::script::ScriptItem`.
#[derive(Clone, Debug)]
pub struct MadePayload {
    /// When it starts.
    pub start: SessionTime,
    /// When it ends, on a track of spans.
    pub end: Option<SessionTime>,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

impl MadePayload {
    /// The most bytes `items` take in a store.
    pub fn size(items: &[Self]) -> Count<Byte, u64> {
        let sizes = items.iter().map(|item| (item.bytes.len() as u64).saturating_add(ITEM_HEAD_BYTES));
        Count::new(sizes.fold(0, u64::saturating_add))
    }
}

/// Samples to append to a series.
#[derive(Clone, Copy, Debug)]
pub struct MadeSamples<'s> {
    /// Their numbers in the track's unit, all of one sample before those of the next.
    pub values: &'s [f64],
    /// When the first of them is taken; `None` where they go on from the last one.
    pub at: Option<SessionTime>,
}

impl MadeSamples<'_> {
    /// The most bytes they take in a store.
    pub fn size(&self) -> Count<Byte, u64> {
        Count::new((size_of_val(self.values) as u64).saturating_add(ITEM_HEAD_BYTES))
    }
}

/// The run of the tracks one call made, and the entry that lists it.
#[derive(Clone, Debug)]
pub struct MadeRun {
    /// The tape and the run.
    pub at: TapeRun,
    /// The tracks, in the order asked for.
    pub tracks: Vec<TrackId>,
    /// The entry of the project track, which an undo takes back.
    pub entry: EntryRef,
}

/// A track a caller made.
pub struct MadeTrack {
    track: TrackId,
    name: String,
    shape: TrackShape,
    unit: String,
    /// When its last item starts.
    last: Option<SessionTime>,
    /// From the start of its first item to the latest end of any.
    span: Option<(SessionTime, SessionTime)>,
    items: Count<Item, u64>,
    /// Where the next sample of a series lies.
    pace: Option<Pace>,
    /// Its writer; none once the run is closed.
    writer: Option<Writer>,
}

/// What writes a made track.
enum Writer {
    Events(EventsWriter),
    Series(SeriesWriter),
}

impl Writer {
    /// Seals its open chunk.
    fn seal(&mut self) -> Result<(), StoreError> {
        match self {
            Self::Events(events) => events.seal(),
            Self::Series(series) => series.seal(),
        }
    }
}

/// The samples of a series since its start or its last gap.
#[derive(Clone, Copy, Debug)]
struct Pace {
    /// When the first of them is taken.
    start: SessionTime,
    /// How many are written.
    count: Count<Sample, u64>,
    period: Ratio64,
    channels: NonZeroU16,
}

impl Pace {
    /// When the sample after `nth` from the start is taken; `None` past the end of the clock.
    fn time_of(&self, nth: Count<Sample, u64>) -> Option<SessionTime> {
        let after = self.period.apply_rounded(i64::try_from(nth.get()).ok()?, Rounding::Floor)?;
        Some(SessionTime::new(Nanos::new(self.start.raw().checked_add(after)?)))
    }

    /// It with `more` samples; the first of them at `at` where that is not where they go on by themselves.
    fn go_on(self, at: Option<SessionTime>, more: Count<Sample, u64>) -> Result<Self, MadeError> {
        let next = self.time_of(self.count).ok_or(Unfit::PastClock)?;
        let on = match at {
            Some(at) if at < next && self.count > Count::new(0) => return Err(Unfit::OutOfOrder.into()),
            Some(at) if at != next => Self { start: at, count: Count::new(0), ..self },
            _ => self,
        };
        let count = on.count.checked_add(more).ok_or(Unfit::PastClock)?;
        on.time_of(count).ok_or(Unfit::PastClock)?;
        Ok(Self { count, ..on })
    }
}

impl core::fmt::Debug for MadeTrack {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("MadeTrack")
            .field("track", &self.track)
            .field("name", &self.name)
            .field("shape", &self.shape)
            .field("unit", &self.unit)
            .field("items", &self.items)
            .finish_non_exhaustive()
    }
}

impl MadeTrack {
    /// Its id in its run.
    pub fn id(&self) -> TrackId {
        self.track
    }

    /// Its name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// How its items lie in time.
    pub fn shape(&self) -> TrackShape {
        self.shape
    }

    /// The unit of its values as text.
    pub fn unit(&self) -> &str {
        &self.unit
    }

    /// Whether every item of `items` fits after the last one.
    pub(crate) fn check(&self, items: &[MadePayload]) -> Result<(), MadeError> {
        if self.pace.is_some() {
            return Err(Unfit::IsSeries.into());
        }
        let mut last = self.last;
        for item in items {
            if last.is_some_and(|last| item.start.raw() < last.raw()) {
                return Err(Unfit::OutOfOrder.into());
            }
            if let Some(end) = item.end {
                if self.shape != TrackShape::Spans {
                    return Err(Unfit::NoSpans.into());
                }
                if end.raw() < item.start.raw() {
                    return Err(Unfit::Backward.into());
                }
            }
            last = Some(item.start);
        }
        Ok(())
    }

    /// Writes `items`, which [Self::check] took: those before it when the store refuses one. How many the track holds
    /// then.
    pub(crate) fn append(&mut self, items: &[MadePayload]) -> Result<Count<Item, u64>, MadeError> {
        let Some(Writer::Events(writer)) = self.writer.as_mut() else {
            return Err(MadeError::NotMade);
        };
        for (kept, item) in items.iter().enumerate() {
            let end = item.end.unwrap_or(item.start);
            let pushed = writer.push(Tick(item.start.raw()), Tick(end.raw()), 0, &item.bytes);
            pushed.map_err(|error| MadeError::Store { kept, error })?;
            self.last = Some(item.start);
            let (first, reached) = self.span.unwrap_or((item.start, end));
            self.span = Some((first, reached.max(end)));
            self.items = self.items.saturating_add(Count::new(1));
        }
        Ok(self.items)
    }

    /// Whether `samples` go on after the last one.
    pub(crate) fn check_samples(&self, samples: &MadeSamples<'_>) -> Result<(), MadeError> {
        self.paced(samples).map(|_| ())
    }

    /// Where the track stands once it holds `samples` too.
    fn paced(&self, samples: &MadeSamples<'_>) -> Result<Pace, MadeError> {
        let pace = self.pace.ok_or(Unfit::NotSeries)?;
        let channels = usize::from(pace.channels.get());
        if !samples.values.len().is_multiple_of(channels) {
            return Err(Unfit::PartOfSample(pace.channels).into());
        }
        let more = samples.values.len() / channels;
        if more == 0 {
            Ok(pace)
        } else {
            pace.go_on(samples.at, Count::new(more as u64))
        }
    }

    /// Writes `samples`, which [Self::check_samples] took: all or none. How many the track holds then.
    pub(crate) fn append_samples(&mut self, samples: &MadeSamples<'_>) -> Result<Count<Item, u64>, MadeError> {
        let (before, pace) = (self.pace, self.paced(samples)?);
        let Some(Writer::Series(writer)) = self.writer.as_mut() else {
            return Err(MadeError::NotMade);
        };
        if samples.values.is_empty() {
            return Ok(self.items);
        }
        let refused = |error| MadeError::Store { kept: 0, error };
        if before.is_some_and(|before| before.start != pace.start) {
            writer.gap(Tick(pace.start.raw())).map_err(refused)?;
        }
        writer.push_samples(samples.values).map_err(refused)?;
        self.pace = Some(pace);
        let (first, _) = self.span.unwrap_or((pace.start, pace.start));
        // the last sample holds for a period
        self.span = Some((first, pace.time_of(pace.count).ok_or(Unfit::PastClock)?));
        let more = samples.values.len() / usize::from(pace.channels.get());
        self.items = self.items.saturating_add(Count::new(more as u64));
        Ok(self.items)
    }
}

/// The tracks of one call, on a run of their own.
#[derive(Debug)]
pub struct MadeTracks {
    /// The actor that made them, the only one that fills them.
    pub(crate) owner: ActorId,
    pub(crate) tracks: Vec<MadeTrack>,
}

impl MadeTracks {
    /// Adds `tracks` of `owner` to the run `capture` writes.
    pub(crate) fn add(capture: &mut Capture, owner: ActorId, tracks: &[NewMade]) -> Result<Self, CaptureError> {
        let nonce = format!("{:016x}", capture.id().nonce);
        let mut made = Vec::with_capacity(tracks.len());
        for (index, new) in tracks.iter().enumerate() {
            let index = index.to_string();
            let dimensions = [
                (INDEX_DIMENSION, index.as_str()),
                (KIND_DIMENSION, kind_name(new.kind.shape())),
                (MADE_DIMENSION, nonce.as_str()),
            ];
            let (track, writer) = match &new.kind {
                NewKind::Series(series) => {
                    let shape = PacedTrack {
                        label: &new.name,
                        dimensions: &dimensions,
                        channels: series.channels,
                        element: Element::F64,
                        period: series.period,
                        scale: series.scale,
                        unit: series.unit.as_deref(),
                    };
                    let (track, writer) = capture.add_paced(&shape, Tick(series.start.raw()), TrackHints::default())?;
                    (track, Writer::Series(writer))
                }
                NewKind::Points | NewKind::Spans | NewKind::State => {
                    let shape = EventsTrack {
                        label: &new.name,
                        dimensions: &dimensions,
                        item_crate: ITEMS_VERSION,
                        item_path: SCRIPT_ITEM_PATH,
                        item_wire: WIRE,
                        spans: matches!(new.kind, NewKind::Spans),
                    };
                    let (track, writer) = capture.add_events(&shape, TrackHints::default())?;
                    (track, Writer::Events(writer))
                }
            };
            let pace = match &new.kind {
                NewKind::Series(series) => Some(Pace {
                    start: series.start,
                    count: Count::new(0),
                    period: series.period,
                    channels: series.channels,
                }),
                _ => None,
            };
            made.push(MadeTrack {
                track,
                name: new.name.clone(),
                shape: new.kind.shape(),
                unit: new.unit.clone(),
                last: None,
                span: None,
                items: Count::new(0),
                pace,
                writer: Some(writer),
            });
        }
        Ok(Self { owner, tracks: made })
    }

    /// The tracks, in the order they were asked for.
    pub fn tracks(&self) -> &[MadeTrack] {
        &self.tracks
    }

    /// Lets go of the tracks' writers, so that the run can close; the tracks stay listed.
    pub(crate) fn close(&mut self) {
        for track in &mut self.tracks {
            track.writer = None;
        }
    }

    /// Seals each track's open chunk, so that its items are in the store's files while the run goes on.
    pub(crate) fn seal(&mut self) -> Result<(), StoreError> {
        self.tracks.iter_mut().filter_map(|track| track.writer.as_mut()).try_for_each(Writer::seal)
    }

    /// From the first item of any track to the latest end of one; `None` while none holds an item.
    pub(crate) fn span(&self) -> Option<(SessionTime, SessionTime)> {
        let spans = self.tracks.iter().filter_map(|track| track.span);
        spans.reduce(|(s0, e0), (s1, e1)| (s0.min(s1), e0.max(e1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_reads_back_from_the_dimensions_of_its_track() {
        for shape in [TrackShape::Points, TrackShape::Spans, TrackShape::Series, TrackShape::State] {
            let told = |name: &str| match name {
                MADE_DIMENSION => Some("00"),
                KIND_DIMENSION => Some(kind_name(shape)),
                _ => None,
            };
            assert_eq!(made_shape(told), Some(shape), "{shape:?}");
        }
        let other = |name: &str| (name == KIND_DIMENSION).then_some("series");
        assert_eq!(made_shape(other), None, "a track no caller made");
    }
}

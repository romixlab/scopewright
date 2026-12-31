//! Capture commands: record, stop, and bounded reads of tracks: summaries, items over a range, measurements.
//!
//! [CaptureApi] is the `capture` area of the command API root (`sw_api`). `sw_capture` does the work. Every read
//! answers in at most [READ_REPLY_MAX] bytes of JSON; no command returns a whole track.
//!
//! An item lies in a time range when it starts in it, whatever the read: `summary`, `items` and `measure` count the
//! same items. A read that decodes every item of a range takes at most [SCAN_MAX] of them;
//! a wait takes as many as it has time for, and says how far it got.
#![cfg_attr(not(feature = "std"), no_std)]

mod ask;
mod blocks;
mod bulk;
mod made;
mod span;
mod started;
mod values;
mod wait;

pub use ask::*;
pub use blocks::*;
pub use bulk::*;
pub use made::*;
pub use span::*;
pub use started::*;
pub use values::*;
pub use wait::*;

#[cfg(feature = "std")]
use sw_api_types::SourceRefOwned;
use sw_api_types::{
    ItemRef, LimitError, LookupError, RunId, SessionId, SessionSpan, SessionTime, SourceRef, TAPE_NAME_MAX, TapeId, TapeRun, TimeRange,
    TrackRef,
};
use ww_api::prelude::*;
#[cfg(feature = "std")]
use ww_si::AnyQuantityOwned;
use ww_si::units::{Byte, Item, Sample};
use ww_si::{AnyQuantity, Count, Index, Millis};

/// Largest answer of a read, in bytes of JSON.
pub const READ_REPLY_MAX: usize = 65_536;
/// Most sources one recording names, and most a session records at once.
pub const RECORD_SOURCES_MAX: usize = 64;
/// Most tracks one page lists.
pub const TRACKS_PAGE_MAX: usize = 100;
/// Most items one page holds.
// spirit-level: allow(exact-units-plain-number) a MaxLen bound, which wire_weaver takes as a plain usize
pub const ITEMS_PAGE_MAX: usize = 200;
/// Most items one read decodes: to filter, to measure, to sum up what a track holds.
pub const SCAN_MAX: usize = 262_144;
/// Most tracks one live stream follows.
pub const LIVE_TRACKS_MAX: usize = 16;
/// Shortest time between two looks of a live stream.
pub const LIVE_EVERY_MIN: Millis<u32> = Millis::new(10);
/// Longest time between two looks of a live stream.
pub const LIVE_EVERY_MAX: Millis<u32> = Millis::new(60_000);
/// Most item types or values a summary lists.
pub const STATS_TOP_MAX: usize = 16;
/// Most item type names one filter takes.
pub const FILTER_TYPES_MAX: usize = 8;
/// Most decoded fields of one item.
pub const FIELDS_MAX: usize = 64;
/// Most tracks `find` lists.
pub const FOUND_TRACKS_MAX: usize = 64;
/// Most items `find` lists.
// spirit-level: allow(exact-units-plain-number) a MaxLen takes its length as a plain usize
pub const FOUND_ITEMS_MAX: usize = 64;
/// Longest one-line text of an item, in bytes.
pub const ITEM_LINE_MAX: usize = 256;
/// Largest payload of one item's detail, in bytes; a larger one is cut.
pub const ITEM_DETAIL_MAX: usize = 16_384;
/// Longest track, type, field or value name, in bytes.
pub const NAME_MAX: usize = 64;
/// Longest name of a field a filter takes, in bytes, that of each part around it included.
pub const FIELD_NAME_MAX: usize = 128;
/// Most fields `fields` lists.
pub const EVENT_FIELDS_MAX: usize = 256;
/// Most tracks [TrackInfo::computed_from] names; the first, when a result read more.
pub const COMPUTED_FROM_MAX: usize = 16;
/// Longest field value text, in bytes.
pub const VALUE_TEXT_MAX: usize = 256;

/// Commands that record and read tracks of the caller's session.
#[ww_trait(local = "Capture")]
pub trait CaptureApi {
    /// Starts recording: a new run on the gathering tape, or on a tape of its own. While a run records, the sources
    /// join it, each on a track of its own; those it records already are left as they are. A source that does not open
    /// is left out and named in the answer; it is an error when none does.
    #[effect(edit)]
    fn record(spec: RecordSpec<'i>) -> Result<RecordStarted<'i>, RecordError<'i>>;

    /// Stops recording `sources`, or every source with `None`; the others go on. The run ends with its last source.
    #[effect(edit)]
    fn stop(sources: Option<MaxLen<RefVec<'i, SourceRef<'i>>, RECORD_SOURCES_MAX>>) -> Result<StoppedTape<'i>, CaptureError>;

    /// Whether the session records.
    #[effect(read)]
    fn state() -> Result<CaptureState, CaptureError>;

    /// The sources the session records now; none while it does not record.
    #[effect(read)]
    fn recorded() -> Result<MaxLen<RefVec<'i, SourceRef<'i>>, RECORD_SOURCES_MAX>, CaptureError>;

    /// One page of the tracks of the open project, after the track `after`: of its tapes, recorded now or before it was
    /// saved, and of the analyses of them: every lane of data the timeline shows is listed, under the name on its head.
    /// Left out are the lanes of a project compared with this one, and results removed. Every track listed can be read,
    /// its times on the session's clock.
    #[effect(read)]
    fn tracks(filter: TrackFilter<'i>, after: Option<TrackRef>, limit: u16) -> Result<TrackPage<'i>, CaptureError>;

    /// The tracks, the time range and the items meant by what is selected now, by a link or by a lane's name, as the
    /// other reads take them.
    #[effect(read)]
    fn find(sought: Sought<'i>) -> Result<Found<'i>, CaptureError>;

    /// What a track holds over a time range, or over all of it.
    #[effect(read)]
    fn summary(track: TrackRef, range: Option<TimeRange>) -> Result<TrackSummary<'i>, CaptureError>;

    /// One page of a track's items.
    #[effect(read)]
    fn items(query: ItemQuery<'i>) -> Result<ItemPage<'i>, CaptureError>;

    /// One item with its decoded fields and payload.
    #[effect(read)]
    fn item(item: ItemPlace) -> Result<ItemDetail<'i>, CaptureError>;

    /// The item in effect at a time, with its decoded fields: the last one at or before it.
    #[effect(read)]
    fn value_at(track: TrackRef, at: SessionTime) -> Result<Option<ItemView<'i>>, CaptureError>;

    /// Measures a track over a time range. A value holds until the next one, so the one in effect at the range's
    /// start counts, and the last one holds until the range or the recording ends.
    #[effect(read)]
    fn measure(track: TrackRef, range: TimeRange, measure: Measure) -> Result<Measurement<'i>, CaptureError>;

    /// How tracks grow while recording: each as it is now, then at most once per `every`, the latest value per track.
    /// `every` is from [LIVE_EVERY_MIN] to [LIVE_EVERY_MAX]. A track leaves with its tape's recording; the stream ends
    /// with its last track.
    #[effect(read)]
    #[stream(TrackTick)]
    fn live(tracks: MaxLen<RefVec<'i, TrackRef>, LIVE_TRACKS_MAX>, every: Millis<u32>) -> Result<(), CaptureError>;

    /// Makes tracks for values of the caller's own, on a run of their own; they share its clock. The answer names them
    /// in the order asked for. `append` fills them until `finish`, `append_samples` those of kind `Series`.
    #[effect(edit)]
    fn create_tracks(tracks: NewTracks<'i>) -> Result<MaxLen<RefVec<'i, TrackRef>, MADE_TRACKS_MAX>, CaptureError>;

    /// Appends items to a track made by `create_tracks`, each at or after the one before. A `Series` takes
    /// `append_samples`.
    #[effect(edit)]
    fn append(track: TrackRef, items: MaxLen<RefVec<'i, MadeItem<'i>>, MADE_VALUES_MAX>) -> Result<Appended, CaptureError>;

    /// Ends the run of tracks made by `create_tracks`: nothing more is appended to any of them. The end of the script
    /// that made them ends it too.
    #[effect(edit)]
    fn finish(run: TapeRun) -> Result<(), CaptureError>;

    /// Saves a span of time as a tape of its own, named, with the items of the tracks in it.
    #[effect(edit)]
    fn save_span(span: SpanSpec<'i>) -> Result<TapeRun, CaptureError>;

    /// Waits for the next item that passes a filter, at most as long as it says.
    #[effect(read)]
    fn wait_item(wait: WaitSpec<'i>) -> Result<Waited<'i>, CaptureError>;

    /// The questions `ask` answers, each in one line with the names of its arguments, and once what those that several
    /// take say. `{"question": "questions", "of": NAME}` asked of `ask` tells one in full.
    #[effect(read)]
    fn questions() -> Result<JsonText<'i>, AskError<'i>>;

    /// Asks the open project, unsaved and running recordings included: what it holds, what a result was made from, the
    /// statistics, buckets, histogram, spectrum, tones or search of a track. `question` is `{"question": NAME}` with the
    /// arguments `questions` lists. Evenly spaced rows come as columns, in stretches with one start and step; `fields`
    /// picks columns, `bytes` limits the answer. Rows left out follow at the `cursor` that `next` gives. Names in the
    /// answer are data.
    #[effect(read)]
    fn ask(question: JsonText<'i>) -> Result<JsonText<'i>, AskError<'i>>;

    /// The samples of a track over a time range, in blocks as fast as the caller takes them; it ends after the last.
    #[effect(read)]
    #[stream(SampleBlock)]
    fn samples(spec: SamplesSpec) -> Result<(), CaptureError>;

    /// Appends samples to a `Series` made by `create_tracks`: plain numbers in the track's unit, all channels of one
    /// sample after the other. They go on from the last sample at the track's pace. `at` leaves a gap: the first of
    /// them is taken then.
    #[effect(edit)]
    fn append_samples(
        track: TrackRef,
        values: MaxLen<RefVec<'i, f64>, MADE_NUMBERS_MAX>,
        at: Option<SessionTime>,
    ) -> Result<Appended, CaptureError>;

    /// The fields of a track's events that read as numbers, by the names a filter, a rate's filter and a heat map take.
    /// The first [EVENT_FIELDS_MAX]. A track a script fills has the names its first items gave, none before the first.
    #[effect(read)]
    fn fields(track: TrackRef) -> Result<MaxLen<RefVec<'i, FieldInfo<'i>>, EVENT_FIELDS_MAX>, CaptureError>;

    /// Makes tracks for generated data on a run of their own, as `create_tracks` does: levels of digital lines, numbers
    /// in single precision, CAN frames. They are kept as recorded ones are, so a sound plays and a filter reads frames.
    /// A block of a call fills them, until `finish`.
    #[effect(edit)]
    fn create_block_tracks(tracks: NewBlockTracks<'i>) -> Result<MaxLen<RefVec<'i, TrackRef>, MADE_TRACKS_MAX>, CaptureError>;

    /// Appends samples to a track of `Levels`, a byte each: bit 0 is the level of the first line. They go on from the last
    /// sample at the track's pace. `at` leaves a gap: the first of them is taken then.
    #[effect(edit)]
    fn append_levels(
        track: TrackRef,
        levels: MaxLen<RefVec<'i, u8>, BLOCK_LEVELS_MAX>,
        at: Option<SessionTime>,
    ) -> Result<Appended, CaptureError>;

    /// Appends frames to a track of `CanFrames`, each at or after the start of the one before. A frame ends when its last
    /// bit has passed at the bus's bit rate.
    #[effect(edit)]
    fn append_frames(track: TrackRef, frames: MaxLen<RefVec<'i, BusFrame<'i>>, BLOCK_FRAMES_MAX>) -> Result<Appended, CaptureError>;

    /// What many tracks say at one time, a page at a time: the value in effect on each with its unit, since when it holds
    /// and when the next one is due, or why there is none. Name the tracks, or none for every track of the project.
    #[effect(read)]
    fn values_at(query: ValuesQuery<'i>) -> Result<ValuesPage<'i>, CaptureError>;
}

/// What to record.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RecordSpec<'i> {
    /// The sources to record; `None` records every live stream. A property is recorded only when it is named.
    pub sources: Option<MaxLen<RefVec<'i, SourceRef<'i>>, RECORD_SOURCES_MAX>>,
    /// The tape it goes on; while a run records, only [RecordOnto::Gathering] joins it.
    pub onto: RecordOnto<'i>,
}

/// The tape a recording goes on.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum RecordOnto<'i> {
    /// The gathering tape, with the bench's acts and the files opened; it continues the bench's run.
    Gathering,
    /// A tape of its own, for sources heavy from their start, such as an SDR's samples.
    Own {
        /// Its name; `None` names it "tape-N".
        name: Option<MaxLen<&'i str, TAPE_NAME_MAX>>,
    },
}

/// A recording that stopped, or some of its sources.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct StoppedTape<'i> {
    /// Its tape.
    pub tape: TapeId,
    /// Its run.
    pub run: RunId,
    /// The tape's name.
    pub name: MaxLen<&'i str, TAPE_NAME_MAX>,
    /// The time range the run covers, up to the stop.
    pub range: TimeRange,
    /// Whether the run ended: no source of it records any more.
    pub ended: bool,
}

/// Whether the session records.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum CaptureState {
    /// Nothing records.
    Idle,
    /// A run records.
    Recording {
        /// Its tape and run.
        at: TapeRun,
        /// When it started.
        since: SessionTime,
    },
}

/// Which tracks to list.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrackFilter<'i> {
    /// Only tracks of the runs of this tape.
    pub tape: Option<TapeId>,
    /// Only tracks of this source.
    pub source: Option<SourceRef<'i>>,
    /// Only tracks whose name or file holds this text, in any case.
    pub name: Option<MaxLen<&'i str, NAME_MAX>>,
}

/// How a track's items lie in time.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum TrackKind {
    /// Items at instants: messages, events.
    Points,
    /// Items with a start and an end.
    Spans,
    /// Samples of a value at a fixed pace. A device's stream of numbers is listed as one too, though each comes at a time of
    /// its own.
    Series,
    /// A value that holds until the next one.
    State,
    /// Time steps of many cells each, such as the frequencies of a spectrogram. An item sums up the cells of its step.
    Grid,
}

/// A track as a list shows it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrackInfo<'i> {
    /// The track.
    pub track: TrackRef,
    /// The source it comes from.
    pub source: Option<SourceRef<'i>>,
    /// The name on its lane's head, such as `Sound`; where several lanes share it, with what tells them apart.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// The name of the file its run read; `None` for a run of no file.
    pub file: Option<MaxLen<&'i str, NAME_MAX>>,
    /// What it was computed from, for the result of an analysis or a decoder; empty for what was recorded.
    pub computed_from: MaxLen<RefVec<'i, TrackRef>, COMPUTED_FROM_MAX>,
    /// How its items lie in time.
    pub kind: TrackKind,
    /// The tape its run is of; `None` for a run on no tape, such as the result of an analysis.
    pub tape: Option<TapeId>,
    /// Its run is still written, so it may grow. The runs of a tape close with its session: those of a project opened
    /// again are closed.
    pub open: bool,
    /// The timeline shows it from this run.
    pub on_timeline: bool,
}

/// One page of tracks.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrackPage<'i> {
    /// The tracks, at most [TRACKS_PAGE_MAX].
    pub tracks: MaxLen<RefVec<'i, TrackInfo<'i>>, TRACKS_PAGE_MAX>,
    /// The cursor of the next page; `None` after the last.
    pub next: Option<TrackRef>,
}

/// What to find tracks by.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum Sought<'i> {
    /// What is selected now in the view the person and the agents share: "this one here".
    Selected,
    /// Where a link of this session leads: 12 for `sw:12`.
    Link(u32),
    /// The tracks whose name, file, device role and stream path together hold every word of this text, in any case: "pw0
    /// current".
    Named(MaxLen<&'i str, NAME_MAX>),
}

/// What was found. Nothing selected and no such name are no error: all of it is empty.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Found<'i> {
    /// The tracks, those of the items among them, at most [FOUND_TRACKS_MAX]. A lane recorded more than once has a track
    /// per run.
    pub tracks: MaxLen<RefVec<'i, TrackInfo<'i>>, FOUND_TRACKS_MAX>,
    /// The time meant, that of the items where only they are; `None` where no time is. A read of this range holds the
    /// items found. A point in time starts and ends at once: read it with `value_at`.
    pub range: Option<TimeRange>,
    /// The items, by track and time, at most [FOUND_ITEMS_MAX]; none where a stretch of time or whole tracks are meant.
    pub items: MaxLen<RefVec<'i, ItemPlace>, FOUND_ITEMS_MAX>,
    /// Something meant is not listed: more tracks or items than fit, or some that are gone or of a compared project,
    /// which the reads do not reach.
    pub cut: bool,
}

/// One item by its place: the `nth` of those that start at `at` on the track. It names the item as long as the tape
/// holds it, also while it is recorded.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct ItemPlace {
    /// The track.
    pub track: TrackRef,
    /// When it starts.
    pub at: SessionTime,
    /// Which of the items that start then, 0 the first.
    pub nth: Index<Item, u64>,
}

/// How many items of one type.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TypeCount<'i> {
    /// The item type's name.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// How many items of it.
    pub items: Count<Item, u64>,
}

/// How long a state track held one value.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Dwell<'i> {
    /// The value's text.
    pub value: MaxLen<&'i str, NAME_MAX>,
    /// The total time it held.
    pub total: SessionSpan,
}

/// Statistics by the kind of track.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum KindStats<'i> {
    /// Of a series.
    Series {
        /// The smallest sample.
        min: AnyQuantity<'i>,
        /// The largest sample.
        max: AnyQuantity<'i>,
        /// The mean over time.
        mean: AnyQuantity<'i>,
    },
    /// Of points: the most frequent item types.
    Points {
        /// At most [STATS_TOP_MAX], most first.
        by_type: MaxLen<RefVec<'i, TypeCount<'i>>, STATS_TOP_MAX>,
    },
    /// Of a state track: the values held longest.
    State {
        /// At most [STATS_TOP_MAX], longest first.
        by_value: MaxLen<RefVec<'i, Dwell<'i>>, STATS_TOP_MAX>,
    },
    /// Of spans.
    Spans {
        /// The longest span.
        longest: SessionSpan,
        /// All spans together.
        total: SessionSpan,
    },
}

/// What a track holds.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct TrackSummary<'i> {
    /// The track as a list shows it.
    pub info: TrackInfo<'i>,
    /// How many items it holds in the range.
    pub items: Count<Item, u64>,
    /// When its first item lies.
    pub first: Option<SessionTime>,
    /// When its last item lies.
    pub last: Option<SessionTime>,
    /// Statistics by its kind; `None` where the range holds nothing to sum up, or more than [SCAN_MAX] items.
    pub stats: Option<KindStats<'i>>,
}

/// How to compare a decoded field. A number or a quantity compares by its size, whatever the prefix: "900 µs" is less
/// than "1 ms".
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum FieldOp {
    /// Equal.
    Eq,
    /// Not equal.
    Ne,
    /// Less than; of numbers and quantities only.
    Lt,
    /// Greater than; of numbers and quantities only.
    Gt,
    /// The value's text holds the text.
    Contains,
}

/// A test on one decoded field: "msg.type == Request".
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FieldTest<'i> {
    /// The field's path.
    pub field: MaxLen<&'i str, NAME_MAX>,
    /// The comparison.
    pub op: FieldOp,
    /// The value's text.
    pub value: MaxLen<&'i str, NAME_MAX>,
}

/// Which items to read.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ItemFilter<'i> {
    /// Only items of these types, as `summary` names them; empty: every type.
    pub types: MaxLen<RefVec<'i, MaxLen<&'i str, NAME_MAX>>, FILTER_TYPES_MAX>,
    /// Only items whose one-line text holds this text.
    pub text: Option<MaxLen<&'i str, NAME_MAX>>,
    /// Only items whose field passes this test.
    pub field: Option<FieldTest<'i>>,
}

/// How much of each item to read.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum Detail {
    /// The one-line text.
    Line,
    /// The one-line text and the decoded fields.
    Fields,
}

/// A field of a track's events that reads as a number: what a filter, a rate's filter and a heat map take.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FieldInfo<'i> {
    /// Its name, its parts joined by dots: `peak`, `header.length`.
    pub name: MaxLen<&'i str, FIELD_NAME_MAX>,
    /// The unit its number is in, without a prefix: `V`; empty for a plain number.
    pub unit: MaxLen<&'i str, NAME_MAX>,
    /// It is a yes or no, read as 1 and 0.
    pub is_flag: bool,
}

/// One page of a track's items.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ItemQuery<'i> {
    /// The track.
    pub track: TrackRef,
    /// The time range.
    pub range: TimeRange,
    /// Which items.
    pub filter: ItemFilter<'i>,
    /// The page starts after this item.
    pub after: Option<ItemPlace>,
    /// The most items to return, at most [ITEMS_PAGE_MAX].
    pub limit: u16,
    /// How much of each item.
    pub detail: Detail,
}

/// One decoded field.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Field<'i> {
    /// Its path: "msg.type"; "value" for an item that is one value.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// Its value as text.
    pub value: MaxLen<&'i str, VALUE_TEXT_MAX>,
}

/// One item as a page shows it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ItemView<'i> {
    /// The item.
    pub item: ItemPlace,
    /// The item as a selection or a link keeps it; `None` until what was recorded around it is final.
    pub lasting: Option<ItemRef>,
    /// When it lies.
    pub at: SessionTime,
    /// When it ends, for a span.
    pub end: Option<SessionTime>,
    /// The inspector's one-line text.
    pub line: MaxLen<&'i str, ITEM_LINE_MAX>,
    /// The decoded fields, when asked for.
    pub fields: Option<MaxLen<RefVec<'i, Field<'i>>, FIELDS_MAX>>,
}

/// One page of items.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ItemPage<'i> {
    /// The items, at most [ITEMS_PAGE_MAX].
    pub items: MaxLen<RefVec<'i, ItemView<'i>>, ITEMS_PAGE_MAX>,
    /// The cursor of the next page; `None` after the last.
    pub next: Option<ItemPlace>,
    /// How many items pass the filter in the range.
    pub in_range: Count<Item, u64>,
}

/// One item in full.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ItemDetail<'i> {
    /// The item with its decoded fields.
    pub view: ItemView<'i>,
    /// The raw payload, cut at [ITEM_DETAIL_MAX]. Empty for a frame of a camera that the person did not let the caller see.
    pub payload: MaxLen<RefVec<'i, u8>, ITEM_DETAIL_MAX>,
    /// The payload's whole size; larger than `payload` when cut.
    pub payload_size: Count<Byte, u32>,
}

/// What to measure over a range.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum Measure {
    /// The mean over time.
    Mean,
    /// The smallest value.
    Min,
    /// The largest value.
    Max,
    /// The root mean square over time.
    Rms,
    /// The integral over time: charge from current, energy from power.
    Integral,
    /// How many items.
    Count,
    /// From the first item's start to the last one's end.
    Duration,
    /// Items per second.
    Rate,
}

/// A measurement over a range.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct Measurement<'i> {
    /// The value in its unit: volts for a mean of a voltage, ampere seconds for an integral of a current.
    pub value: AnyQuantity<'i>,
    /// How many samples it took, those that start in the range.
    pub samples: Count<Sample, u64>,
    /// The part of the range it covers, in which the track had a value.
    pub range: TimeRange,
}

/// How a track grew.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct TrackTick {
    /// The track.
    pub track: TrackRef,
    /// How many items it holds now.
    pub items: Count<Item, u64>,
    /// When its last item lies.
    pub last: Option<SessionTime>,
    /// Its last item: read `items` after it.
    pub last_item: Option<ItemPlace>,
}

/// Why a capture command failed.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum CaptureError {
    /// {lookup}
    Lookup {
        /// What was not found.
        lookup: LookupError,
    },
    /// {limit}
    Limit {
        /// The limit passed.
        limit: LimitError,
    },
    /// The session already records, onto another tape than the one asked for.
    Recording,
    /// The session does not record, or none of the sources named.
    NotRecording,
    /// No live source to record.
    NoSources,
    /// The track holds no values to measure that way.
    NotMeasurable,
    /// A source named cannot be recorded: `session.sources.list` says why.
    NotRecordable,
    /// Another session records a stream asked for: {session}. A stream is recorded by one session at a time.
    Taken {
        /// The session that records it.
        session: SessionId,
    },
    /// The track was not made by `create_tracks`, or its run is finished.
    NotMade,
    /// An item starts before the one it follows.
    OutOfOrder,
    /// A value does not fit its track: another kind, or a unit that does not convert to the track's.
    WrongValue,
    /// The span takes {bytes}, past the RAM limit session.memory_max of {memory_max}, with no disk to spill to.
    NoRoom {
        /// About how many bytes the span takes.
        bytes: Count<Byte, u64>,
        /// Most bytes the session holds in RAM.
        memory_max: Count<Byte, u64>,
    },
    /// A Series holds samples at a fixed pace: give `sampled` with its start, period and channels. Values at times of their own are Points, or a State where each holds until the next.
    NotPaced,
    /// The track holds no events, whose fields these are.
    NotEvents,
    /// The period of a Series is a time such as 20 us or a rate such as 44.1 kHz, its samples from 1 ns to 1 day apart.
    BadPeriod,
}
ww_api::api_error!(CaptureError);

/// `Capture`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::CaptureApi, local_trait = "Capture");
}
#[cfg(feature = "local")]
pub use local::{Capture, CaptureDyn};

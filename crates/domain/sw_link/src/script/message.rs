//! The messages of a script's process.

use super::value::{Flat, FlatOwned};
use crate::{BATCH_MAX, PARAMS_MAX, REASON_MAX, Step, StepOwned, Work, WorkOwned};
use eventfull_show_api::{ShownBatch, ShownBatchOwned, Summary as GroupSummary, SummaryOwned as GroupSummaryOwned};
use sw_api_types::PATH_MAX;
use sw_items::script::{ScriptItem, ScriptItemOwned};
use sw_script_api::{RunProgress, TextPlace};
use ww_api::prelude::*;
use ww_si::units::{Byte, Item, Sample, Step as Steps};
use ww_si::{Count, Nanos};

/// Longest text of a script, in bytes.
pub const TEXT_MAX: usize = 1_048_576;
/// Longest text of one print, in bytes; the process cuts a longer one.
pub const PRINT_MAX: usize = 1_048_576;
/// Longest reason of a fault or of a failed command, in bytes.
pub const WHY_MAX: usize = 4_096;
/// Most names of commands and areas.
pub const NAMES_MAX: usize = 131_072;
/// Most arguments of a call, and of a command that a script can call.
pub const ARGS_MAX: usize = 64;
/// Most crossings of one answer.
pub const EDGES_MAX: usize = 131_072;
/// Longest name of a made track, in bytes.
pub(crate) const TRACK_NAME_MAX: usize = 256;
/// Longest symbol of a unit, in bytes.
pub const UNIT_MAX: usize = 64;
/// Most points of a made track in one message; a longer track takes several.
pub const POINTS_MAX: usize = 65_536;
/// Most items of a made track in one message.
pub const MADE_MAX: usize = 1_024;

/// What the app says to the process of a script.
// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum ToScript<'i> {
    /// The script; the first message, answered with [FromScript::Ready] or [FromScript::Refused].
    Start {
        /// [VERSION](super::VERSION) of the app.
        contract: u32,
        /// The text.
        text: MaxLen<&'i str, TEXT_MAX>,
        /// What it may use.
        limits: ScriptLimits,
        /// What it runs as.
        purpose: Purpose<'i>,
    },
    /// The answer of the last [FromScript::Ask].
    Answer {
        /// Which.
        answer: Answer<'i>,
    },
    /// The script ends at its next step. Its `on_end` still runs: once that began, this does nothing.
    Stop,
    /// All ends at the next step, `on_end` too: its time is over.
    Over,
    /// The script waits at its next step, or goes on.
    Hold {
        /// Whether it waits.
        is_held: bool,
    },
    /// Feeds the decoder, answered with [FromScript::Stepped].
    Feed {
        /// What it is told.
        batch: MaxLen<RefVec<'i, Work<'i>>, BATCH_MAX>,
    },
    /// Nothing more comes for the decoder, answered with [FromScript::Stepped]; the process ends then.
    Finish,
    /// Asks the look how items are shown, answered with [LookSaid::Items].
    Show {
        /// A list of them, each as its script sees it.
        items: Flat<'i>,
    },
    /// Asks the look what it says of a group, answered with [LookSaid::Summary].
    Sum {
        /// A list of its first items.
        first: Flat<'i>,
        /// How many it has.
        count: Count<Item, u64>,
    },
}

/// What a script runs as.
// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum Purpose<'i> {
    /// A program: it calls commands and ends with [FromScript::Ended].
    Program {
        /// The commands there are.
        names: Names<'i>,
    },
    /// The settings an analysis names: [FromScript::Settings], then [FromScript::Ended].
    Settings,
    /// An analysis: it reads a series, makes tracks and ends with [FromScript::Ended].
    Analysis {
        /// The values of its settings.
        settings: Flat<'i>,
        /// The symbol of the unit of the series.
        unit: MaxLen<&'i str, UNIT_MAX>,
    },
    /// A decoder: it is made before [FromScript::Ready], then fed.
    Decoder {
        /// Its name.
        name: MaxLen<&'i str, TRACK_NAME_MAX>,
        /// Its serialized parameters.
        params: MaxLen<RefVec<'i, u8>, PARAMS_MAX>,
    },
    /// A look: it is made before [FromScript::Ready], then asked with [ToScript::Show] and [ToScript::Sum]. At an error it
    /// ends with [FromScript::Ended].
    Look,
}

/// The limits a script's process keeps by itself; the app keeps all others.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct ScriptLimits {
    /// Most steps between two commands or waits.
    pub steps_max: Count<Steps, u64>,
    /// Deepest call of a function in a function.
    pub calls_max: Count<Item, u32>,
    /// Longest text.
    pub text_max: Count<Byte, u32>,
    /// Longest list.
    pub list_max: Count<Item, u32>,
    /// Most entries of a map.
    pub map_max: Count<Item, u32>,
    /// Most variables at once.
    pub variables_max: Count<Item, u32>,
    /// Most functions in a text.
    pub functions_max: Count<Item, u32>,
    /// Deepest nesting of an expression.
    pub nesting_max: Count<Item, u32>,
    /// Most bytes the script takes of this PC's memory, beside what its process needs to run at all.
    pub memory_max: Count<Byte, u64>,
}

/// The commands a script can name.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct Names<'i> {
    /// Each command and each area.
    pub names: MaxLen<RefVec<'i, Name<'i>>, NAMES_MAX>,
}

/// One command, or an area with commands below it.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct Name<'i> {
    /// Its path, with `[*]` for each index.
    pub path: MaxLen<&'i str, PATH_MAX>,
    /// What it is.
    pub kind: NameKind,
    /// The names of its arguments, in order.
    pub args: MaxLen<RefVec<'i, &'i str>, ARGS_MAX>,
}

/// What a [Name] names.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum NameKind {
    /// A method.
    Method,
    /// A property.
    Property,
    /// A stream to read.
    Stream,
    /// A sink to write to.
    Sink,
    /// An array.
    Array,
    /// No command: other names lie below it.
    Area,
}

/// What the process of a script says to the app.
// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum FromScript<'i> {
    /// The process holds itself to its limits and the script runs, or its decoder is made.
    Ready,
    /// The script cannot start; the process ends then.
    Refused {
        /// Why.
        reason: MaxLen<&'i str, REASON_MAX>,
    },
    /// The script waits for an [ToScript::Answer].
    Ask {
        /// Where in the text it is; `None` when that did not change.
        at: Option<TextPlace>,
        /// Steps since the last message that counts them.
        steps: Count<Steps, u64>,
        /// What it asks.
        ask: Ask<'i>,
    },
    /// The script computes; said a few times a second.
    Steps {
        /// Steps since the last message that counts them.
        steps: Count<Steps, u64>,
    },
    /// It prints, a line or more.
    Print {
        /// What.
        text: MaxLen<&'i str, PRINT_MAX>,
    },
    /// It says how far it is.
    Progress {
        /// How far.
        progress: RunProgress,
    },
    /// It is done with a stream.
    Close {
        /// Which, by the number of [Answer::Opened].
        stream: u32,
    },
    /// The program ended or was stopped, and its `on_end` starts: the time of that counts from here.
    Ending,
    /// The settings an analysis names.
    Settings {
        /// Their values.
        settings: Flat<'i>,
    },
    /// An analysis made a track; what is on it follows.
    Track {
        /// Its name.
        name: MaxLen<&'i str, TRACK_NAME_MAX>,
        /// What it holds.
        holds: Holds<'i>,
    },
    /// The next points of the last [FromScript::Track].
    Points {
        /// In time order.
        points: MaxLen<RefVec<'i, Point>, POINTS_MAX>,
    },
    /// The next items of the last [FromScript::Track].
    Items {
        /// In time order.
        items: MaxLen<RefVec<'i, MadeItem<'i>>, MADE_MAX>,
    },
    /// What a decoder made of [ToScript::Feed] or [ToScript::Finish].
    Stepped {
        /// What it wrote and could not read.
        step: Step<'i>,
        /// How many items of the batch, its last ones, it did not take, as the step is full: the app feeds them again.
        left: Count<Item, u32>,
        /// What stopped it after that: it takes nothing more, and the process ends.
        fault: Option<BadScript<'i>>,
    },
    /// The script ended; nothing follows.
    Ended {
        /// What ended it; `None` when it ran to its end.
        fault: Option<BadScript<'i>>,
    },
    /// What a look answers.
    Look {
        /// It.
        said: LookSaid<'i>,
    },
    /// The next spreads of the points of the last [FromScript::Track].
    Spreads {
        /// In time order.
        spreads: MaxLen<RefVec<'i, SpreadPoint>, POINTS_MAX>,
    },
}

/// What a look answers. The app cleans it before it shows any of it.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum LookSaid<'i> {
    /// How the items of a [ToScript::Show] are shown, one answer for each.
    Items {
        /// The answers.
        shown: ShownBatch<'i>,
    },
    /// What the card of the group of a [ToScript::Sum] says.
    Summary {
        /// Its rows.
        summary: GroupSummary<'i>,
    },
}

/// What a script asks the app.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum Ask<'i> {
    /// To do a command, answered with [Answer::Value]. The app checks whether the script may.
    Call {
        /// The path, with its indices.
        path: MaxLen<&'i str, PATH_MAX>,
        /// What to do there.
        op: Op<'i>,
    },
    /// To open a stream, answered with [Answer::Opened].
    Open {
        /// The path, with its indices.
        path: MaxLen<&'i str, PATH_MAX>,
        /// The arguments.
        args: Arguments<'i>,
    },
    /// The next item of a stream, answered with [Answer::Item] or [Answer::Ended].
    Next {
        /// Which stream.
        stream: u32,
        /// How long to wait for one; `None` for as long as the stream is open.
        until: Option<Nanos<i64>>,
    },
    /// The session's time, answered with [Answer::Time].
    Now,
    /// To be answered at this time, with [Answer::Slept].
    SleepUntil {
        /// When, in session time.
        until: Nanos<i64>,
    },
    /// The commands there are now, answered with [Answer::Names].
    Names,
    /// The first and the last time of the series, answered with [Answer::Span].
    Span,
    /// The series over a span in four numbers, answered with [Answer::Summary].
    Summary {
        /// Which span.
        within: Within,
    },
    /// Where the series crosses a level, answered with [Answer::Crossings].
    Crossings {
        /// The span.
        within: Within,
        /// The level.
        level: f64,
        /// Most crossings to answer, at most [EDGES_MAX].
        most: Count<Item, u32>,
    },
}

/// What a script does at a path.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum Op<'i> {
    /// Calls the method.
    Call {
        /// The arguments.
        args: Arguments<'i>,
    },
    /// Reads the property, or the valid indices of an array.
    Read,
    /// Writes the property.
    Write {
        /// The new value.
        value: Flat<'i>,
    },
    /// Sends to the sink.
    Send {
        /// A list of the items, in order.
        items: Flat<'i>,
    },
}

/// The arguments of a call.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum Arguments<'i> {
    /// None.
    None,
    /// In the order of the definition.
    Positional {
        /// A list of them.
        values: Flat<'i>,
    },
    /// By name.
    Named {
        /// A map of them.
        values: Flat<'i>,
    },
}

/// What the app answers an [Ask].
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum Answer<'i> {
    /// What the command gave.
    Value {
        /// The value.
        value: Flat<'i>,
    },
    /// The stream is open.
    Opened {
        /// Its number.
        stream: u32,
    },
    /// The next item of the stream.
    Item {
        /// The item; `None` when none came in time.
        item: Option<Flat<'i>>,
    },
    /// The session's time.
    Time {
        /// Now.
        now: Nanos<i64>,
    },
    /// The time has come.
    Slept,
    /// The commands there are.
    Names {
        /// All of them; `None` when they are those last sent.
        names: Option<Names<'i>>,
    },
    /// From the first sample to the last.
    Span {
        /// The span; `None` for an empty series.
        span: Option<Within>,
    },
    /// The series over the span.
    Summary {
        /// The numbers; `None` without a sample there.
        summary: Option<Summary>,
    },
    /// The crossings, in time order.
    Crossings {
        /// Each.
        crossings: MaxLen<RefVec<'i, Crossing>, EDGES_MAX>,
    },
    /// The run was stopped before the answer: the script ends here, and may not catch it.
    Stopped,
    /// It was refused or did not work; the script may catch it.
    Failed {
        /// Why.
        why: MaxLen<&'i str, WHY_MAX>,
    },
    /// The stream ended: no other item comes.
    Ended,
}

/// A span of session time.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Within {
    /// Its start.
    pub from: Nanos<i64>,
    /// Its end.
    pub to: Nanos<i64>,
}

/// A span of a series in four numbers.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq))]
pub struct Summary {
    /// The least value.
    pub min: f64,
    /// The greatest value.
    pub max: f64,
    /// The mean over the time.
    pub mean: f64,
    /// The samples in the span.
    pub count: Count<Sample, u64>,
    /// One standard deviation of the samples; `None` where it is not known.
    pub deviation: Option<f64>,
}

/// Where a series crosses a level.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Crossing {
    /// When.
    pub at: Nanos<i64>,
    /// Whether the value went up.
    pub is_rising: bool,
}

/// What a made track holds.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum Holds<'i> {
    /// Values over time, sent as [FromScript::Points].
    Series {
        /// The symbol of their unit.
        unit: MaxLen<&'i str, UNIT_MAX>,
    },
    /// Items, sent as [FromScript::Items].
    Items,
}

/// A value of a made series.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq))]
pub struct Point {
    /// When.
    pub at: Nanos<i64>,
    /// The value.
    pub value: f64,
}

/// How far the samples lie from a mean of a made series.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq))]
pub struct SpreadPoint {
    /// When the mean is.
    pub at: Nanos<i64>,
    /// The mean.
    pub mean: f64,
    /// One standard deviation of the samples.
    pub deviation: f64,
}

/// An item of a made track.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct MadeItem<'i> {
    /// When it is.
    pub within: Within,
    /// What it is.
    pub item: ScriptItem<'i>,
}

/// What ended a script before its end.
// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq, Eq))]
pub struct BadScript<'i> {
    /// What kind of end it is.
    pub kind: Badness,
    /// Where in the text; `None` when it has no place there.
    pub at: Option<TextPlace>,
    /// Why.
    pub why: MaxLen<&'i str, WHY_MAX>,
}

/// The kind of a [BadScript].
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum Badness {
    /// It was stopped.
    Stopped,
    /// An error in the text or of a command.
    Script,
    /// It passed a limit.
    Limit,
}

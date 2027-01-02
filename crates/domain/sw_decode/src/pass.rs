//! One decoder over one run: what its inputs hold is fed in batches, what it makes is written.

use crate::inputs::{Inputs, Progress};
use crate::keeping::{Keeper, Keeping};
use crate::levels::LevelsError;
use crate::lines::{Lines, Wire, WireError, check_wires};
use crate::outputs::{Break, Outputs};
use crate::rate::{self, Counts};
use crate::running::{Host, Running};
use core::fmt;
use std::sync::Arc;
use sw_capture::eventfull_store::StoreError;
use sw_capture::{CaptureError, Captures, ClockPlace, RunId, TrackId};
use sw_decode_api::DecoderKind;
use sw_describe::Describers;
use sw_link::{EngineError, StepOwned, WorkOwned};
use sw_session_clock::OtherSteps;
use ww_si::units::{Byte, Item};
use ww_si::{Count, Nanos, Permille};

/// Bytes an item takes in the store beside its payload, at most: its start, its end and its length.
const ITEM_HEAD_BYTES: u64 = 24;

/// Asked before a pass writes so many bytes; an error says why it may not.
type Pay = Box<dyn FnMut(Count<Byte, u64>) -> Result<(), String> + Send>;

/// A decoder with its parameters, to be run over a run.
#[derive(Debug, Clone)]
pub struct Recipe {
    /// The decoder.
    pub kind: Arc<DecoderKind>,
    /// Its serialized parameters.
    pub params: Vec<u8>,
    /// What runs it.
    pub host: Arc<Host>,
    /// What tells its tracks from another's of the same decoder: `decoder-1`, or the file it is made from and its sources.
    pub name: String,
    /// Where each of its lines comes from; empty for a decoder that reads items.
    pub wires: Vec<Wire>,
}

impl Recipe {
    /// Makes the decoder once and drops it; says why it runs in the app when a worker was to run it.
    ///
    /// # Errors
    ///
    /// [DecodeError] when it does not take its parameters, or writes items the app cannot keep.
    pub fn check(&self) -> Result<Option<String>, DecodeError> {
        // a run carries the definitions of what it holds
        if let Some(port) = self.kind.about.outputs.iter().find(|port| port.item.defined.is_none()) {
            return Err(DecodeError::ForeignItems { port: port.name.clone().into_owned() });
        }
        self.start().map(|running| running.instead())
    }

    fn start(&self) -> Result<Running, DecodeError> {
        Running::start(&self.kind, &self.params, &self.host)
    }
}

/// Why a pass cannot go on, or not begin.
#[derive(Debug)]
pub enum DecodeError {
    /// The store could not read an input or write an output.
    Store(StoreError),
    /// The run of the outputs failed.
    Capture(CaptureError),
    /// The decoder broke a rule of its contract, or does not take its parameters.
    Engine(EngineError),
    /// Its worker process failed.
    #[cfg(not(target_arch = "wasm32"))]
    Worker(sw_link::WorkerError),
    /// It failed in the app.
    #[cfg(not(target_arch = "wasm32"))]
    App(crate::apart::AppError),
    /// The track given for an input holds items of another type.
    WrongItems {
        /// The input.
        port: String,
    },
    /// An output has items of a crate it only names, whose version and definitions are not known.
    ForeignItems {
        /// The output.
        port: String,
    },
    /// The levels of a lane could not be read.
    Levels(LevelsError),
    /// The lines given do not fit the decoder or the lanes.
    Wires(WireError),
    /// The run of the inputs has no place on the session's clock.
    Unplaced,
    /// The run of the inputs counts in other steps than nanoseconds.
    Steps(OtherSteps),
    /// It may not write what it made, and why ([Pass::pay_with]).
    Full(String),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => write!(f, "the store failed: {error}"),
            Self::Capture(error) => write!(f, "the decoded track failed: {error}"),
            Self::WrongItems { port } => write!(f, "{port} takes other items than this source has"),
            Self::ForeignItems { port } => write!(f, "{port} has items the app cannot keep"),
            Self::Full(why) => f.write_str(why),
            Self::Unplaced => f.write_str("the recording has no place on the session's clock"),
            // the others say all there is to say in the error they hold
            _ => core::error::Error::source(self).map_or(Ok(()), |error| write!(f, "{error}")),
        }
    }
}

impl core::error::Error for DecodeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Store(error) => Some(error),
            Self::Capture(error) => Some(error),
            Self::Engine(error) => Some(error),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Worker(error) => Some(error),
            #[cfg(not(target_arch = "wasm32"))]
            Self::App(error) => Some(error),
            Self::Levels(error) => Some(error),
            Self::Wires(error) => Some(error),
            Self::Steps(error) => Some(error),
            Self::WrongItems { .. } | Self::ForeignItems { .. } | Self::Unplaced | Self::Full(_) => None,
        }
    }
}

impl From<StoreError> for DecodeError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<LevelsError> for DecodeError {
    fn from(error: LevelsError) -> Self {
        Self::Levels(error)
    }
}

impl From<WireError> for DecodeError {
    fn from(error: WireError) -> Self {
        Self::Wires(error)
    }
}

impl From<CaptureError> for DecodeError {
    fn from(error: CaptureError) -> Self {
        Self::Capture(error)
    }
}

impl From<EngineError> for DecodeError {
    fn from(error: EngineError) -> Self {
        Self::Engine(error)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<crate::apart::AppError> for DecodeError {
    fn from(error: crate::apart::AppError) -> Self {
        Self::App(error)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<sw_link::WorkerError> for DecodeError {
    fn from(error: sw_link::WorkerError) -> Self {
        Self::Worker(error)
    }
}

/// Where the clock of `run` sits on the session's, for a decoder of it: the contract of decoders has whole nanoseconds.
pub(crate) fn decoded_at(captures: &Captures, run: RunId) -> Result<ClockPlace, DecodeError> {
    let place = captures.place_of(run)?.ok_or(DecodeError::Unplaced)?.at;
    // TODO(FILE-38): S6 gives the contract of decoders exact times
    place.of_nanoseconds("a decoder").map_err(DecodeError::Steps)
}

/// How far a pass got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stepped {
    /// Nothing more can be fed now: of a run that ended, the pass is done.
    pub all: bool,
    /// How much of what the inputs hold was read.
    pub done: Permille<u16>,
    /// Items of the inputs read so far.
    pub read: Count<Item, u64>,
    /// Items the decoder could not read so far.
    pub refused: Count<Item, u64>,
}

/// What a decoder was fed, as its outputs need to know it.
enum Fed {
    Item {
        /// Past its last tick.
        ended: i64,
    },
    Gap,
}

impl Fed {
    fn of(work: &WorkOwned) -> Self {
        match work {
            WorkOwned::Item { start, end, .. } => Self::Item { ended: end.get().max(start.get().saturating_add(1)) },
            // work this app does not know is not fed, so it is missing
            WorkOwned::Gap { .. } | WorkOwned::Unknown(_) => Self::Gap,
        }
    }
}

/// What a decoder is fed from.
enum Feed {
    Items(Inputs),
    Lines(Lines),
}

impl Feed {
    fn next(&mut self, captures: &Captures, grows: Option<Nanos<i64>>) -> Result<Vec<WorkOwned>, DecodeError> {
        match self {
            Self::Items(inputs) => inputs.next(captures, grows),
            Self::Lines(lines) => lines.next(captures, grows.is_some()),
        }
    }

    fn taken(&self) -> Nanos<i64> {
        match self {
            Self::Items(inputs) => inputs.taken(),
            Self::Lines(lines) => lines.taken(),
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            Self::Items(inputs) => inputs.is_empty(),
            Self::Lines(lines) => lines.is_empty(),
        }
    }

    fn progress(&self) -> Progress {
        match self {
            Self::Items(inputs) => inputs.progress(),
            Self::Lines(lines) => lines.progress(),
        }
    }
}

/// One decoder at work over the tracks of one run.
pub struct Pass {
    captures: Captures,
    inputs: Feed,
    outputs: Outputs,
    /// `None` once it failed.
    running: Option<Running>,
    refused: Count<Item, u64>,
    /// Where its speed is counted.
    counts: Option<Arc<Counts>>,
    /// What bounds its outputs.
    pay: Option<Pay>,
    /// Past the last tick of the items fed.
    fed_to: Option<i64>,
    /// What it tells the keep rules of the tracks it was made from.
    keeping: Option<Keeping>,
}

impl fmt::Debug for Pass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pass")
            .field("run", &self.run())
            .field("refused", &self.refused)
            .finish_non_exhaustive()
    }
}

impl Pass {
    /// Starts the decoder of `recipe` over `tracks` of run `run`, one for each of its inputs, or one for each source its
    /// wires name; its outputs go to a run
    /// told by `nonce`.
    ///
    /// # Errors
    ///
    /// [DecodeError] when the decoder does not start, the inputs do not read or the outputs cannot be written.
    pub fn begin(captures: &Captures, recipe: &Recipe, (run, tracks): (RunId, &[TrackId]), nonce: u64) -> Result<Self, DecodeError> {
        let running = recipe.start()?;
        let inputs = if recipe.kind.about.lines.is_empty() {
            Feed::Items(Inputs::of(captures, run, tracks)?)
        } else {
            check_wires(&recipe.kind.about, &recipe.wires, tracks.len())?;
            Feed::Lines(Lines::of(captures, (run, tracks), &recipe.wires)?)
        };
        Ok(Self {
            captures: captures.clone(),
            inputs,
            outputs: Outputs::begin(captures, recipe, (run, tracks), nonce)?,
            running: Some(running),
            refused: Count::new(0),
            counts: None,
            pay: None,
            fed_to: None,
            keeping: None,
        })
    }

    /// Counts what it decodes in `counts` from now on.
    pub fn count_into(&mut self, counts: Arc<Counts>) {
        counts.begin();
        self.counts = Some(counts);
    }

    /// Asks `pay` before each write from now on, with the most bytes it takes in the store; an error ends the pass
    /// with [DecodeError::Full], and what was written before stays.
    pub fn pay_with(&mut self, pay: impl FnMut(Count<Byte, u64>) -> Result<(), String> + Send + 'static) {
        self.pay = Some(Box::new(pay));
    }

    /// Tells the keep rules of `tracks` of `run`, which it reads, what it finds and how far it is from now on, as the decoder of
    /// `recipe` called `keeper` (REC-27); `describers` tell which of its items are errors.
    pub fn keep_for(&mut self, keeper: Keeper<'_>, (recipe, describers): (&Recipe, &Describers), read: (RunId, &[TrackId])) {
        self.keeping = Keeping::begin(&self.captures, (recipe, describers), read, (keeper, &self.outputs.tracks()));
    }

    /// Has the data it did not read wait for its decoder once it ended, for one that failed or begins again.
    pub fn hold_unread(&mut self) {
        if let Some(keeping) = &mut self.keeping {
            keeping.hold();
        }
    }

    /// The run its outputs are on.
    pub fn run(&self) -> RunId {
        self.outputs.run()
    }

    /// Feeds one batch; `grows` is the session time now while more of the inputs' run may come, `None` once it ended.
    ///
    /// # Errors
    ///
    /// [DecodeError]; the decoder is fed no more then, and [Self::finish] keeps what it made.
    pub fn step(&mut self, grows: Option<Nanos<i64>>) -> Result<Stepped, DecodeError> {
        let mut counting = self.counts.as_ref().map(|counts| counts.batch());
        let mut batch = self.inputs.next(&self.captures, grows)?;
        let fed = !batch.is_empty();
        if fed && let Some(mut running) = self.running.take() {
            let feeds = counting.as_mut().map(|counting| counting.feeds(&batch));
            while !batch.is_empty() {
                let mut spans: Vec<Fed> = batch.iter().map(Fed::of).collect();
                let part = rate::inside(counting.as_ref(), || running.feed(batch)).map_err(|error| self.keep(error))?;
                spans.truncate(spans.len().saturating_sub(part.rest.len()));
                self.break_off(&spans, part.step.refused);
                self.write(&part.step)?;
                batch = part.rest;
            }
            if let (Some(counting), Some(feeds)) = (&counting, &feeds) {
                counting.decoded(feeds, self.inputs.taken());
            }
            self.running = Some(running);
            self.tell_read();
        } else if let Some(now) = grows.filter(|_| !fed) {
            self.tell_quiet(now);
        }
        // its end counts the time of the whole step
        drop(counting);
        let progress = self.inputs.progress();
        let share = progress.read.get().saturating_mul(1_000).checked_div(progress.held.get()).unwrap_or(0);
        Ok(Stepped {
            all: if grows.is_some() { !fed } else { self.inputs.is_empty() },
            done: Permille::new(u16::try_from(share.min(1_000)).unwrap_or(1_000)),
            read: progress.read,
            refused: self.refused,
        })
    }

    /// The data read so far waits for the decoder no more.
    fn tell_read(&mut self) {
        if let Some(keeping) = &mut self.keeping {
            keeping.read_to(self.inputs.taken());
        }
    }

    /// Nothing came by `now`, while the inputs' run goes on.
    fn tell_quiet(&mut self, now: Nanos<i64>) {
        if let Some(keeping) = &mut self.keeping {
            keeping.quiet_to(now);
        }
    }

    /// Ends the decoder and closes its tracks, which stay with what it made.
    ///
    /// # Errors
    ///
    /// [DecodeError] when the decoder or the store fails at its end.
    pub fn finish(mut self) -> Result<(), DecodeError> {
        let ended = self.running.take().map_or(Ok(()), |running| {
            let step = running.finish().map_err(|error| self.keep(error))?;
            self.write(&step)
        });
        let keeping = self.keeping.take();
        let ended = self.outputs.close(&self.captures).and(ended);
        // one that fails at its end read all the same, and is not begun on the run again
        if let Some(keeping) = keeping {
            keeping.end();
        }
        ended
    }

    /// Writes what a decoder made before it stopped by itself, and gives `error` back, or why that could not be
    /// written.
    fn keep(&mut self, error: DecodeError) -> DecodeError {
        let written = match &error {
            DecodeError::Engine(EngineError::Stopped { step, .. }) => self.write(step),
            _ => Ok(()),
        };
        written.err().unwrap_or(error)
    }

    /// Tells the outputs where the input broke off, once `fed` was fed: at a gap, and behind each item when some were
    /// `refused`, as nobody says which.
    fn break_off(&mut self, fed: &[Fed], refused: Count<Item, u64>) {
        let mut breaks = Vec::new();
        for fed in fed {
            if let Fed::Item { ended } = fed {
                self.fed_to = Some(self.fed_to.map_or(*ended, |before| before.max(*ended)));
            }
            let is_break = matches!(fed, Fed::Gap) || refused.get() > 0;
            if let Some(from) = self.fed_to.filter(|_| is_break) {
                breaks.push(Break { from, to: None });
            }
        }
        if let Feed::Lines(lines) = &mut self.inputs {
            // the items of lines are batches of changes, whose spans say nothing of a gap
            breaks = lines.take_breaks();
        }
        self.outputs.break_off(&breaks);
    }

    fn write(&mut self, step: &StepOwned) -> Result<(), DecodeError> {
        self.refused = self.refused.saturating_add(step.refused);
        if let Some(pay) = &mut self.pay
            && !step.puts.is_empty()
        {
            let sizes = step.puts.iter().map(|put| (put.item.len() as u64).saturating_add(ITEM_HEAD_BYTES));
            pay(Count::new(sizes.fold(0, u64::saturating_add))).map_err(DecodeError::Full)?;
        }
        self.outputs.write(&self.captures, &step.puts)?;
        if let Some(keeping) = &mut self.keeping {
            keeping.look(&step.puts);
        }
        Ok(())
    }
}

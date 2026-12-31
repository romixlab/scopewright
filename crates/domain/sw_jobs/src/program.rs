//! A decoder or an analysis of a program on this PC as its session gives it, and what the session's list keeps of a part
//! of its lane (DEC-7).

use crate::analysis::several::Several;
use crate::jobs::Stop;
use std::error::Error;
use std::sync::Arc;
use sw_analyses_api::{ProgrammedSettingsOwned, ResultLane};
use sw_api_types::{RunId, TrackRef};
use sw_capture::eventfull_store::{Store, StoreWriter};
use sw_capture::{Captures, TickSpan};
use wire_weaver::call::BoxFuture;
use ww_si::units::Byte;
use ww_si::{Count, Permille};

/// A decoder or an analysis of a program that a person allowed on this PC.
#[derive(Clone)]
pub struct ProgramSource {
    /// The program's id.
    pub program: String,
    /// The id of the decoder or analysis among those of the program.
    pub pipeline: String,
    /// The name of the decoder or analysis, for a menu.
    pub label: String,
    /// What it does, a sentence or two, as the program says it.
    pub about: String,
    /// The version of the program.
    pub version: String,
    /// Whether the program can open connections, so what it reads may leave this PC.
    pub has_network: bool,
    /// What runs it.
    pub run: Arc<dyn RunProgram>,
}

impl core::fmt::Debug for ProgramSource {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ProgramSource")
            .field("program", &self.program)
            .field("pipeline", &self.pipeline)
            .field("version", &self.version)
            .field("has_network", &self.has_network)
            .finish_non_exhaustive()
    }
}

/// Runs one decoder or analysis of a program.
pub trait RunProgram: Send + Sync {
    /// Whether it reads track `input` of `store` alone.
    ///
    /// # Errors
    ///
    /// Why it does not, a sentence for a menu.
    fn takes(&self, store: &Store, input: TrackRef) -> Result<(), String>;

    /// Whether `json`, an object by settings group and field, are settings of it.
    ///
    /// # Errors
    ///
    /// Why they are not.
    fn check(&self, json: &str) -> Result<(), String>;

    /// Runs `job`, whose input ended or is read up to a point that was reached: the run it wrote whole; `None` once the
    /// job was asked to stop. The program is gone when this ends.
    ///
    /// # Errors
    ///
    /// Why the program gave no whole result: it failed, ended, did not answer, or sent more than there is room for.
    fn run(&self, job: ProgramJob) -> BoxFuture<'static, Result<Option<RunId>, String>>;
}

/// Begins a run of the store for what the program makes.
pub type BeginResult = dyn Fn() -> Result<StoreWriter, Box<dyn Error + Send + Sync>> + Send + Sync;
/// Whether the session has room for so many bytes more.
pub type HasRoom = dyn Fn(Count<Byte, u64>) -> bool + Send + Sync;
/// Tells how much of the job is done, where that is known, and what the program does.
pub type TellProgress = dyn Fn(Option<Permille<u16>>, &str) + Send + Sync;

/// One run of a program over a track.
pub struct ProgramJob {
    /// The store the input is in and the result goes to.
    pub captures: Captures,
    /// The only track the program is given.
    pub input: TrackRef,
    /// The ticks of the input's clock it is given alone; `None`: all.
    pub read: Option<TickSpan>,
    /// Its settings, JSON that [RunProgram::check] took.
    pub settings: String,
    /// The result lane over the input's track: it sets the tracks of two lanes apart.
    pub lane: ResultLane,
    /// The producer the tracks' dimensions name.
    pub producer: &'static str,
    /// Begins each run it writes.
    pub begin: Arc<BeginResult>,
    /// Asked before each write.
    pub has_room: Arc<HasRoom>,
    /// Whether the person started it, who may be asked something, or a script or an agent.
    pub by_person: bool,
    /// Asked to stop, the program ends.
    pub stop: Stop,
    /// Told now and then.
    pub tell: Arc<TellProgress>,
}

/// What a computed result was made with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MadeBy {
    pub(crate) version: String,
    pub(crate) settings: ProgrammedSettingsOwned,
}

/// The settings of a part, and what its program came to.
///
/// Two are equal when their settings are: that is what makes two parts of one lane.
#[derive(Debug, Clone)]
pub(crate) struct Programmed {
    /// The settings its lane has now.
    pub(crate) settings: ProgrammedSettingsOwned,
    /// What the tracks it shows were made with; `None` before the first are.
    pub(crate) made: Option<MadeBy>,
    /// The tracks after the first.
    pub(crate) more: Vec<TrackRef>,
}

impl PartialEq for Programmed {
    fn eq(&self, other: &Self) -> bool {
        self.settings == other.settings
    }
}

impl Several for Programmed {
    fn more(&self) -> &[TrackRef] {
        &self.more
    }

    fn set_more(&mut self, more: Vec<TrackRef>) {
        self.more = more;
    }
}

impl Programmed {
    /// A part of a lane with `settings`, nothing made yet.
    pub(crate) fn new(settings: ProgrammedSettingsOwned) -> Self {
        Self { settings, made: None, more: Vec::new() }
    }

    /// The version of the program that made what it shows; empty where it shows nothing or the result of other settings.
    pub(crate) fn version(&self) -> &str {
        let made = self.made.as_ref().filter(|made| made.settings == self.settings);
        made.map_or("", |made| made.version.as_str())
    }
}

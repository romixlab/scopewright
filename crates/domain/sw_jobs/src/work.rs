//! What a job needs of the session it runs in, and what the session keeps of its jobs and their results.

use crate::analysis::replace::{AnyResults, Listed};
use crate::jobs::Jobs;
use crate::program::{ProgramSource, Programmed};
use crate::script::{NoScript, Scripted, Source};
use std::sync::{Arc, Mutex, MutexGuard};
use sw_analyses_api::{BurstsSettings, RateSettingsOwned};
use sw_api_types::{ActorId, RunId};
use sw_script_api::ScriptId;
use sw_session::Tapes;
use sw_session_api::{ChangeKind, SessionError};
use sw_settings::{AnalysisSettings, Bytes};
use wire_weaver::call::{BoxFuture, CallError};
use ww_api::prelude::MaxLen;
use ww_api::ww_error::{CommonErrorOwned, DetailOwned};
use ww_si::Nanos;
use ww_snapshots::Resolver;

/// What a session command answers.
pub type Reply<T> = Result<T, CallError<SessionError>>;

/// The session a job runs in, as the job sees it.
pub trait Host: Send + Sync + 'static {
    /// The session's jobs and the results of its analyses.
    fn work(&self) -> &Work;

    /// The session's tapes.
    fn tapes(&self) -> MutexGuard<'_, Tapes>;

    /// Which of the session's stores its tapes are in: it counts the stores it opened.
    fn store(&self) -> u64;

    /// Runs `work`, called `name`, until it is done, off the caller's thread: on the compute pool, in turns with the other
    /// jobs (PLAT-88).
    ///
    /// # Errors
    ///
    /// When the work cannot be started, such as on a host out of threads.
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()>;

    /// Tells the session's callers that `what` changed.
    fn note(&self, what: ChangeKind);

    /// What a save keeps of the analyses' results (TL-230).
    fn analysis(&self) -> AnalysisSettings;

    /// Most bytes the session holds in RAM: an unsaved result counts toward it.
    fn memory_max(&self) -> Bytes;

    /// Most bytes scripts and agents add to the session: the setting `session.added_max`.
    fn added_max(&self) -> Bytes;

    /// Whether the results of `actor` count among what scripts and agents add to the session: all but a person's.
    fn is_counted(&self, actor: ActorId) -> bool;

    /// Finds the API snapshots a rate's filter needs (TL-17), once the app gave them.
    fn snapshots(&self) -> Option<&'static Resolver>;

    /// The text of script `script` of the project and what runs it (SCR-4).
    ///
    /// # Errors
    ///
    /// [NoScript] where the project has no such analysis script, or this app no language.
    fn script(&self, script: ScriptId) -> Result<Source, NoScript>;

    /// The decoders and analyses of the programs a person allowed on this PC (DEC-7), in the order a menu lists them.
    fn programs(&self) -> Vec<ProgramSource>;

    /// Ends `long` after this call: how long an analysis script waits at least between two calls over a run still
    /// recorded (SCR-4).
    fn pause(&self, long: Nanos<i64>) -> BoxFuture<'static, ()>;

    /// A job of `actor` ended: its slot is free for a part that waits, and a result that reads its output may follow
    /// it. A session brings the lanes of every analysis up to their runs here (TL-244).
    fn job_ended(session: &Arc<Self>, actor: ActorId)
    where
        Self: Sized;
}

/// The session's jobs, running and ended, and the results of its analyses.
#[derive(Default)]
pub struct Work {
    jobs: Mutex<Jobs>,
    /// The spectrograms of sound tracks (TL-10).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) spectrograms: Mutex<crate::analysis::Results<sw_analyses_api::SpectrogramSettings>>,
    /// The bursts of series tracks (TL-15).
    pub(crate) bursts: Mutex<crate::analysis::Results<BurstsSettings>>,
    /// The rates of events tracks (TL-17).
    pub(crate) rates: Mutex<crate::analysis::Results<RateSettingsOwned>>,
    /// The filter tracks of events tracks (TL-263).
    pub(crate) filters: Mutex<crate::analysis::Results<sw_analyses_api::FilterSettingsOwned>>,
    /// The heat maps of events tracks (TL-264).
    pub(crate) heat_maps: Mutex<crate::analysis::Results<sw_analyses_api::HeatMapSettingsOwned>>,
    /// The packet lanes of frames tracks (NET-7).
    pub(crate) packets: Mutex<crate::analysis::Results<sw_analyses_api::PacketsSettingsOwned>>,
    /// The bursts of bursts tracks with their groups (TL-388).
    pub(crate) burst_groups: Mutex<crate::analysis::Results<sw_analyses_api::BurstGroupsSettings>>,
    /// The operators on series tracks (TL-283).
    pub(crate) operators: Mutex<crate::analysis::Results<sw_analyses_api::OperatorSettingsOwned>>,
    /// The results of analysis scripts (SCR-4).
    pub(crate) scripted: Mutex<crate::analysis::Results<Scripted>>,
    /// The results of programs (DEC-7).
    pub(crate) programmed: Mutex<crate::analysis::Results<Programmed>>,
}

impl Work {
    /// The session's jobs.
    pub fn jobs(&self) -> MutexGuard<'_, Jobs> {
        locked(&self.jobs)
    }

    /// The runs of the results of every analysis. No list of results is locked by the caller, here and in [Self::over].
    pub(crate) fn listed(&self) -> Listed {
        let mut listed = Listed::default();
        self.each(|results| results.list(&mut listed));
        listed
    }

    /// Lets the results of every analysis over the first of `runs` read the second next, written in its place (TL-330).
    pub(crate) fn over(&self, runs: (RunId, RunId)) {
        self.each(|results| results.over(runs));
    }

    /// Gives `what` the results of each analysis, one locked at a time.
    fn each(&self, mut what: impl FnMut(&mut dyn AnyResults)) {
        #[cfg(not(target_arch = "wasm32"))]
        what(&mut *locked(&self.spectrograms));
        what(&mut *locked(&self.bursts));
        what(&mut *locked(&self.rates));
        what(&mut *locked(&self.filters));
        what(&mut *locked(&self.heat_maps));
        what(&mut *locked(&self.packets));
        what(&mut *locked(&self.burst_groups));
        what(&mut *locked(&self.operators));
        what(&mut *locked(&self.scripted));
        what(&mut *locked(&self.programmed));
    }
}

/// The state behind `mutex`; a panic while another holder had it poisoned it, and this one panics too.
pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("a panic while the state was held poisoned it")
}

/// Why the settings of a project's recipe are refused: a producer's settings this version does not read.
pub(crate) const UNREAD: &str = "settings of a newer Scopewright";

/// The answer to a command whose settings, its argument 1, are refused for `reason`.
pub(crate) fn settings_refused(reason: &str) -> CallError<SessionError> {
    let reason = DetailOwned::Text(bounded(reason));
    CallError::Common(CommonErrorOwned::InvalidArgument { arg: ww_si::Index::new(1), reason }.into())
}

/// `text` cut to the `MAX` bytes a field takes, whole characters only.
pub(crate) fn bounded<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    let end = text.char_indices().map(|(at, c)| at + c.len_utf8()).take_while(|&end| end <= MAX).last();
    MaxLen::new(text.get(..end.unwrap_or(0)).unwrap_or_default().to_owned()).expect("cut to MAX")
}

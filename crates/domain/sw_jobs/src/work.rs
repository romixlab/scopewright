//! What a job needs of the session it runs in, and what the session keeps of its jobs and their results.

use crate::jobs::Jobs;
use std::sync::{Arc, Mutex, MutexGuard};
use sw_api_types::ActorId;
use sw_session::Tapes;
use sw_session_api::{BurstsSettings, ChangeKind, RateSettingsOwned, SessionError};
use sw_settings::{AnalysisSettings, Bytes};
use wire_weaver::call::{BoxFuture, CallError};
use ww_api::prelude::MaxLen;
use ww_api::ww_error::{CommonErrorOwned, DetailOwned};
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

    /// Runs `work`, called `name`, until it is done, off the caller's thread.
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

    /// Finds the API snapshots a rate's filter needs (TL-17), once the app gave them.
    fn snapshots(&self) -> Option<&'static Resolver>;
}

/// The session's jobs, running and ended, and the results of its analyses.
#[derive(Default)]
pub struct Work {
    jobs: Mutex<Jobs>,
    /// The spectrograms of sound tracks (TL-10).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) spectrograms: Mutex<crate::analysis::Results<sw_session_api::SpectrogramSettings>>,
    /// The bursts of series tracks (TL-15).
    pub(crate) bursts: Mutex<crate::analysis::Results<BurstsSettings>>,
    /// The rates of events tracks (TL-17).
    pub(crate) rates: Mutex<crate::analysis::Results<RateSettingsOwned>>,
    /// The filter tracks of events tracks (TL-263).
    pub(crate) filters: Mutex<crate::analysis::Results<sw_session_api::FilterSettingsOwned>>,
    /// The heat maps of events tracks (TL-264).
    pub(crate) heat_maps: Mutex<crate::analysis::Results<sw_session_api::HeatMapSettingsOwned>>,
}

impl Work {
    /// The session's jobs.
    pub fn jobs(&self) -> MutexGuard<'_, Jobs> {
        locked(&self.jobs)
    }
}

/// Drops the results of every analysis over the tracks of `runs`, the runs of a tape removed.
pub fn drop_of_runs<H: Host>(host: &H, runs: &[sw_api_types::RunId]) {
    #[cfg(not(target_arch = "wasm32"))]
    crate::spectrogram::drop_of_runs(host, runs);
    crate::bursts::drop_of_runs(host, runs);
    crate::rate::drop_of_runs(host, runs);
    crate::filter::drop_of_runs(host, runs);
    crate::heat_map::drop_of_runs(host, runs);
}

/// Brings the lanes of every analysis up to the runs on them, as jobs of `actor` (TL-244): a run placed on a lane later
/// gets its part as its kind's setting says, and the part of a run gone from it is dropped. Call it once a run is placed
/// or closed; a part's job calls it when it ends, so a result that reads another follows it.
pub fn fill<H: Host>(session: &Arc<H>, actor: ActorId) {
    use crate::analysis::lane;
    #[cfg(not(target_arch = "wasm32"))]
    lane::fill(&crate::spectrogram::KIND, (session, actor), crate::spectrogram::part);
    lane::fill(&crate::bursts::KIND, (session, actor), crate::bursts::part);
    lane::fill(&crate::rate::KIND, (session, actor), crate::follow::part::<eventfull_rate::Producer, H>);
    lane::fill(&crate::filter::KIND, (session, actor), crate::follow::part::<eventfull_filter::Producer, H>);
    lane::fill(&crate::heat_map::KIND, (session, actor), crate::follow::part::<eventfull_histogram::Producer, H>);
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

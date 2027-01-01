//! The analyses' kinds together: what the session does to all of them at once.

use crate::analysis::replace::{self, Left};
use crate::work::Host;
use std::sync::Arc;
use sw_api_types::{ActorId, RunId};
use sw_session_api::SessionError;
use wire_weaver::call::CallError;

/// The names of the analyses' tasks that end by themselves once their result is complete; over a run still recorded that
/// is once it ends (TL-300). An operator's is not one, nor a script's or a program's: its lane begins by itself on each recording.
#[cfg(not(target_arch = "wasm32"))]
pub const TASKS: [&str; 7] = [
    crate::spectrogram::TASK,
    crate::bursts::TASK,
    crate::rate::TASK,
    crate::filter::TASK,
    crate::heat_map::TASK,
    crate::packets::TASK,
    crate::burst_groups::TASK,
];

/// Drops the results of every analysis over the tracks of `runs`, the runs of a tape removed.
pub fn drop_of_runs<H: Host>(host: &H, runs: &[sw_api_types::RunId]) {
    #[cfg(not(target_arch = "wasm32"))]
    crate::spectrogram::drop_of_runs(host, runs);
    crate::bursts::drop_of_runs(host, runs);
    crate::rate::drop_of_runs(host, runs);
    crate::filter::drop_of_runs(host, runs);
    crate::heat_map::drop_of_runs(host, runs);
    crate::packets::drop_of_runs(host, runs);
    crate::burst_groups::drop_of_runs(host, runs);
    crate::operator::drop_of_runs(host, runs);
    crate::analysis::drop_of_runs(&crate::scripted::KIND, host, runs);
    crate::analysis::drop_of_runs(&crate::programmed::KIND, host, runs);
}

/// Lets go of the results in `captures`, a store the session left: call it once the session counts another store
/// ([Host::store]) and before that one closes. The jobs that still write a result there are asked to stop.
pub fn leave<H: Host>(host: &H, captures: &sw_capture::Captures) {
    use crate::analysis::leave;
    #[cfg(not(target_arch = "wasm32"))]
    leave(&crate::spectrogram::KIND, host, captures);
    leave(&crate::bursts::KIND, host, captures);
    leave(&crate::rate::KIND, host, captures);
    leave(&crate::filter::KIND, host, captures);
    leave(&crate::heat_map::KIND, host, captures);
    leave(&crate::packets::KIND, host, captures);
    leave(&crate::burst_groups::KIND, host, captures);
    leave(&crate::operator::KIND, host, captures);
    crate::analysis::whole::leave(&crate::scripted::KIND, host);
    crate::analysis::whole::leave(&crate::programmed::KIND, host);
}

/// Brings the lanes of every analysis up to the runs on them, as jobs of `actor` (TL-244): a run placed on a lane later
/// gets its part as its kind's setting says, and the part of a run gone from it is dropped. Call it once a run is placed,
/// begins to be recorded or closed, and from [Host::job_ended], so a result that reads another follows it.
pub fn fill<H: Host>(session: &Arc<H>, actor: ActorId) {
    use crate::analysis::lane;
    #[cfg(not(target_arch = "wasm32"))]
    lane::fill(&crate::spectrogram::KIND, (session, actor), crate::spectrogram::part);
    lane::fill(&crate::bursts::KIND, (session, actor), crate::bursts::part);
    lane::fill(&crate::rate::KIND, (session, actor), crate::follow::part::<eventfull_rate::Producer, H>);
    lane::fill(&crate::filter::KIND, (session, actor), crate::follow::part::<eventfull_filter::Producer, H>);
    lane::fill(&crate::heat_map::KIND, (session, actor), crate::follow::part::<eventfull_histogram::Producer, H>);
    lane::fill(&crate::packets::KIND, (session, actor), crate::packets::part);
    lane::fill(
        &crate::burst_groups::KIND,
        (session, actor),
        crate::follow::part::<sw_producers::burst_groups::Producer, H>,
    );
    crate::operator::fill((session, actor));
    crate::scripted::fill((session, actor));
    crate::programmed::fill((session, actor));
}

/// Lets result `result` of an opened project have `input` as its input, as its recipe names it (TL-330).
pub(crate) fn found_over<H: Host>(host: &H, runs: (RunId, RunId)) {
    #[cfg(not(target_arch = "wasm32"))]
    replace::found_over(&crate::spectrogram::KIND, host, runs);
    replace::found_over(&crate::bursts::KIND, host, runs);
    replace::found_over(&crate::rate::KIND, host, runs);
    replace::found_over(&crate::filter::KIND, host, runs);
    replace::found_over(&crate::heat_map::KIND, host, runs);
    replace::found_over(&crate::packets::KIND, host, runs);
    replace::found_over(&crate::burst_groups::KIND, host, runs);
    replace::found_over(&crate::operator::KIND, host, runs);
    replace::found_over(&crate::scripted::KIND, host, runs);
    replace::found_over(&crate::programmed::KIND, host, runs);
}

/// Leaves the results written to `runs`, of one analysis, as they are, their new ones refused with `error`: whether
/// they follow by themselves. `None` for runs of no result.
pub(crate) fn left<H: Host>(session: (&Arc<H>, ActorId), runs: &[RunId], error: &CallError<SessionError>) -> Option<Left> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(left) = replace::left(&crate::spectrogram::KIND, session, |entry| runs.contains(&entry.output.run), error) {
        return Some(left);
    }
    replace::left(&crate::bursts::KIND, session, |entry| runs.contains(&entry.output.run), error)
        .or_else(|| replace::left(&crate::rate::KIND, session, |entry| runs.contains(&entry.output.run), error))
        .or_else(|| replace::left(&crate::filter::KIND, session, |entry| runs.contains(&entry.output.run), error))
        .or_else(|| replace::left(&crate::heat_map::KIND, session, |entry| runs.contains(&entry.output.run), error))
        .or_else(|| replace::left(&crate::packets::KIND, session, |entry| runs.contains(&entry.output.run), error))
        .or_else(|| replace::left(&crate::burst_groups::KIND, session, |entry| runs.contains(&entry.output.run), error))
        .or_else(|| replace::left(&crate::operator::KIND, session, |entry| runs.contains(&entry.output.run), error))
        .or_else(|| replace::left(&crate::scripted::KIND, session, |entry| runs.contains(&entry.output.run), error))
        .or_else(|| replace::left(&crate::programmed::KIND, session, |entry| runs.contains(&entry.output.run), error))
}

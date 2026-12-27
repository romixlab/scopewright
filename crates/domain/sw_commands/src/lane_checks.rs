//! The checks that read the lane of an analysis (SCR-13): what makes each lane.

use crate::process::Process;
use crate::session::known_analyses;
use crate::state::Session;
use sw_jobs::lineage;
use sw_jobs::recipes::Recipes;
use sw_script_track::ComputedPart;
use sw_session_api::JobStateOwned;

/// What a job that did all there is to do has done, in thousandths: it waits for a recording to go on.
const ALL_DONE: u16 = 1_000;

/// Every part of the lanes that analyses of `session` compute from its recordings.
pub(crate) fn computed(process: &Process, session: &Session) -> Vec<ComputedPart> {
    let known = known_analyses(process, session);
    let is_recorded = |run| session.tapes().run(run).is_some();
    let made = lineage::made(&known, &Recipes::of(session), is_recorded);
    let jobs = session.work.jobs();
    let works = |id| {
        let job = jobs.get(id);
        job.is_some_and(|job| job.state == JobStateOwned::Running && job.done.get() < ALL_DONE)
    };
    let part = |made: lineage::Made| ComputedPart {
        output: made.output,
        is_computing: made.jobs.iter().any(|job| works(*job)),
        source: made.source,
    };
    made.into_iter().map(part).collect()
}

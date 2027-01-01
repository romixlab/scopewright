//! The checks that read the lane of an analysis (SCR-13): what makes each lane, and what becomes of a check as its lane is
//! computed again, removed and brought back.
//!
//! Removing a lane is no edit of the project. Where checks read it, the project notes on each which step is gone, as one
//! edit of whoever removed the lane. So an undo of that brings the lane back, computed again, and a redo removes it again.

use crate::edits::Args;
use crate::known_analyses::known as known_analyses;
use crate::process::Process;
use crate::state::Session;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_actors::Connection;
use sw_api_types::{ActorId, EntryRef, TrackId};
use sw_items::check_source::{CheckSourceOwned, made_by};
use sw_jobs::lineage;
use sw_jobs::recipes::Recipes;
use sw_script_track::{ComputedPart, LaneCheck, checks_follow, checks_reading, run_checks_again};
use sw_session_api::{JobId, JobStateOwned, SessionError};
use sw_session_host::calls::connection;
use wire_weaver::CallContext;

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

/// A lane that a command computes anew.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Anew {
    /// The lane job `.0` writes.
    ByJob(JobId),
    /// The lane of track `.0`, with the results it reads.
    Whole(TrackId),
}

/// Runs the checks that read the lane `anew` again for the caller of `cx`, once it is computed.
pub(crate) fn follow(process: &Arc<Process>, (cx, session): (&CallContext, &Arc<Session>), anew: Anew) {
    if !has_lane_checks(session) {
        return;
    }
    let known = known_analyses(process, session);
    let tracks = match anew {
        Anew::ByJob(job) => lineage::of_job(&known, job),
        Anew::Whole(track) => lineage::up_from(&known, track),
    };
    if let Err(error) = checks_follow(process, session, (connection(cx), &tracks)) {
        not_done(&error);
    }
}

/// The checks of `session` that read one of `tracks`, which are about to be removed.
pub(crate) fn about_to_lose(process: &Arc<Process>, session: &Session, tracks: &[TrackId]) -> Vec<LaneCheck> {
    if has_lane_checks(session) {
        checks_reading(process, session, tracks)
    } else {
        Vec::new()
    }
}

/// Notes on each of `lost` which step of its lane the caller of `cx` removed. The lane is gone already: a note refused is
/// logged, and the check says that its lane is not there.
pub(crate) fn note_removed((cx, session): (&CallContext, &Session), lost: &[LaneCheck]) {
    if lost.is_empty() {
        return;
    }
    let note = |checks: Vec<(EntryRef, CheckSourceOwned)>| {
        let noted = session.edit(cx, Args::FIRST, |tapes, by| tapes.note_sources(by, &checks), |_| None::<SessionError>);
        if let Err(error) = noted {
            not_done(&error);
        }
    };
    // one noted before came back without an undo: with that note still there, an undo would change nothing
    let there = lost.iter().filter(|check| check.was_removed);
    let there: Vec<_> = there
        .map(|check| (check.entry, CheckSourceOwned { removed: None, ..check.source.clone() }))
        .collect();
    if !there.is_empty() {
        note(there);
    }
    note(lost.iter().map(|check| (check.entry, check.source.clone())).collect());
}

/// What makes the lanes that the checks of a project read, by check, as it says before an undo or a redo.
pub(crate) struct Before(BTreeMap<EntryRef, (TrackId, CheckSourceOwned)>);

impl Before {
    /// What the project of `session` says now.
    pub(crate) fn of(session: &Session) -> Self {
        let entries = session.tapes().entries().into_iter();
        Self(entries.filter_map(|entry| Some((entry.id, (entry.on?, entry.source?)))).collect())
    }

    /// Brings back the lanes whose removal was taken back since, their checks with them, for `actor` on `caller`. After a
    /// redo it removes those whose removal was done again; an undo that brings an old note back removes nothing.
    pub(crate) fn settle(self, process: &Arc<Process>, session: &Arc<Session>, (actor, caller, is_redo): (ActorId, Connection, bool)) {
        let now = Self::of(session).0;
        let mut back = Vec::new();
        for (entry, (lane, source)) in &self.0 {
            let Some((_, after)) = now.get(entry) else { continue };
            match (source.removed, after.removed) {
                // as it was when it was removed, which may be with other settings than the check was put on
                (Some(_), None) => {
                    let known = known_analyses(process, session);
                    if let Err(error) = lineage::restore((session, actor), &known, (*lane, source)) {
                        not_done(&error);
                    }
                    back.push(*entry);
                }
                (None, Some(step)) if is_redo => remove_again(process, session, (*lane, after, step)),
                _ => {}
            }
        }
        if back.is_empty() {
            return;
        }
        if let Err(error) = run_checks_again(process, session, (caller, &back)) {
            not_done(&error);
        }
    }
}

/// Removes the lane that step `step` of `source`, which leads to `lane`, makes.
fn remove_again(process: &Arc<Process>, session: &Session, (lane, source, step): (TrackId, &CheckSourceOwned, u32)) {
    let Ok(step) = usize::try_from(step) else { return };
    let track = made_by(source, lane, step);
    // several checks may read one lane: the first of them removed it
    let Some((input, kind, at)) = lineage::named(&known_analyses(process, session), track) else {
        return;
    };
    if let Err(error) = crate::known_analyses::drop_lane(session, (input, kind, at)) {
        not_done(&error);
    }
}

fn has_lane_checks(session: &Session) -> bool {
    session.tapes().entries().iter().any(|entry| entry.source.is_some())
}

/// What the checks of a lane needed was not done because of `why`.
fn not_done(why: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "checks.lane_not_followed",
        "the checks of a lane do not follow it: {why}",
        why: str = logweaver_marks::Text::format(format_args!("{why}")).as_str()
    );
}

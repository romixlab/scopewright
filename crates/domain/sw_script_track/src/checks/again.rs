//! The checks that follow the lane they read: an analysis computed again or with other settings starts them again (SCR-13).

use super::lane::LaneRead;
use super::{checks, lanes_of, queue};
use crate::list::{Held, held};
use crate::stage::TrackHost;
use std::sync::Arc;
use sw_actors::Connection;
use sw_api_types::{EntryRef, TrackId};
use sw_items::check_source::{CheckSourceOwned, made_by};
use sw_scripts::ScriptedSession as _;
use sw_session_api::ChangeKind;
use wire_weaver::call::Error;

/// A check that reads the lane of an analysis.
#[derive(Debug, Clone)]
pub struct LaneCheck {
    /// Its entry.
    pub entry: EntryRef,
    /// What makes its lane now; the step that was asked for stands as the removed one.
    pub source: CheckSourceOwned,
    /// Whether the project says that a step was removed: it came back by another way than undo.
    pub was_removed: bool,
}

/// The checks of `session` whose lane is there and is computed through one of `tracks`.
pub fn reading<H: TrackHost>(host: &Arc<H>, session: &H::Session, tracks: &[TrackId]) -> Vec<LaneCheck> {
    let held: Vec<_> = held::<H>(session).into_iter().filter(Held::is_on_lane).collect();
    if held.is_empty() {
        return Vec::new();
    }
    let computed = host.computed(session);
    let reads = |held: &Held| {
        let (lane, on) = (LaneRead::of(held, &computed)?, held.shown.on?);
        let source = &lane.now()?.source;
        let step = (0..source.steps.len()).find(|step| tracks.contains(&made_by(source, on, *step)))?;
        Some(LaneCheck {
            entry: held.shown.id,
            source: CheckSourceOwned { removed: u32::try_from(step).ok(), ..source.clone() },
            was_removed: lane.was_removed(),
        })
    };
    held.iter().filter_map(reads).collect()
}

/// Runs the checks of `session` that read one of `tracks` again for `by`, those that are on and have run before, once the
/// lanes are computed.
///
/// # Errors
///
/// The task that starts the checks did not start.
pub fn follow<H: TrackHost>(host: &Arc<H>, session: &H::Session, (by, tracks): (Connection, &[TrackId])) -> Result<(), Error> {
    let reading = reading(host, session, tracks);
    if reading.is_empty() {
        return Ok(());
    }
    let started = host.tracks().of(session.key()).checks.started();
    let ran = lanes_of(&checks(host, session), &started, &host.analysed(session).lanes);
    let entries: Vec<_> = reading
        .iter()
        .filter(|check| check.was_removed || ran.contains_key(&check.entry))
        .map(|check| check.entry)
        .collect();
    run_again(host, session, (by, &entries))
}

/// Runs the checks `entries` of `session` for `by`, those that are on, once their lanes are computed.
///
/// # Errors
///
/// The task that starts the checks did not start.
pub fn run_again<H: TrackHost>(host: &Arc<H>, session: &H::Session, (by, entries): (Connection, &[EntryRef])) -> Result<(), Error> {
    let all = checks(host, session);
    let asked = all.iter().filter(|check| check.may_run() && entries.contains(&check.entry));
    let queued = queue(host, session.key(), (asked.map(|check| check.entry), by));
    session.note(ChangeKind::Scripts);
    queued
}

//! Where a result's data is written and when a save keeps it (TL-230, TL-242).

use super::{Kind, store_now};
use crate::work::{Host, Reply, bounded, locked};
use sw_api_types::{RunId, TrackRef};
use sw_capture::Captures;
use sw_capture::eventfull_store::{MEMORY_BYTES_MIN, Storage, UnsavedRuns};
use sw_session_api::SessionError;
use sw_settings::{AnalysisSettings, Bytes, SaveData};
use wire_weaver::call::CallError;
use ww_api::ww_error::{CommonErrorOwned, DetailOwned};

/// Where the result of `kind` over `input` is written: into the project when its setting always saves it and its input
/// is saved, else into RAM as an unsaved run, bounded by the session's memory. A saved run may not read an unsaved one.
pub(super) fn storage<H: Host, S>(kind: &Kind<S>, session: &H, captures: &Captures, input: TrackRef) -> Storage {
    let store = captures.store();
    if (kind.save)(&session.analysis()) == SaveData::Always && !store.is_unsaved(input.run) {
        return Storage::Saved;
    }
    unsaved(session, captures)
}

/// The storage of an unsaved run: RAM, bounded by the session's memory.
pub(crate) fn unsaved<H: Host>(session: &H, captures: &Captures) -> Storage {
    bound_unsaved(captures, session.memory_max());
    Storage::Unsaved { bytes_max: unsaved_max(session.memory_max()) }
}

/// The bytes an unsaved result may hold in a session of `memory_max`, and all of them together.
fn unsaved_max(memory_max: Bytes) -> u64 {
    memory_max.get().max(MEMORY_BYTES_MIN)
}

/// Bounds the unsaved results of `captures` by `memory_max`, each and all together: past it their oldest data goes.
pub fn bound_unsaved(captures: &Captures, memory_max: Bytes) {
    let store = captures.store();
    let max = unsaved_max(memory_max);
    let runs = store.unsaved_runs();
    let total = store.set_unsaved_total_bytes_max(max);
    let each = runs.into_iter().map(|run| store.set_unsaved_bytes_max(run, max));
    if let Some(Err(error)) = core::iter::once(total).chain(each).find(Result::is_err) {
        logweaver_marks::warn!(
            name: "analysis.not_bounded",
            "the unsaved results were not bounded: {error}",
            error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
        );
    }
}

/// Holds in `captures` the unsaved results `taken` off the store the project lay in before, bounded by `memory_max`: they
/// show on as they did, under the same runs. When the store refuses them they are lost, and [crate::recipes::resume]
/// computes them again.
pub fn adopt_unsaved(captures: &Captures, taken: UnsavedRuns, memory_max: Bytes) {
    bound_unsaved(captures, memory_max);
    if let Err(error) = captures.store().adopt_unsaved(taken) {
        logweaver_marks::warn!(
            name: "analysis.not_moved",
            "the unsaved results did not move to the project's new file: {error}",
            error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
        );
    }
}

/// Saves into the project each unsaved result of `kind` whose job ended and whose setting in `settings` keeps it at its
/// size now, or that the person kept (TL-242). One whose bound dropped data is left to be computed again whole, as is
/// one the store refuses to save: a memory store not spilled has no folder for it (TL-230). Whether it saved any.
pub(crate) fn keep<H: Host, S>(kind: &Kind<S>, session: &H, settings: &AnalysisSettings) -> bool {
    let save = (kind.save)(settings);
    let (store, captures) = store_now(session);
    let runs: Vec<(RunId, bool)> = {
        let mut list = locked((kind.results)(session.work()));
        let entries = list.of(kind, (store, &captures));
        entries
            .iter()
            .filter(|entry| entry.running.is_none())
            .map(|entry| (entry.output.run, entry.kept))
            .collect()
    };
    let store = captures.store();
    let mut saved = false;
    for (run, by_person) in runs.into_iter().filter(|(run, _)| store.is_unsaved(*run)) {
        let held = store.unsaved_held(run);
        let kept = held.map(|held| held.dropped_pieces == 0 && (by_person || save.keeps(Bytes::new(held.bytes))));
        match kept.and_then(|kept| if kept { store.save_run(run).map(|_| true) } else { Ok(false) }) {
            Ok(kept) => saved |= kept,
            Err(error) => logweaver_marks::warn!(
                name: "analysis.not_kept",
                "a result of {job} was not saved: {error}",
                job: str = kind.path,
                error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
            ),
        }
    }
    saved
}

/// Saves the result lane of `output`'s track, each part of it (TL-244), into the project of `session` from now on,
/// whatever the setting of `kind` says (TL-242): `None` when no result of `kind` is written to that track. In a store
/// in RAM alone each part is marked, and the Save As that gives the store its folder saves it. Refused for a part some
/// of whose data its RAM bound let go, and when the store refuses the save.
pub(crate) fn keep_one<H: Host, S>(kind: &Kind<S>, session: &H, output: TrackRef) -> Option<Reply<()>> {
    let (store, captures) = store_now(session);
    let in_ram = captures.held().is_some() && !spilled(&captures);
    let runs: Vec<RunId> = {
        let mut list = locked((kind.results)(session.work()));
        let parts = list.of(kind, (store, &captures)).iter_mut().filter(|e| e.output.track == output.track);
        parts
            .map(|e| {
                e.kept |= in_ram;
                e.output.run
            })
            .collect()
    };
    if runs.is_empty() {
        return None;
    }
    let store = captures.store();
    let kept: Vec<Reply<()>> = runs
        .into_iter()
        .filter(|run| store.is_unsaved(*run))
        .map(|run| {
            let saved = store.unsaved_held(run).and_then(|held| {
                if held.dropped_pieces > 0 {
                    return Ok(Err(not_kept("part of it was let go past its RAM bound; it is computed again on open")));
                }
                if in_ram {
                    return Ok(Ok(()));
                }
                store.save_run(run).map(|_| Ok(()))
            });
            saved.unwrap_or_else(|error| Err(not_kept(&format!("{error}"))))
        })
        .collect();
    Some(kept.into_iter().find(Result::is_err).unwrap_or(Ok(())))
}

/// Whether `captures` was spilled to a folder, where its store can save a result.
#[cfg(not(target_arch = "wasm32"))]
fn spilled(captures: &Captures) -> bool {
    captures.spilled_to().is_some()
}

/// On the web a store never spills.
#[cfg(target_arch = "wasm32")]
fn spilled(_captures: &Captures) -> bool {
    false
}

/// The answer to a keep the session cannot do, for `reason`.
fn not_kept(reason: &str) -> CallError<SessionError> {
    let reason = DetailOwned::Text(bounded(reason));
    CallError::Common(CommonErrorOwned::WrongState { reason }.into())
}

//! Where a result's data is written and when a save keeps it (TL-230, TL-242).

use super::{Kind, store_now};
use crate::work::{Host, Reply, bounded, locked};
use sw_api_types::{RunId, TrackRef};
use sw_capture::Captures;
use sw_capture::eventfull_store::{MEMORY_BYTES_MIN, Storage};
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

/// Saves into the project each unsaved result of `kind` whose job ended and whose setting in `settings` keeps it at its
/// size now. One whose bound dropped data is left to be computed again whole, as is one the store refuses to save: in
/// a memory or spilled store eventfull refuses it (TL-230).
pub(crate) fn keep<H: Host, S>(kind: &Kind<S>, session: &H, settings: &AnalysisSettings) {
    let save = (kind.save)(settings);
    let (store, captures) = store_now(session);
    let runs: Vec<RunId> = {
        let mut list = locked((kind.results)(session.work()));
        let entries = list.of(kind, (store, &captures));
        entries.iter().filter(|entry| entry.running.is_none()).map(|entry| entry.output.run).collect()
    };
    let store = captures.store();
    for run in runs.into_iter().filter(|run| store.is_unsaved(*run)) {
        let kept = store.unsaved_held(run).map(|held| held.dropped_pieces == 0 && save.keeps(Bytes::new(held.bytes)));
        if let Err(error) = kept.and_then(|kept| if kept { store.save_run(run).map(drop) } else { Ok(()) }) {
            logweaver_marks::warn!(
                name: "analysis.not_kept",
                "a result of {job} was not saved: {error}",
                job: str = kind.path,
                error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
            );
        }
    }
}

/// Saves result `output` of `kind` into the project of `session` from now on, whatever its setting says (TL-242):
/// `None` when no result of `kind` is written to `output`. Refused for a result some of whose data its RAM bound let
/// go, and when the store refuses the save.
pub(crate) fn keep_one<H: Host, S>(kind: &Kind<S>, session: &H, output: TrackRef) -> Option<Reply<()>> {
    let (store, captures) = store_now(session);
    let found = locked((kind.results)(session.work()))
        .of(kind, (store, &captures))
        .iter()
        .any(|e| e.output == output);
    if !found {
        return None;
    }
    let store = captures.store();
    if !store.is_unsaved(output.run) {
        return Some(Ok(()));
    }
    let saved = store.unsaved_held(output.run).and_then(|held| {
        if held.dropped_pieces > 0 {
            return Ok(Err(not_kept("part of it was let go past its RAM bound; it is computed again on open")));
        }
        store.save_run(output.run).map(|_| Ok(()))
    });
    Some(saved.unwrap_or_else(|error| Err(not_kept(&format!("{error}")))))
}

/// The answer to a keep the session cannot do, for `reason`.
fn not_kept(reason: &str) -> CallError<SessionError> {
    let reason = DetailOwned::Text(bounded(reason));
    CallError::Common(CommonErrorOwned::WrongState { reason }.into())
}

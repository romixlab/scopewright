//! What a track is called in the session's own words.

use sw_api_types::TrackId;
use sw_capture::eventfull_store::{Store, describe};
use sw_commands::Commands;

/// What `track`'s submenu under Analyse span says: its label, and the file of its first run where it has one.
pub(crate) fn track_name(commands: &Commands, store: &Store, track: TrackId) -> String {
    let label = track_label(store, track);
    match sw_jobs::runs_over(store, track).first().and_then(|run| commands.file_of(*run)) {
        Some(file) => format!("{label} · {file}"),
        None => label,
    }
}

/// What the first run of `track` calls it.
pub(crate) fn track_label(store: &Store, track: TrackId) -> String {
    let def = |run| {
        store
            .described(run)
            .ok()?
            .tracks
            .values()
            .find(|def| describe::track_def_id(def) == track)
            .map(|def| def.label.clone())
    };
    let run = sw_jobs::runs_over(store, track).into_iter().next();
    run.and_then(def).unwrap_or_else(|| format!("track {:#x}", track.0))
}

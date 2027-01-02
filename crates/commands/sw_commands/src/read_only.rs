//! A session that follows a project another process writes (PLAT-8): the gate refuses every call that would change
//! its data, so its tab reads it as it grows and changes nothing. The store reads on as the file grows; the follower
//! reads the tapes again and tells the session's feed what grew.

#[cfg(not(target_arch = "wasm32"))]
use crate::state::Session;
#[cfg(not(target_arch = "wasm32"))]
use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Arc, Weak};
#[cfg(not(target_arch = "wasm32"))]
use sw_api_types::{RunId, SessionTime, TimeRange, TrackId, TrackRef};
#[cfg(not(target_arch = "wasm32"))]
use sw_capture::eventfull_store::Change;
#[cfg(not(target_arch = "wasm32"))]
use sw_reader::Grown;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_api::ChangeKind;
#[cfg(not(target_arch = "wasm32"))]
use ww_si::{Count, Nanos};

/// Why a change of a read-only session is refused.
pub(crate) const REFUSED: &str = "the project is open read-only: another process writes it";

/// The calls of the session area that change no session's data: they make, bind, keep a tab, end, stop or compare.
const SESSION_KEEPS: [&str; 8] = [
    "attach",
    "tab",
    "new",
    "open",
    "project.close",
    "project.discard_and_close",
    "jobs.cancel",
    "compare",
];

/// The calls of the view area that move the view of the caller, not the data.
const VIEW_KEEPS: [&str; 10] = [
    "select",
    "set_cursor",
    "show",
    "follow",
    "pause_follow",
    "point",
    "play_stretch",
    "jump_stretch",
    "silence",
    "solo",
];

/// The calls of the data area that change nothing in the project: they look, or write outside it.
const DATA_KEEPS: [&str; 10] = [
    "search_files",
    "open",
    "plot",
    "take_out",
    "keep_on_pc",
    "attach",
    "detach",
    "open_outside",
    "rename_on_pc",
    "remove_on_pc",
];

/// Whether the gate refuses the call at `path` on a read-only session: one that is no read and changes the session's
/// data, or an `acting` device call whose act the session would write.
pub(crate) fn refuses(path: &str, read: bool, acting: bool) -> bool {
    if acting {
        return true;
    }
    if read {
        return false;
    }
    // a step tried keeps nothing
    match path.split_once('.') {
        Some(("session", call)) => !SESSION_KEEPS.contains(&call),
        Some(("view", call)) => !VIEW_KEEPS.contains(&call),
        Some(("data", call)) => !DATA_KEEPS.contains(&call) && !call.starts_with("steps."),
        Some(("capture", _)) => true,
        _ => false,
    }
}

/// The name of the follower's task.
#[cfg(not(target_arch = "wasm32"))]
const FOLLOWER: &str = "sw-session-follower";

/// Most tracks whose item count the follower keeps: one past it counts all its items as added.
#[cfg(not(target_arch = "wasm32"))]
const TRACKS_FOLLOWED_MAX: usize = 4096;

/// Follows the project of the read-only `session` as another process writes it, until the session is gone.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn follow(session: &Arc<Session>) {
    let work = follower(Arc::downgrade(session));
    if let Err(error) = session.tasks.spawn(FOLLOWER, Box::pin(work)) {
        crate::marks::project_failed("followed", &error);
    }
}

/// Waits for each change of the session's store and tells the session, until the session is gone or writes a
/// project of its own after a close; see the module. One subscription wakes it, the other lists what changed.
#[cfg(not(target_arch = "wasm32"))]
async fn follower(session: Weak<Session>) {
    let Some((mut wake, mut news)) = session.upgrade().map(|held| {
        let store = held.tapes().captures().store().clone();
        (store.subscribe(), store.subscribe())
    }) else {
        return;
    };
    let mut counts = BTreeMap::new();
    loop {
        std::future::poll_fn(|cx| wake.poll_changed(cx).map(drop)).await;
        let Some(held) = session.upgrade().filter(|held| held.read_only()) else {
            return;
        };
        took(&held, &news.take(), &mut counts);
    }
}

/// Tells `session` what `changes` of its store brought: after a run or a call the tapes are read again and every
/// reader reads everything again, as the call may be any put; then the items each track grew by, counted from
/// `counts`.
#[cfg(not(target_arch = "wasm32"))]
fn took(session: &Session, changes: &[Change], counts: &mut BTreeMap<(RunId, TrackId), u64>) {
    if changes.iter().any(|change| !matches!(change, Change::Track { .. })) {
        if let Err(error) = session.tapes().reread() {
            crate::marks::project_failed("followed", &error);
        }
        session.note(ChangeKind::Gap);
    }
    let grown: Vec<TrackRef> = changes
        .iter()
        .filter_map(|change| match change {
            Change::Track { run, track, .. } => Some(TrackRef { run: *run, track: *track }),
            _ => None,
        })
        .collect();
    if grown.is_empty() {
        return;
    }
    let tapes = session.tapes();
    let store = tapes.captures().store();
    let Ok(snapshot) = store.snapshot() else { return };
    let everywhere = TimeRange {
        start: SessionTime::new(Nanos::new(i64::MIN)),
        end: SessionTime::new(Nanos::new(i64::MAX)),
    };
    for track in grown {
        let Some(run) = snapshot.runs.get(&track.run) else { continue };
        let Ok(now) = Grown::of(run, track.track, store.cache()) else {
            continue;
        };
        let key = (track.run, track.track);
        let before = counts.get(&key).copied().unwrap_or(0);
        if counts.len() < TRACKS_FOLLOWED_MAX || counts.contains_key(&key) {
            counts.insert(key, now.items.get());
        }
        let added = u32::try_from(now.items.get().saturating_sub(before)).unwrap_or(u32::MAX);
        session.note(ChangeKind::Items { track, range: everywhere, added: Count::new(added) });
    }
}

#[cfg(test)]
mod tests {
    use super::refuses;

    #[test]
    fn a_read_only_session_refuses_changes_and_keeps_moves() {
        assert!(refuses("view.mark", false, false), "a marker is a change");
        assert!(refuses("session.threads.comment", false, false));
        assert!(refuses("capture.record", false, false));
        assert!(refuses("pw0.gpio.set", false, true), "an act the session would write");
        assert!(!refuses("session.project.close", false, false), "a close ends it");
        assert!(!refuses("session.attach", false, false));
        assert!(!refuses("view.set_cursor", false, false), "the view moves, the data stays");
        assert!(!refuses("session.tapes.list", true, false), "a read");
        assert!(!refuses("actors.grant", false, false), "the process, not the session");
    }
}

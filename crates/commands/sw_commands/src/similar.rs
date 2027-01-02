//! Similar sessions (PLAT-8): two sessions are similar when they hold the same set of device and file track keys,
//! the Who tracks aside. The window opens a project similar to an open one by the setting `projects.similar_opens`.

use crate::process::Process;
use crate::state::Session;
use std::collections::BTreeSet;
use sw_api_types::{RunId, SessionId};
use sw_capture::eventfull_store::Store;
use sw_items::act::WHO_LABEL;
use sw_session::Tape;
use sw_session_api::SessionError;
use wire_weaver::call::{CallError, Error};
use ww_tape::{TrackDefOwned, TrackKey};

/// The dimensions that make a track a device's or a file's.
const SOURCES: &[&str] = &[
    sw_capture::DEVICE_DIMENSION,
    #[cfg(not(target_arch = "wasm32"))]
    sw_sound::FILE,
];

/// The device and file track keys of a session.
pub(crate) type Keys = BTreeSet<TrackKey>;

/// The other open sessions similar to `session`, oldest first.
pub(crate) fn to(process: &Process, session: &Session) -> Result<Vec<SessionId>, CallError<SessionError>> {
    let keys = keys_of(session)?;
    let mut similar = Vec::new();
    for other in process.sessions().into_iter().filter(|other| other.id != session.id) {
        if alike(&keys, &keys_of(&other)?) {
            similar.push(other.id);
        }
    }
    Ok(similar)
}

/// Whether sessions holding `a` and `b` are similar: the same keys, and some.
pub(crate) fn alike(a: &Keys, b: &Keys) -> bool {
    !a.is_empty() && a == b
}

/// Whether `def` is a device's or a file's track, not a Who track.
fn counts(def: &TrackDefOwned) -> bool {
    def.label != WHO_LABEL && def.dimensions.iter().any(|dimension| SOURCES.contains(&dimension.name.as_str()))
}

/// The device and file track keys of every run of `session`'s tapes.
fn keys_of(session: &Session) -> Result<Keys, CallError<SessionError>> {
    let tapes = session.tapes();
    let store = tapes.captures().store();
    let mut keys = Keys::new();
    for run in tapes.list().iter().flat_map(Tape::runs) {
        keys.extend(described(store, run.id())?);
    }
    Ok(keys)
}

/// The device and file track keys of `run`.
fn described(store: &Store, run: RunId) -> Result<Vec<TrackKey>, CallError<SessionError>> {
    let described = store
        .described(run)
        .map_err(|error| Error::internal(format!("a run's tracks do not read: {error}")))?;
    Ok(described.tracks.values().filter(|def| counts(def)).map(|def| def.key).collect())
}

#[cfg(test)]
mod tests {
    use super::{Keys, alike};
    use ww_tape::TrackKey;

    fn keys(of: &[u64]) -> Keys {
        of.iter().copied().map(TrackKey::new).collect()
    }

    #[test]
    fn the_same_keys_are_similar_and_none_are_not() {
        assert!(alike(&keys(&[1, 2]), &keys(&[2, 1])), "the same set");
        assert!(!alike(&keys(&[1, 2]), &keys(&[1])), "one track more");
        assert!(!alike(&keys(&[1]), &keys(&[3])), "another device");
        assert!(!alike(&keys(&[]), &keys(&[])), "two empty sessions compare nothing");
    }
}

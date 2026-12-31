//! The texts tried on lanes while a person types them: they are judged and drawn like kept ones, but no project holds them.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use sw_api_types::{SessionId, TrackId};
use sw_looks::Wakes;
use sw_session_host::lock::locked;

/// What may change the filters of a project, and who is told of it.
#[derive(Default)]
pub(crate) struct Changes {
    /// Counts the changes.
    revision: AtomicU64,
    /// Counts the tries: one that is over must not end the one after it.
    tries: AtomicU64,
    /// The text tried on a lane, with the number of its try.
    tried: Mutex<HashMap<(SessionId, TrackId), (u64, String)>>,
    pub(crate) wakes: Arc<Wakes>,
}

impl Changes {
    pub(crate) fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    pub(crate) fn moved(&self) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        self.wakes.wake();
    }

    /// Puts the texts tried in `session` in place of those `kept`, up to `lanes_max` lanes.
    pub(crate) fn put_tried(&self, session: SessionId, kept: &mut BTreeMap<TrackId, String>, lanes_max: usize) {
        for ((_, track), (_, text)) in locked(&self.tried).iter().filter(|((of, _), _)| *of == session) {
            if kept.len() < lanes_max || kept.contains_key(track) {
                kept.insert(*track, text.clone());
            }
        }
    }
}

/// A text tried on a lane. The lane shows it in place of the filter its project keeps, until this is dropped.
#[must_use = "the lane goes back to its kept filter as this is dropped"]
pub struct TriedFilter {
    changes: Arc<Changes>,
    lane: (SessionId, TrackId),
    number: u64,
}

impl TriedFilter {
    pub(crate) fn new(changes: &Arc<Changes>, lane: (SessionId, TrackId), text: String) -> Self {
        let number = changes.tries.fetch_add(1, Ordering::Relaxed);
        locked(&changes.tried).insert(lane, (number, text));
        changes.moved();
        Self { changes: Arc::clone(changes), lane, number }
    }
}

impl Drop for TriedFilter {
    fn drop(&mut self) {
        let mut tried = locked(&self.changes.tried);
        // a later try of the lane goes on
        if tried.get(&self.lane).is_some_and(|(number, _)| *number == self.number) {
            tried.remove(&self.lane);
        }
        drop(tried);
        self.changes.moved();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LANE: (SessionId, TrackId) = (SessionId(1), TrackId(1));

    fn shown(changes: &Changes, kept: &[(TrackId, &str)], lanes_max: usize) -> Vec<String> {
        let mut kept = kept.iter().map(|(track, text)| (*track, (*text).to_owned())).collect();
        changes.put_tried(LANE.0, &mut kept, lanes_max);
        kept.into_values().collect()
    }

    #[test]
    fn a_tried_text_shows_until_it_is_dropped() {
        let changes = Arc::new(Changes::default());
        let first = TriedFilter::new(&changes, LANE, "udp".to_owned());
        assert_eq!(shown(&changes, &[(LANE.1, "tcp")], 8), ["udp"]);
        let second = TriedFilter::new(&changes, LANE, "arp".to_owned());
        drop(first);
        assert_eq!(shown(&changes, &[(LANE.1, "tcp")], 8), ["arp"], "the end of the one before leaves it");
        let before = changes.revision();
        drop(second);
        assert_eq!(shown(&changes, &[(LANE.1, "tcp")], 8), ["tcp"]);
        assert_ne!(changes.revision(), before, "the lanes look again");
    }

    #[test]
    fn a_tried_text_takes_no_lane_from_a_kept_one() {
        let changes = Arc::new(Changes::default());
        let _tried = TriedFilter::new(&changes, LANE, "udp".to_owned());
        assert_eq!(shown(&changes, &[(TrackId(2), "tcp")], 1), ["tcp"]);
        assert_eq!(shown(&changes, &[(TrackId(2), "tcp")], 2).len(), 2);
    }
}

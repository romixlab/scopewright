//! The name of a lane, made in one place (TL-7): the timeline's head, the list of tracks, a picture, a link and an
//! export call a track the same.

use crate::Captures;
use core::fmt;
use eventfull_core::TrackId;
use eventfull_store::describe::track_def_id;
use eventfull_store::{Catalogue, Described, Store, StoreError, Subscription, TrackFacts, Tracks};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};
use ww_tape::TrackDefOwned;

/// The lanes of a store as of the last look, kept up by what changed since.
#[derive(Clone)]
pub(crate) struct Lanes(Arc<Mutex<Watched>>);

struct Watched {
    catalogue: Catalogue,
    changed: Subscription,
}

impl fmt::Debug for Lanes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lanes").finish_non_exhaustive()
    }
}

impl Lanes {
    pub(crate) fn of(store: &Store) -> Self {
        let watched = Watched { catalogue: Catalogue::new(), changed: store.subscribe() };
        Self(Arc::new(Mutex::new(watched)))
    }
}

impl Captures {
    /// What the timeline knows of every track it shows or that is written now; `display` is the name of its lane.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store does not read.
    pub fn lanes(&self) -> Result<Arc<Tracks>, StoreError> {
        // a panic inside leaves a catalogue that is only behind: made anew then
        let mut watched = self.lanes.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Watched { catalogue, changed } = &mut *watched;
        let changes = changed.take();
        if let Err(error) = catalogue.refresh(self.store(), &changes) {
            // the changes taken are lost to this catalogue
            *catalogue = Catalogue::new();
            return Err(error);
        }
        Ok(Arc::clone(catalogue.tracks()))
    }

    /// The name of the lane of `track`: its label, with what tells it from other lanes of that label, such as
    /// `Sound (file=ice.wav)`, or from the tracks of its run that no lane shows ([TrackNames]). `None` for a track no lane shows.
    pub fn lane_name(&self, track: TrackId) -> Option<String> {
        let lanes = self.lanes().ok()?;
        let lane = lanes.get(track)?;
        if is_told_apart(lane) || lane.dimensions.is_empty() {
            return Some(lane.display.clone());
        }
        let described = self.store().described(lane.run).ok();
        let named = described.and_then(|run| Some(TrackNames::of(&run).name(Some(lane), run.track_by_id(track)?)));
        Some(named.unwrap_or_else(|| lane.display.clone()))
    }
}

/// What the tracks of one run are called. A track goes by the name of its lane. The timeline tells lanes apart, so one that no
/// lane shows, or whose lane is the only one of its label, would have the bare label of several tracks: it is told from the
/// others of its run here, `Network (output=vlan)`.
pub struct TrackNames<'d> {
    /// The tracks of each label, without those that eventfull wrote about them.
    alike: BTreeMap<&'d str, Vec<&'d TrackDefOwned>>,
}

impl<'d> TrackNames<'d> {
    /// Those of the run that `described` tells.
    pub fn of(described: &'d Described) -> Self {
        let own: BTreeSet<TrackId> = described.own_tracks().collect();
        let mut alike: BTreeMap<&str, Vec<&TrackDefOwned>> = BTreeMap::new();
        for def in described.tracks.values().filter(|def| !own.contains(&track_def_id(def))) {
            alike.entry(def.label.as_str()).or_default().push(def);
        }
        Self { alike }
    }

    /// The name of the track `def` of the run, whose lane is `lane`; `None` where no lane shows it.
    pub fn name(&self, lane: Option<&TrackFacts>, def: &TrackDefOwned) -> String {
        if let Some(lane) = lane.filter(|lane| is_told_apart(lane)) {
            return lane.display.clone();
        }
        let told = self.told_by(def);
        if told.is_empty() {
            return lane.map_or_else(|| def.label.clone(), |lane| lane.display.clone());
        }
        format!("{} ({})", def.label, told.join(", "))
    }

    /// The dimensions of `def` that another track of its label has not, or has with another value, as the timeline writes them.
    fn told_by(&self, def: &TrackDefOwned) -> Vec<String> {
        let alike = self.alike.get(def.label.as_str()).map_or(&[][..], Vec::as_slice);
        let tells = |name: &str, value: &str| {
            let has = |other: &&TrackDefOwned| other.dimensions.iter().any(|its| its.name == name && its.value == value);
            // the key of an input is a number that says nothing to a person
            !value.starts_with("key 0x") && !alike.iter().all(has)
        };
        let told = def.dimensions.iter().filter(|its| tells(&its.name, &its.value));
        told.map(|its| format!("{}={}", its.name.trim_start_matches("input."), its.value)).collect()
    }
}

/// Whether the name of `lane` says more than its label.
fn is_told_apart(lane: &TrackFacts) -> bool {
    lane.display != lane.label
}

#[cfg(test)]
mod tests {
    use crate::{Captures, EventsTrack, Tick, TickSpan, TrackHints};
    use sw_session_clock::SessionClock;

    /// Of three outputs with one label the timeline shows one, or two: each is called by its output all the same.
    #[test]
    fn a_track_is_told_from_those_that_no_lane_shows() {
        let captures = Captures::in_memory(SessionClock::new([7; 16], Tick(0))).expect("a store in memory");
        let mut capture = captures.keeping_back().begin(1).expect("a run");
        let tracks = ["tcp", "udp", "vlan"].map(|output| {
            let shape = EventsTrack {
                label: "Network",
                dimensions: &[("decoder", "decoder-1"), ("output", output)],
                item_crate: sw_items::ITEMS_VERSION,
                item_path: "Text",
                item_wire: sw_items::WIRE,
                spans: false,
            };
            capture.add_events(&shape, TrackHints::default()).expect("a track").0
        });
        let run = capture.id();
        capture.close().expect("closed");
        let described = captures.store().described(run).expect("described");
        let names = || {
            let lanes = captures.lanes().expect("the lanes");
            let names = super::TrackNames::of(&described);
            tracks.map(|track| names.name(lanes.get(track), described.track_by_id(track).expect("its track")))
        };
        let told = ["Network (output=tcp)", "Network (output=udp)", "Network (output=vlan)"];
        assert_eq!(names(), told, "no lane");
        for shown in 1..=2 {
            let span = TickSpan::new(Tick(0), Tick(10)).expect("a span");
            let [first, second, _] = tracks;
            let shows = if shown == 1 { vec![first] } else { vec![second] };
            captures.show_over(run, &shows, (captures.clock().key(), span)).expect("shown");
            assert_eq!(names(), told, "{shown} of them on the timeline");
            assert_eq!(captures.lane_name(first).as_deref(), Some(told[0]), "{shown} of them on the timeline");
        }
        assert_eq!(captures.lane_name(tracks[2]), None, "no lane shows it");
    }
}

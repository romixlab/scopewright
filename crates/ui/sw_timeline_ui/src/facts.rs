//! What each lane's head says on its facts line (TL-320): a result lane its settings, a lane of a type the app knows
//! what its items are, an imported sound what its file said. Any other lane keeps eventfull's own line, a series' rate
//! and channels or an item's type.

use eventfull_timeline::widget::{ComputedOver, HeadFact, HeadFacts, Timeline};
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_api::sw_api_types::eventfull_core::ItemsOwned;
use sw_capture::eventfull_store::{LaneTrack, Store, TrackFacts};
use sw_capture::{Tick, TickSpan};
use sw_describe::Describers;
use sw_jobs::heads::Head;

/// The dimension that names the bus a track's items are of.
const BUS_DIMENSION: &str = "bus";

/// The facts a timeline was given, so that only what changed is given again.
#[derive(Debug, Default)]
pub(crate) struct Facts {
    /// Tell what the items of each type are.
    describers: Arc<Describers>,
    /// The version of the tracks [Self::known] was read at.
    version: Option<u64>,
    /// What the lanes of the tracks say by their items.
    known: BTreeMap<LaneTrack, HeadFacts>,
    /// What the result lanes said when last given.
    results: Vec<Head>,
    /// What each lane's head was given.
    given: BTreeMap<LaneTrack, HeadFacts>,
}

impl Facts {
    /// The facts of a timeline whose items `describers` tell, none given yet.
    pub(crate) fn new(describers: Arc<Describers>) -> Self {
        Self { describers, ..Self::default() }
    }

    /// Gives `timeline`, over `store`, what its lanes say, `results` those of the result lanes, and the span a result
    /// lane covers alone, outside which it is drawn as not computed (TL-361); whether anything
    /// changed, so the next frame draws it.
    pub(crate) fn give(&mut self, timeline: &mut Timeline, store: &Store, results: &[Head]) -> bool {
        let version = timeline.tracks().version();
        if self.version == Some(version) && self.results == results {
            return false;
        }
        if self.version != Some(version) {
            self.version = Some(version);
            let tracks = timeline.tracks();
            // a graph of a number in the items says what eventfull knows of it
            self.known = tracks
                .stored_tracks()
                .filter_map(|track| Some((track.lane(), of(store, &self.describers, track)?)))
                .collect();
        }
        let computed = results.iter().filter_map(computed_over).collect();
        timeline.set_computed_over(computed);
        self.results = results.to_vec();
        let mut now = self.known.clone();
        now.extend(results.iter().map(|head| {
            let facts = HeadFacts {
                text: head.text.clone(),
                title: head.title.clone(),
                rows: rows(head.rows.iter().cloned()),
                note: head.note.clone(),
            };
            (LaneTrack::from(head.track), facts)
        }));
        let gone = self.given.keys().filter(|lane| !now.contains_key(lane));
        for lane in gone {
            timeline.set_head_facts(*lane, None);
        }
        for (lane, facts) in now.iter().filter(|(lane, facts)| self.given.get(lane) != Some(facts)) {
            timeline.set_head_facts(*lane, Some(facts.clone()));
        }
        let changed = now != self.given;
        self.given = now;
        changed
    }
}

/// The span the lane of `head` covers alone, with its words; `None` for one over its whole track.
fn computed_over(head: &Head) -> Option<(LaneTrack, ComputedOver)> {
    let (span, text) = head.over.as_ref()?;
    let span = TickSpan::new(Tick(span.start.raw()), Tick(span.end.raw()))?;
    Some((head.track.into(), ComputedOver { span, text: text.clone() }))
}

/// What the lane of `track` in `store` says by its items, told by `describers`, or by its file; none for a type the app
/// says nothing of.
fn of(store: &Store, describers: &Describers, track: &TrackFacts) -> Option<HeadFacts> {
    let described = store.described(track.run).ok()?;
    match &described.track_by_id(track.id)?.items {
        ItemsOwned::Numbers { .. } => {
            let source = sw_sound::source_of(described.run.as_ref()?)?;
            Some(HeadFacts {
                text: sw_sound::facts_text(&source),
                title: "Sound".to_owned(),
                rows: rows(sw_sound::source_text(&source).file),
                note: "As the file or the sound card said it.".to_owned(),
            })
        }
        ItemsOwned::ShrinkWrap(item) | ItemsOwned::WireWeaver { item: Some(item), .. } => {
            let holds = describers.of(item.krate.crate_id.as_str(), item.path.as_str())?.holds()?;
            let bus = track.dimensions.iter().find(|(name, _)| name == BUS_DIMENSION);
            let text = match bus.filter(|(_, bus)| !track.path.contains(bus)) {
                Some((_, bus)) => format!("{} · {bus}", holds.text),
                None => holds.text.to_owned(),
            };
            Some(HeadFacts { text, note: holds.hover.to_owned(), ..HeadFacts::default() })
        }
        _ => None,
    }
}

/// `named`, name and value each, as a card's rows.
fn rows(named: impl IntoIterator<Item = (String, String)>) -> Vec<HeadFact> {
    named.into_iter().map(|(name, value)| HeadFact { name, value, unit: String::new() }).collect()
}

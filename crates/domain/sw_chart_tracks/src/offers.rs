//! Which charts a track has, and why it lacks the others.

use crate::preset::Preset;
use crate::{ChartKind, Fields, NoChart, radio, timing};
use eventfull_core::TrackKindOwned;
use eventfull_store::Store;
use std::collections::BTreeSet;
use sw_api_types::{RunId, TrackId, TrackRef};
use ww_tape::{Ends, TrackDefOwned};

/// The kind of the chart tile in a layout.
pub const CHART_VIEW: &str = "chart";

/// A chart a track has, or lacks for a reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChartOffer {
    /// The kind of chart.
    pub kind: ChartKind,
    /// Why the track has none; `None`: it has one.
    pub off: Option<&'static str>,
}

/// Each kind of chart for `track` of `store`.
pub fn offers_of(store: &Store, track: TrackRef) -> Vec<ChartOffer> {
    let def = def_of(store, track);
    let off = |kind| {
        def.as_ref()
            .map_or(Some("The project no longer holds this lane."), |def| lacks(def, (kind, &Fields::Known)))
    };
    ChartKind::ALL.into_iter().map(|kind| ChartOffer { kind, off: off(kind) }).collect()
}

/// The lanes of `store` that have a chart, each by the recording that shows over the others, in order of track.
pub fn lanes_of(store: &Store) -> Vec<TrackRef> {
    let lanes = tracks_of(store).into_iter().filter_map(|track| lane_of(store, track));
    lanes.filter(|lane| offers_of(store, *lane).iter().any(|offer| offer.off.is_none())).collect()
}

/// The tracks of `store`, those still written too.
fn tracks_of(store: &Store) -> BTreeSet<TrackId> {
    let Ok(shown) = store.snapshot() else { return BTreeSet::new() };
    let written = shown.runs.keys().flat_map(|run| tracks_of_run(store, *run));
    shown.layers.keys().copied().chain(written).collect()
}

/// The lanes that `run` of `store` defines, of items and of samples.
fn tracks_of_run(store: &Store, run: RunId) -> Vec<TrackId> {
    let Ok(described) = store.described(run) else { return Vec::new() };
    let own: BTreeSet<TrackId> = described.own_tracks().collect();
    let tracks = described.tracks.values().map(eventfull_store::describe::track_def_id);
    tracks.filter(|track| !own.contains(track)).collect()
}

/// The recording a chart of the lane of `track` reads: the one that is written now, else the one that shows over the
/// others. `None` for a lane `store` lacks.
pub fn lane_of(store: &Store, track: TrackId) -> Option<TrackRef> {
    let shown = store.snapshot().ok()?;
    let written = shown.runs.keys().copied().find(|run| def_of(store, TrackRef { run: *run, track }).is_some());
    let run = written.or_else(|| store.stack(track).last().map(|top| top.run))?;
    Some(TrackRef { run, track })
}

/// The lanes that can be the clock line of an eye of `signal`: those of its recording and its clock that have edges.
pub fn clocks_of(store: &Store, signal: TrackRef) -> Vec<TrackRef> {
    let Some(own) = def_of(store, signal) else { return Vec::new() };
    let of_run = tracks_of_run(store, signal.run).into_iter().filter(|track| *track != signal.track);
    let lanes = of_run.map(|track| TrackRef { run: signal.run, track });
    let has_edges = |lane: &TrackRef| {
        let def = def_of(store, *lane);
        def.is_some_and(|def| def.clock == own.clock && timing::lacks(&def, ChartKind::EdgeTiming).is_none())
    };
    lanes.filter(has_edges).collect()
}

/// Whether the lane of `track` holds samples, not items.
pub fn holds_samples(store: &Store, track: TrackId) -> bool {
    let def = lane_of(store, track).and_then(|lane| def_of(store, lane));
    def.is_some_and(|def| matches!(def.kind, TrackKindOwned::Series(_)))
}

/// Whether the lane of `track` holds items, each with its own bytes; `None` for a lane `store` lacks.
pub fn holds_items(store: &Store, track: TrackId) -> Option<bool> {
    let def = def_of(store, lane_of(store, track)?)?;
    Some(matches!(def.kind, TrackKindOwned::Events(_)))
}

/// Whether `track` of `store`, read by `fields`, has a chart of `kind`.
///
/// # Errors
///
/// [NoChart] for a track that is not there or lacks what the chart needs.
pub fn shows(store: &Store, track: TrackRef, (kind, fields): (ChartKind, &Fields)) -> Result<(), NoChart> {
    let def = def_of(store, track).ok_or(NoChart::NoTrack)?;
    lacks(&def, (kind, fields)).map_or(Ok(()), |why| Err(NoChart::Lacks(kind, why)))
}

/// The definition of `track`.
pub(crate) fn def_of(store: &Store, track: TrackRef) -> Option<TrackDefOwned> {
    store.described(track.run).ok()?.track_by_id(track.track).cloned()
}

/// What `def` lacks for a chart of `kind`.
fn lacks(def: &TrackDefOwned, (kind, fields): (ChartKind, &Fields)) -> Option<&'static str> {
    if kind.is_of_file() {
        return Some("This chart is of a network. Open a Chart from the Views menu and choose its Touchstone file there.");
    }
    if kind.is_of_timing() {
        return timing::lacks(def, kind);
    }
    if kind.is_of_radio() {
        return radio::lacks(def, kind);
    }
    let TrackKindOwned::Events(events) = &def.kind else {
        return Some("This chart is of messages, and this lane holds samples: a decoder makes messages of them.");
    };
    if def.repeat.state().is_some() {
        return Some("This lane holds a state that lasts, not messages.");
    }
    let preset = match fields {
        Fields::Known => match Preset::of(def) {
            Some(preset) => Some(preset),
            None => return Some("Nothing says who sends these items. An agent can name the fields with charts.open."),
        },
        Fields::Preset(preset) => Some(*preset),
        Fields::Named { .. } => None,
    };
    match kind {
        ChartKind::AnswerTimes => preset.and_then(Preset::no_answers),
        ChartKind::BusLoad if events.ends == Ends::Instants => Some("These items are instants, and a load needs how long each takes."),
        _ => None,
    }
}

//! `session.analyses.start` of a heat map: the events of an events track counted per bin of a numeric field and per
//! window as a job (TL-264), such as CAN frames per ID.
//!
//! The job is one of the analyses (module `analysis`): a result per run of an events track, a part of its lane, its run
//! shown over its grid track, which the timeline draws as a heat-map lane, growing as windows close. A field of a
//! quantity type reads by the definition in the file; an older file leaves it out: [Host::snapshots] finds it then.

use crate::analysis::{self, Entry, Kind};
use crate::follow::FollowKind;
use crate::offer::Offer;
use crate::work::{Host, Reply};
use eventfull_histogram::{Producer, TILE_BINS_DEFAULT};
use std::sync::Arc;
use sw_analyses_api::{HEAT_MAP_BINS_MAX, HEAT_MAPS_MAX, HeatMapInfoOwned, HeatMapSettingsOwned, ResultLane};
use sw_api_types::{ActorId, RunId, TimeRange, TrackRef};
use sw_capture::TickSpan;
use sw_producers::heat_map::{HeatMap, HeatMapSettings};
use sw_session_api::JobId;
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::exact_units::Magnitude;

/// The id of Analyse ▸ Heat map.
pub const HEAT_MAP: &str = "analyse.heat_map";
/// What the ids of a heat-map lane's entries start with.
pub const PREFIX: &str = "heat_map.";
/// The id of Compute on a heat-map lane: the parts of the runs that wait (TL-244).
pub const COMPUTE: &str = "heat_map.compute";
/// The id of Remove on a heat-map lane.
pub const REMOVE: &str = "heat_map.remove";
/// The id of the entry that says what the heat map counts.
pub const COUNTS: &str = "heat_map.counts";
const _: () = assert!(HEAT_MAP_BINS_MAX == eventfull_histogram::BINS_MAX, "the wire's bins are the producer's");

/// The name of a heat-map job's task.
pub const TASK: &str = "sw-heat-map";

/// The heat-map analysis.
pub(crate) static KIND: Kind<HeatMapSettingsOwned> = Kind {
    path: "session.analyses.start",
    phase: "counting",
    task: TASK,
    producer: eventfull_histogram::PRODUCER,
    max: HEAT_MAPS_MAX,
    results: |work| &work.heat_maps,
    found: analysis::found::<HeatMap>,
    save: |settings| settings.heat_map.save,
    added: |settings| settings.heat_map.added,
    reads: |store, input| sw_producers::follow::follows(store, (input.run, input.track)),
    live: false,
};

/// Counts the events of lane `lane` of `input`'s track per bin and window with `settings` as jobs of `actor`, a part
/// per run on it (TL-244): the parts it lacks with its own settings, else every part anew. No lane: a new one beside
/// those the track has (TL-249), over `span` alone where one is given (TL-255). The job of `input`'s part.
// spirit-level: allow(near-duplicate-fns) a kind's own entry point: one call into analysis::lane::start, as rate's
pub fn start<H: Host>(
    session: (&Arc<H>, ActorId),
    (input, lane, span): (TrackRef, Option<ResultLane>, Option<TimeRange>),
    settings: HeatMapSettingsOwned,
) -> Reply<JobId> {
    analysis::lane::start(&KIND, session, (input, (lane, span), settings), crate::follow::part::<Producer, H>)
}

/// The session's heat maps, of its store now.
pub fn list<H: Host>(session: &H) -> Vec<HeatMapInfoOwned> {
    analysis::list(&KIND, session, info)
}

/// What `session.analyses.list` says of `entry`.
// spirit-level: allow(near-duplicate-fns) each kind's info is its own contract type, the rate's alike in shape
fn info(entry: &Entry<HeatMapSettingsOwned>) -> HeatMapInfoOwned {
    HeatMapInfoOwned {
        input: entry.input,
        lane: entry.lane,
        settings: entry.settings.clone(),
        job: entry.job,
        steps: Count::new(entry.written),
        span: entry.span,
        output: entry.output,
    }
}

/// `settings` of a heat map as `session.analyses.start` takes them; `None` for settings the wire cannot say.
pub fn wire(settings: HeatMapSettings) -> Option<HeatMapSettingsOwned> {
    Producer::wire_settings(settings).map(|(_, wire)| wire)
}

/// Drops lane `lane` of the heat maps of `input`'s track, every part: their jobs are cancelled and their runs hidden.
pub fn drop_one<H: Host>(session: &H, (input, lane): (TrackRef, ResultLane)) -> Reply<()> {
    analysis::drop_one(&KIND, session, (input, lane))
}

/// Drops the heat maps of the events tracks of `runs`, the runs of a tape removed.
pub(crate) fn drop_of_runs<H: Host>(session: &H, runs: &[RunId]) {
    analysis::drop_of_runs(&KIND, session, runs);
}

/// The entry Analyse ▸ Heat map of an events lane: off, as a heat map names a field and its bins, which only the
/// command says.
pub fn analyse_entry() -> Offer {
    Offer {
        id: HEAT_MAP.to_owned(),
        label: "Heat map".to_owned(),
        hover: "Counts the events of this lane per bin of a field and per window, such as CAN frames per ID, as a \
                heat-map lane under it. Each heat map is a lane of its own."
            .to_owned(),
        off: Some("Only the command session.analyses.start makes a heat map: it names the field and its bins".to_owned()),
        menu: vec![crate::offer::ANALYSE.to_owned()],
        checked: None,
    }
}

/// A heat-map lane's entries: what it counts, and Remove.
pub fn settings_entries(found: &HeatMapInfoOwned) -> Vec<Offer> {
    vec![
        Offer {
            id: COUNTS.to_owned(),
            label: counted(&found.settings),
            hover: "What each row of this heat map counts: the events whose field is in its bin, per window.".to_owned(),
            off: Some("Only the command session.analyses.start sets a heat map".to_owned()),
            menu: vec!["Heat map".to_owned()],
            checked: None,
        },
        Offer {
            id: REMOVE.to_owned(),
            label: "Remove heat map".to_owned(),
            hover: "Stops counting and takes its heat-map lane off the timeline".to_owned(),
            off: None,
            menu: Vec::new(),
            checked: None,
        },
    ]
}

/// What a heat map counts, in words: "frame.id.Standard, 32 bins of 4 from 256".
pub(crate) fn counted(settings: &HeatMapSettingsOwned) -> String {
    let scale = if settings.pow10 == 0 {
        String::new()
    } else {
        format!(" x 1e{}", settings.pow10)
    };
    let (field, bins) = (settings.field.as_str(), settings.bins.get());
    format!("{field}, {bins} bins of {} from {}{scale}", settings.width, settings.origin)
}

impl FollowKind for Producer {
    const SETTINGS_REFUSED: &'static str = "window or step out of range at the input's clock, or too many counts held";

    type Wire = HeatMapSettingsOwned;

    fn kind() -> &'static Kind<HeatMapSettingsOwned> {
        &KIND
    }

    fn refused_settings(settings: &HeatMapSettingsOwned) -> Option<&'static str> {
        settings.refused()
    }

    fn field(settings: &HeatMapSettingsOwned) -> Option<&str> {
        Some(settings.field.as_str())
    }

    fn with_field(settings: HeatMapSettingsOwned, path: String) -> HeatMapSettingsOwned {
        let field = MaxLen::new(path).unwrap_or(settings.field);
        HeatMapSettingsOwned { field, ..settings }
    }

    fn producer_settings(settings: &HeatMapSettingsOwned, lane: ResultLane, span: Option<TickSpan>) -> HeatMapSettings {
        HeatMapSettings {
            window: settings.window,
            step: settings.step,
            field: settings.field.as_str().to_owned(),
            origin: settings.origin,
            width: settings.width,
            bins: settings.bins.get(),
            scale: Magnitude::checked_pow10(settings.pow10).expect("refused_settings keeps pow10 in range"),
            tile_bins: TILE_BINS_DEFAULT,
            span,
            instance: lane.0,
            label: settings.label.as_ref().map(|l| l.as_str().to_owned()),
            low_end_on_top: settings.low_end_on_top,
        }
    }

    /// The span it reads is the lane's, apart from its settings. A grid tiled otherwise than the default, or bins of a
    /// unit no power of ten, the wire cannot say.
    fn wire_settings(settings: HeatMapSettings) -> Option<(ResultLane, HeatMapSettingsOwned)> {
        if settings.tile_bins != TILE_BINS_DEFAULT {
            return None;
        }
        let label = match settings.label {
            Some(l) => Some(MaxLen::new(l).ok()?),
            None => None,
        };
        let wire = HeatMapSettingsOwned {
            window: settings.window,
            step: settings.step,
            field: MaxLen::new(settings.field).ok()?,
            origin: settings.origin,
            width: settings.width,
            bins: Count::new(settings.bins),
            pow10: settings.scale.as_pow10()?,
            label,
            low_end_on_top: settings.low_end_on_top,
        };
        wire.refused().is_none().then_some((ResultLane(settings.instance), wire))
    }

    fn span(settings: &HeatMapSettings) -> Option<TickSpan> {
        settings.span
    }
}

//! `session.analyses.start` of a packet lane: the packets of a capture that pass a display filter, as a frames track of
//! their own, written as a job (NET-7).
//!
//! The job is one of the analyses (module `analysis`), as a filter track's is ([crate::filter]). The filter is that of
//! `net.packets`, and one that is none is refused with the same place and reason.

use crate::analysis::{self, Entry, Kind};
use crate::follow::FollowKind;
use crate::offer::Offer;
use crate::work::{Host, Reply, bounded, settings_refused};
use std::sync::Arc;
use sw_analyses_api::{PACKET_LANE_FILTER_MAX, PACKET_LANES_MAX, PacketsInfoOwned, PacketsSettingsOwned, ResultLane};
use sw_api_types::{ActorId, RunId, TimeRange, TrackRef};
use sw_capture::TickSpan;
use sw_capture::eventfull_store::Store;
use sw_net::{Filter, Streams};
use sw_producers::packets::{PRODUCER, Packets, Producer, SettingsOwned};
use sw_session_api::JobId;
use ww_api::prelude::MaxLen;
use ww_si::Count;

const _: () = assert!(PACKET_LANE_FILTER_MAX == sw_net::PACKET_FILTER_MAX, "a lane takes every filter the panel does");

/// What the ids of a packet lane's entries start with.
pub const PREFIX: &str = "packets.";
/// The id of Compute on a packet lane: the parts of the runs that wait (TL-244).
pub const COMPUTE: &str = "packets.compute";
/// The id of Remove on a packet lane.
pub const REMOVE: &str = "packets.remove";
/// The id of the entry that says what the lane passes.
pub const PASSES: &str = "packets.passes";
/// The id of the entry of a frames lane that opens the Packets panel on it.
pub const OPEN: &str = "net.packets";
/// The id of the entry of a frames lane that asks for the filter of a new packet lane.
pub const ASK: &str = "net.lane";

/// The name of a packet lane job's task.
pub const TASK: &str = "sw-packets";

/// The packet lane analysis.
pub(crate) static KIND: Kind<PacketsSettingsOwned> = Kind {
    path: "session.analyses.start",
    phase: "filtering packets",
    task: TASK,
    producer: PRODUCER,
    max: PACKET_LANES_MAX,
    results: |work| &work.packets,
    found: analysis::found::<Packets>,
    save: |settings| settings.packets.save,
    added: |settings| settings.packets.added,
    reads: is_read,
    live: false,
};

/// Whether a packet lane reads `input`: a frames track.
fn is_read(store: &Store, input: TrackRef) -> bool {
    sw_net::is_frames(store, input).unwrap_or(false)
}

/// Makes the packets of `input`'s track that pass `settings` lane `lane` of it, as jobs of `actor`, a part per run on it
/// (TL-244): the parts it lacks with its own settings, else every part anew. No lane: a new one beside those the track
/// has (TL-249), over `span` alone where one is given (TL-255). The job of `input`'s part.
pub fn start<H: Host>(
    session: (&Arc<H>, ActorId),
    (input, lane, span): (TrackRef, Option<ResultLane>, Option<TimeRange>),
    settings: PacketsSettingsOwned,
) -> Reply<JobId> {
    check(&**session.0, input, &settings)?;
    analysis::lane::start(&KIND, session, (input, (lane, span), settings), part)
}

/// Refuses `settings` whose filter is none, or asks for connections of `input` that are not known, and says why.
fn check<H: Host>(session: &H, input: TrackRef, settings: &PacketsSettingsOwned) -> Reply<()> {
    let filter = Filter::parse(&settings.filter).map_err(|error| settings_refused(&error.to_string()))?;
    let store = Arc::clone(session.tapes().captures().store());
    if filter.asks_streams() && is_read(&store, input) {
        Streams::of(&store, input).map_err(|error| settings_refused(&error.to_string()))?;
    }
    Ok(())
}

/// Begins the part of `input`'s run of a packet lane.
pub(crate) fn part<H: Host>(
    session: (&Arc<H>, ActorId),
    input: TrackRef,
    (lane, span, settings): (ResultLane, Option<TimeRange>, PacketsSettingsOwned),
) -> Reply<JobId> {
    check(&**session.0, input, &settings)?;
    crate::follow::part::<Producer, H>(session, input, (lane, span, settings))
}

/// Begins the part of a packet lane that a project's recipe names, of the producer's `settings` in shrink_wrap bytes.
pub(crate) fn again<H: Host>(session: (&Arc<H>, ActorId), (input, settings): (TrackRef, &[u8])) -> Reply<JobId> {
    let read_and_wire = (Producer::span as fn(&_) -> _, Producer::wire_settings as fn(_) -> _);
    let (lane, span, settings) = analysis::span::of_recipe_settings(&**session.0, (input.run, settings), read_and_wire)?;
    part(session, input, (lane, span, settings))
}

/// The session's packet lanes, of its store now.
pub fn list<H: Host>(session: &H) -> Vec<PacketsInfoOwned> {
    analysis::list(&KIND, session, info)
}

/// What `session.analyses.list` says of `entry`.
// spirit-level: allow(near-duplicate-fns) each kind's info is its own contract type, the rate's alike in shape
fn info(entry: &Entry<PacketsSettingsOwned>) -> PacketsInfoOwned {
    PacketsInfoOwned {
        input: entry.input,
        lane: entry.lane,
        settings: entry.settings.clone(),
        job: entry.job,
        packets: Count::new(entry.written),
        span: entry.span,
        output: entry.output,
    }
}

/// Drops packet lane `lane` of `input`'s track, every part: their jobs are cancelled and their runs hidden.
pub fn drop_one<H: Host>(session: &H, (input, lane): (TrackRef, ResultLane)) -> Reply<()> {
    analysis::drop_one(&KIND, session, (input, lane))
}

/// Drops the packet lanes of the frames tracks of `runs`, the runs of a tape removed.
pub(crate) fn drop_of_runs<H: Host>(session: &H, runs: &[RunId]) {
    analysis::drop_of_runs(&KIND, session, runs);
}

/// The entries of the lane of a frames track: the panel on its packets, and a lane of some of them.
pub(crate) fn frames_entries() -> [Offer; 2] {
    let entry = |id: &str, label: &str, hover: &str| Offer {
        id: id.to_owned(),
        label: label.to_owned(),
        hover: hover.to_owned(),
        off: None,
        menu: Vec::new(),
        checked: None,
    };
    [
        entry(
            OPEN,
            "Packets...",
            "Opens this capture's packets as a list with a filter, and the one selected as a tree and as bytes.",
        ),
        entry(
            ASK,
            "Lane of a filter...",
            "Asks for a filter, such as udp.port == 53, in a new Packets panel. The button beside it puts the packets that \
             pass on a lane of their own under this one.",
        ),
    ]
}

/// A packet lane's entries: what it passes, and Remove.
pub fn settings_entries(found: &PacketsInfoOwned) -> Vec<Offer> {
    vec![
        Offer {
            id: PASSES.to_owned(),
            label: bounded::<{ sw_analyses_api::OFFER_LABEL_MAX }>(&found.settings.filter).into_inner(),
            hover: "The packets this lane keeps: those that pass this filter.".to_owned(),
            off: Some("A lane keeps its filter: \"Lane of a filter...\" on the capture's lane makes one of another".to_owned()),
            menu: vec!["Filter".to_owned()],
            checked: None,
        },
        Offer {
            id: REMOVE.to_owned(),
            label: "Remove packet lane".to_owned(),
            hover: "Stops filtering and takes its lane off the timeline. The capture stays.".to_owned(),
            off: None,
            menu: Vec::new(),
            checked: None,
        },
    ]
}

impl FollowKind for Producer {
    const SETTINGS_REFUSED: &'static str = "the filter or the span is out of range";

    type Wire = PacketsSettingsOwned;

    fn kind() -> &'static Kind<PacketsSettingsOwned> {
        &KIND
    }

    fn refused_settings(settings: &PacketsSettingsOwned) -> Option<&'static str> {
        settings.refused()
    }

    /// The filter names fields of the packet, none of the item.
    fn field(_settings: &PacketsSettingsOwned) -> Option<&str> {
        None
    }

    fn with_field(settings: PacketsSettingsOwned, _path: String) -> PacketsSettingsOwned {
        settings
    }

    fn producer_settings(settings: &PacketsSettingsOwned, lane: ResultLane, span: Option<TickSpan>) -> SettingsOwned {
        SettingsOwned {
            filter: settings.filter.as_str().to_owned(),
            span,
            instance: lane.0,
            label: settings.label.as_ref().map(|label| label.as_str().to_owned()),
        }
    }

    /// The span it reads is the lane's, apart from its settings.
    fn wire_settings(settings: SettingsOwned) -> Option<(ResultLane, PacketsSettingsOwned)> {
        let label = settings.label.map(MaxLen::new).transpose().ok()?;
        let wire = PacketsSettingsOwned { filter: MaxLen::new(settings.filter).ok()?, label };
        wire.refused().is_none().then_some((ResultLane(settings.instance), wire))
    }

    fn span(settings: &SettingsOwned) -> Option<TickSpan> {
        settings.span
    }
}

//! `session.splits`: which lanes a track of structs, enums and arrays splits into (TL-381).

use super::{Reply, looks};
use crate::process::Process;
use crate::state::Session;
use crate::{compare, project};
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::{LookupError, TrackId};
use sw_capture::eventfull_store::LaneTrack;
use sw_lane_split::{Choice, GraphLanes, Kind, Source, Split, Why};
use sw_session_api::{
    SPLIT_PARTS_MAX, SessionError, SplitChoiceOwned, SplitKind, SplitLeftOutOwned, SplitPartInfoOwned, SplitWhy, TrackSplitInfoOwned,
    ViewLayoutOwned,
};
use sw_session_host::calls::{cut, invalid};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The `splits` level of `session`, as [Commands](crate::Commands) serves it.
pub struct SplitsLevel<'a> {
    process: &'a Arc<Process>,
}

/// A track that splits.
struct Found {
    lane: LaneTrack,
    split: Arc<Split>,
    graphs: GraphLanes,
}

impl<'a> SplitsLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// How `track` of `session` splits; `None` for one that does not.
    fn find(&self, session: &Session, track: TrackId) -> Reply<Option<Found>> {
        let captures = session.tapes().captures().clone();
        if sw_chart_tracks::holds_items(captures.store(), track).is_none() {
            return Err(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownTrack }));
        }
        let tracks = captures.lanes().map_err(|e| project::io("read", &e))?;
        let lane = LaneTrack::of(track);
        // a timeline splits the tracks on the session's own clock
        let Some(facts) = tracks.get(lane).filter(|facts| facts.clock == captures.clock().key()) else {
            return Ok(None);
        };
        let decoders = looks::lane_decoders(self.process, session);
        let source = Source::of(captures.store(), &decoders, facts).map_err(|e| project::io("read", &e))?;
        Ok(source.map(|source| Found {
            lane,
            graphs: GraphLanes::of(&tracks, lane, &source.split),
            split: source.split,
        }))
    }
}

/// The start of `text` that fits a field of `MAX` bytes.
fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(cut(text, MAX).to_owned()).expect("cut to its most")
}

/// The first of `items` that fit a list.
fn listed<T>(items: impl Iterator<Item = T>) -> MaxLen<Vec<T>, SPLIT_PARTS_MAX> {
    MaxLen::new(items.take(SPLIT_PARTS_MAX).collect()).expect("taken to its most")
}

/// How `split` reads, with the lanes `chosen` showing.
fn told(split: &Split, chosen: &Choice) -> TrackSplitInfoOwned {
    let shows = |path: &String| match chosen {
        Choice::All => true,
        Choice::Only(paths) => paths.contains(path),
        Choice::Items => false,
    };
    let parts = split.parts.iter().map(|part| SplitPartInfoOwned {
        path: short(&part.path),
        about: short(&part.about),
        unit: short(&part.unit),
        kind: match part.kind {
            Kind::Graph | Kind::Number => SplitKind::Number,
            Kind::State => SplitKind::State,
            Kind::Words => SplitKind::Text,
            Kind::Errors => SplitKind::Errors,
        },
        shows: shows(&part.path),
    });
    let left_out = split.left_out.iter().map(|left| SplitLeftOutOwned {
        path: short(&left.path),
        why: match left.why {
            Why::TooDeep => SplitWhy::TooDeep,
            Why::TooMany => SplitWhy::TooMany,
            Why::Long => SplitWhy::Long,
            Why::NoLane => SplitWhy::NoLane,
        },
    });
    TrackSplitInfoOwned { parts: listed(parts), left_out: listed(left_out) }
}

/// What `asked` says of `split`; refused where it names a part without a lane.
fn choice_of(split: &Split, asked: SplitChoiceOwned) -> Reply<Choice> {
    let paths: BTreeSet<String> = match asked {
        SplitChoiceOwned::All => return Ok(Choice::All),
        SplitChoiceOwned::Items => return Ok(Choice::Items),
        SplitChoiceOwned::Only { paths } => paths.into_inner().into_iter().map(MaxLen::into_inner).collect(),
        SplitChoiceOwned::Unknown(_) => return Err(invalid(1, "the choice is one of a newer version")),
    };
    if paths.iter().any(|path| split.part(path).is_none()) {
        return Err(CallError::Api(SessionError::UnknownPart));
    }
    Ok(Choice::Only(paths))
}

impl sw_session_api::splits::Splits for SplitsLevel<'_> {
    async fn read(&self, cx: &CallContext, track: TrackId) -> Reply<TrackSplitInfoOwned> {
        let session = self.process.session(cx)?;
        let Some(found) = self.find(&session, track)? else {
            return Ok(told(&Split::default(), &Choice::Items));
        };
        let layout = sw_lane_split::saved_layout(session.tapes().view_layout().as_deref());
        Ok(told(&found.split, &sw_lane_split::chosen(&layout, found.lane, &found.graphs, &found.split)))
    }

    async fn choose(&self, cx: &CallContext, track: TrackId, choice: SplitChoiceOwned) -> Reply<()> {
        let session = self.process.session(cx)?;
        let Some(found) = self.find(&session, track)? else {
            return Err(CallError::Api(SessionError::NotSplit));
        };
        let choice = choice_of(&found.split, choice)?;
        let layout = sw_lane_split::saved_layout(session.tapes().view_layout().as_deref());
        let bytes = sw_lane_split::with_choice(layout, (found.lane, &found.graphs, &found.split), &choice);
        let bytes = bytes.map_err(|e| project::io("written", &e))?;
        let bytes = MaxLen::new(bytes).map_err(|e| project::io("written", &e))?;
        compare::set_layout(&session, &ViewLayoutOwned { bytes })?;
        self.process.lanes.splits.tell(session.id, track, choice);
        // wakes the windows, whose timelines take the choice in their next frame
        self.process.looks.moved();
        Ok(())
    }
}

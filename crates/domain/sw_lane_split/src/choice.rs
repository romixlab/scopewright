//! Which lanes of a split track show, as its saved layout says.

use crate::part::Part;
use crate::walk::Split;
use eventfull_core::TrackId;
use eventfull_store::{LaneTrack, SplitTrack, Tracks};
use eventfull_view::LayoutOwned;
use eventfull_view::numbers::LaneNumbers;
use std::collections::{BTreeMap, BTreeSet};

/// Begins the id of each lane that this crate splits off a track.
pub const VIEW_PREFIX: &str = "split";

/// Which lanes of a track show beside the lane of its items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Every one.
    All,
    /// Those of the parts at these paths.
    Only(BTreeSet<String>),
    /// None: the items alone.
    Items,
}

/// The lanes that the timeline draws the graphs of one track in, by the path of each number.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphLanes(BTreeMap<String, LaneTrack>);

impl GraphLanes {
    /// The lanes of the graphs among the parts of `split`, of the items of `lane`, a track of `tracks`.
    pub fn of(tracks: &Tracks, lane: LaneTrack, split: &Split) -> Self {
        let paths: Vec<String> = split.parts.iter().filter(|part| part.kind.is_graph()).map(|part| part.path.clone()).collect();
        if paths.is_empty() {
            return Self::default();
        }
        let with = tracks.with_fields(&[SplitTrack { lane, paths, items: true }], tracks.version());
        let lanes = with.facts().filter_map(|facts| {
            let field = with.field(facts.lane())?;
            (field.of == lane).then(|| (field.path.clone(), facts.lane()))
        });
        Self(lanes.collect())
    }

    /// The lane of the number at `path`.
    pub fn get(&self, path: &str) -> Option<LaneTrack> {
        self.0.get(path).copied()
    }
}

/// The id that the layout keeps the lane of the part at `path` of `track` under.
pub fn view_id(track: TrackId, path: &str) -> String {
    format!("{VIEW_PREFIX}:{:016x}:{path}", track.0)
}

/// Whether the lane of `part`, of the items of `lane`, shows as `layout` says.
pub fn shows(layout: &LayoutOwned, lane: LaneTrack, graphs: &GraphLanes, part: &Part) -> bool {
    if part.kind.is_graph() {
        let drawn = matches!(layout.numbers(lane), LaneNumbers::Graphs | LaneNumbers::GraphsOnly);
        drawn && !graphs.get(&part.path).and_then(|own| layout.lane(own)).is_some_and(|own| own.hidden)
    } else {
        !layout.view(&view_id(lane.track, &part.path)).is_some_and(|view| view.hidden)
    }
}

/// What `layout` says of the lanes of the items of `lane`, split as `split`.
pub fn chosen(layout: &LayoutOwned, lane: LaneTrack, graphs: &GraphLanes, split: &Split) -> Choice {
    let shown: BTreeSet<String> = split
        .parts
        .iter()
        .filter(|part| shows(layout, lane, graphs, part))
        .map(|part| part.path.clone())
        .collect();
    if shown.len() == split.parts.len() {
        Choice::All
    } else if shown.is_empty() {
        Choice::Items
    } else {
        Choice::Only(shown)
    }
}

/// Writes `choice` for the items of `lane`, split as `split`, into `layout`. The lane of the items keeps its own settings;
/// it hides only as the layout already says.
pub fn apply(layout: &mut LayoutOwned, lane: LaneTrack, graphs: &GraphLanes, split: &Split, choice: &Choice) {
    let shows = |part: &Part| match choice {
        Choice::All => true,
        Choice::Only(paths) => paths.contains(&part.path),
        Choice::Items => false,
    };
    let any_graph = split.parts.iter().any(|part| part.kind.is_graph() && shows(part));
    let alone = layout.numbers(lane) == LaneNumbers::GraphsOnly;
    layout.lane_mut(lane).numbers = match (any_graph, alone) {
        (true, true) => LaneNumbers::GraphsOnly,
        (true, false) => LaneNumbers::Graphs,
        (false, _) => LaneNumbers::Items,
    };
    for part in &split.parts {
        let hidden = !shows(part);
        if !part.kind.is_graph() {
            layout.view_mut(&view_id(lane.track, &part.path)).hidden = hidden;
        } else if let Some(own) = graphs.get(&part.path).filter(|own| *own != lane) {
            // with no graph at all the numbers are off, and each keeps what it had
            if any_graph {
                layout.lane_mut(own).hidden = hidden;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_view::decode::GraphFields;
    use sw_own_types_testkit::{api, status_type};

    /// The made type split, its lane, and a lane for each graph, as the timeline would give them.
    fn made() -> (Split, LaneTrack, GraphLanes) {
        let graphs = GraphFields {
            paths: vec!["limit".to_owned(), "cells.0".to_owned()],
            rest: true,
            ..GraphFields::default()
        };
        let split = Split::of(api(), &status_type(), &graphs);
        let lanes = [("limit", 1), ("cells.0", 2)].map(|(path, id)| (path.to_owned(), LaneTrack::of(track(id))));
        (split, LaneTrack::of(track(0)), GraphLanes(lanes.into()))
    }

    fn track(id: u64) -> TrackId {
        TrackId(id)
    }

    fn only(paths: &[&str]) -> Choice {
        Choice::Only(paths.iter().map(|path| (*path).to_owned()).collect())
    }

    #[test]
    fn a_choice_is_read_back_from_the_layout_it_was_written_to() {
        let (split, lane, graphs) = made();
        let mut layout = LayoutOwned::new("session");
        for choice in [
            Choice::All,
            Choice::Items,
            only(&["mode", "limit"]),
            only(&["drive.Speed.rpm"]),
            Choice::All,
        ] {
            apply(&mut layout, lane, &graphs, &split, &choice);
            assert_eq!(chosen(&layout, lane, &graphs, &split), choice);
        }
    }

    #[test]
    fn a_layout_that_says_nothing_shows_every_lane_with_the_graphs_on() {
        let (split, lane, graphs) = made();
        let mut layout = LayoutOwned::new("session");
        layout.numbers = LaneNumbers::Graphs;
        assert_eq!(chosen(&layout, lane, &graphs, &split), Choice::All);
    }

    #[test]
    fn a_choice_leaves_the_other_settings_of_the_lane() {
        let (split, lane, graphs) = made();
        let mut layout = LayoutOwned::new("session");
        layout.lane_mut(lane).pinned = true;
        layout.lane_mut(lane).numbers = LaneNumbers::GraphsOnly;
        apply(&mut layout, lane, &graphs, &split, &only(&["limit"]));
        let own = layout.lane(lane).expect("its settings");
        assert_eq!((own.pinned, own.numbers, own.hidden), (true, LaneNumbers::GraphsOnly, false));
    }
}

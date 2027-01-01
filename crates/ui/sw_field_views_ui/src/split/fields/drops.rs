//! Where a field dragged over the timeline goes: over the numbers of a lane, or into a new lane.

use super::{FieldLanes, fields_of};
use crate::split::{Tracked, tracked};
use egui::{Rect, Ui, pos2};
use eventfull_timeline::widget::Timeline;
use eventfull_view::Orientation;
use eventfull_view::lanes::Entry;
use std::sync::Arc;
use sw_api_types::{EntryRef, FieldRefOwned, TrackId};
use sw_capture::eventfull_store::{LaneTrack, Store};
use sw_commands::Commands;
use sw_fields_ui::{self as field, DraggedField, FieldKind, Put, offer};
use sw_panels::Api;
use ww_api::prelude::MaxLen;

/// The least room across the lanes in which a field is dropped for a new lane, in points.
const NEW_LANE_PX: f32 = 28.0;
/// Why the lane of the items takes no field.
const ITEMS: &str = "The lane shows whole items. Drop the field past the last lane for a lane of its own.";
/// Why a lane of samples takes no field.
const SAMPLES: &str = "The lane shows samples of a series, which no field is drawn over. Drop it past the last lane for a new lane.";
/// Why a lane of states takes no field.
const WORDS: &str = "The lane shows states or text: only numbers go over each other.";

/// Why a state or a text does not go over a lane.
const ALONE: &str = "It is a state or a text, which has a lane of its own. Drop it past the last lane.";

/// What a lane shows, as a drop on it needs it.
enum Under {
    /// The lane of fields of this item, with its first field.
    Own(EntryRef, Vec<(TrackId, String)>),
    /// The graph of this number.
    Graph(TrackId, String),
    /// Anything else, and why it takes no field.
    Other(&'static str),
}

/// A lane on screen.
struct Lane {
    rect: Rect,
    name: String,
    under: Under,
}

/// The room of `area` past `lanes`, or its last [NEW_LANE_PX] where they fill it.
fn past(area: Rect, lanes: &[Rect], o: Orientation) -> Rect {
    match o {
        Orientation::Horizontal => {
            let end = lanes.iter().map(|lane| lane.bottom()).fold(area.top(), f32::max);
            let from = end.min(area.bottom() - NEW_LANE_PX).max(area.top());
            Rect::from_min_max(pos2(area.left(), from), area.max)
        }
        Orientation::Vertical => {
            let end = lanes.iter().map(|lane| lane.right()).fold(area.left(), f32::max);
            let from = end.min(area.right() - NEW_LANE_PX).max(area.left());
            Rect::from_min_max(pos2(from, area.top()), area.max)
        }
    }
}

/// `lane` without the part of it that `new`, the room for a new lane, takes.
fn before(lane: Rect, new: Rect, o: Orientation) -> Rect {
    match o {
        Orientation::Horizontal => lane.with_max_y(lane.bottom().min(new.top())),
        Orientation::Vertical => lane.with_max_x(lane.right().min(new.left())),
    }
}

/// Whether a lane that shows `under`, in the unit `unit`, takes `field`; else why not.
fn takes(field: &DraggedField, under: &Under, unit: Option<&str>) -> Result<(), String> {
    if let Under::Other(why) = under {
        return Err((*why).to_owned());
    }
    if let Some(why) = field.off_lane() {
        return Err(why.to_owned());
    }
    let FieldKind::Number(own) = &field.kind else {
        return Err(ALONE.to_owned());
    };
    let Some(unit) = unit else {
        return Err(WORDS.to_owned());
    };
    if own != unit {
        let told = |unit: &str| {
            if unit.is_empty() {
                "without a unit".to_owned()
            } else {
                format!("in {unit}")
            }
        };
        return Err(format!("It is a number {}, the lane shows numbers {}. Lanes draw one unit.", told(own), told(unit)));
    }
    let is_same = |(track, path): (&TrackId, &String)| matches!(&field.field, FieldRefOwned::Track { track: own, path: at } if own == track && at.as_str() == path);
    let is_there = match under {
        Under::Own(_, fields) => fields.iter().any(|(track, path)| is_same((track, path))),
        Under::Graph(track, path) => is_same((track, path)),
        Under::Other(_) => false,
    };
    if is_there {
        return Err("The lane shows it already.".to_owned());
    }
    match under {
        Under::Own(_, fields) if fields.len() >= sw_api::sw_session_api::FIELDS_OVER_MAX => {
            Err(format!("The lane shows {} fields, the most one takes.", fields.len()))
        }
        _ => Ok(()),
    }
}

/// The command of a drop on a lane that shows `under`.
fn put(under: Under) -> Option<Put> {
    match under {
        Under::Own(entry, _) => Some(Put::Over(entry)),
        Under::Graph(track, path) => Some(Put::With(FieldRefOwned::Track { track, path: MaxLen::new(path).ok()? })),
        Under::Other(_) => None,
    }
}

impl FieldLanes {
    /// Offers the lanes of `timeline`, drawn in `area`, to a field that is dragged, and sends what a drop or a menu asked for.
    /// The tracks `split` have lanes of their parts.
    pub(crate) fn drops(
        &mut self,
        ui: &Ui,
        (commands, store, api): (&Commands, &Store, Option<&Api>),
        (timeline, split): (&Timeline, &Tracked),
        (area, o): (Rect, Orientation),
    ) {
        self.send(ui.ctx(), api);
        field::refuse_item(ui, ui.scope_id().with("sw-item-drop"), area);
        let Some(dragged) = field::dragged(ui.ctx()) else { return };
        let lanes = self.on_screen((timeline, split), area);
        let rects: Vec<Rect> = lanes.iter().map(|lane| lane.rect).collect();
        let new = past(area, &rects, o);
        let id = ui.scope_id().with("sw-field-drop");
        let off = dragged.off_lane().map_or(Ok(()), Err);
        let mut chosen = offer(ui, id.with("new"), new, ("Shows it in a new lane", off)).map(|field| (field, Put::NewLane));
        for (at, lane) in lanes.into_iter().enumerate() {
            let rect = before(lane.rect, new, o);
            if !rect.is_positive() {
                continue;
            }
            let unit = self.unit_of((commands, store, timeline), &lane.under);
            let takes = takes(&dragged, &lane.under, unit.as_deref());
            let does = format!("Draws it over {}", lane.name);
            let takes = takes.as_ref().copied().map_err(String::as_str);
            if let Some(field) = offer(ui, id.with(at), rect, (&does, takes)) {
                chosen = put(lane.under).map(|put| (field, put));
            }
        }
        if let Some(chosen) = chosen {
            self.puts.send(ui.ctx(), api, chosen);
        }
    }

    /// The unit of the numbers that `under` shows; `None` where it shows none.
    fn unit_of(&mut self, (commands, store, timeline): (&Commands, &Store, &Timeline), under: &Under) -> Option<String> {
        let (track, path) = match under {
            Under::Own(_, fields) => fields.first().map(|(track, path)| (*track, path))?,
            Under::Graph(track, path) => (*track, path),
            Under::Other(_) => return None,
        };
        let tracks = Arc::clone(timeline.tracks());
        let fields = fields_of(&mut self.known, (commands, store, &tracks), track)?;
        fields.get(path).filter(|field| field.is_number()).map(|field| field.unit.clone())
    }

    /// The lanes of `timeline` in sight in `area`.
    fn on_screen(&self, (timeline, split): (&Timeline, &Tracked), area: Rect) -> Vec<Lane> {
        let groups = timeline.lanes().groups.iter();
        let entries = groups.flat_map(|group| group.pinned.iter().chain(&group.entries));
        let lanes = entries.filter_map(|entry| match entry {
            Entry::Track { track, .. } => {
                let (name, under) = of_track(timeline, *track);
                Some(Lane { rect: timeline.lane_rect(*track)?, name, under })
            }
            Entry::View { view, .. } => {
                let (name, under) = self.of_view(split, view);
                Some(Lane { rect: timeline.view_lane_rect(view)?, name, under })
            }
            Entry::Group { .. } => None,
        });
        let in_sight = lanes.map(|lane| Lane { rect: lane.rect.intersect(area), ..lane });
        in_sight.filter(|lane| lane.rect.is_positive()).collect()
    }

    /// What the view lane `id` is called and shows.
    fn of_view(&self, split: &Tracked, id: &str) -> (String, Under) {
        if let Some(own) = self.placed.iter().find(|placed| placed.id == id) {
            return (own.name.clone(), Under::Own(own.entry, own.fields.clone()));
        }
        for track in tracked(split).iter() {
            let lane = track.lane.track;
            if let Some(part) = track.source.split.own().find(|part| sw_lane_split::view_id(lane, &part.path) == id) {
                return (super::lane::field_name(&track.name, &part.path), Under::Graph(lane, part.path.clone()));
            }
        }
        (String::new(), Under::Other("The lane shows no fields."))
    }
}

/// What the lane of `track` is called and shows.
fn of_track(timeline: &Timeline, track: LaneTrack) -> (String, Under) {
    let tracks = timeline.tracks();
    let name = tracks.get(track).map(|facts| facts.display.clone()).unwrap_or_default();
    if track.project.is_some() || track.run.is_some() {
        return (name, Under::Other("The lane is of a compared project or of one run alone."));
    }
    if let Some(field) = tracks.field(track) {
        return (name, Under::Graph(field.of.track, field.path.clone()));
    }
    let is_items = tracks
        .get(track)
        .is_some_and(|facts| matches!(facts.kind, sw_capture::eventfull_store::TrackShape::Events { .. }));
    (name, Under::Other(if is_items { ITEMS } else { SAMPLES }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACK: TrackId = TrackId(7);

    fn number(path: &str, unit: &str) -> DraggedField {
        DraggedField {
            field: FieldRefOwned::Track { track: TRACK, path: MaxLen::new(path.to_owned()).expect("short") },
            name: path.to_owned(),
            kind: FieldKind::Number(unit.to_owned()),
            item: None,
        }
    }

    #[test]
    fn a_graph_takes_another_number_of_its_unit_alone() {
        let graph = Under::Graph(TRACK, "volts".to_owned());
        assert_eq!(takes(&number("sag", "V"), &graph, Some("V")), Ok(()));
        let other = takes(&number("load", "A"), &graph, Some("V")).expect_err("another unit");
        assert!(other.contains("in A") && other.contains("in V"), "{other}");
        assert!(takes(&number("volts", "V"), &graph, Some("V")).is_err(), "it is there already");
        assert_eq!(takes(&number("sag", "V"), &graph, None), Err(WORDS.to_owned()));
        assert_eq!(takes(&number("sag", "V"), &Under::Other(ITEMS), None), Err(ITEMS.to_owned()));
    }

    #[test]
    fn a_state_over_a_graph_is_told_that_it_has_a_lane_of_its_own() {
        let graph = Under::Graph(TRACK, "volts".to_owned());
        let state = DraggedField { kind: FieldKind::Words, ..number("mode", "") };
        assert_eq!(takes(&state, &graph, Some("V")), Err(ALONE.to_owned()));
    }

    #[test]
    fn a_new_lane_has_room_past_the_lanes_and_where_they_fill_the_timeline() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 300.0));
        let lane = |to: f32| Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, to));
        let o = Orientation::Horizontal;
        assert_eq!(past(area, &[], o), area);
        assert_eq!(past(area, &[lane(100.0)], o).top(), 100.0);
        let full = past(area, &[lane(300.0)], o);
        assert_eq!(full.top(), 300.0 - NEW_LANE_PX);
        assert_eq!(before(lane(300.0), full, o).bottom(), full.top());
        let across = Rect::from_min_max(pos2(0.0, 0.0), pos2(150.0, 300.0));
        assert_eq!(past(area, &[across], Orientation::Vertical).left(), 150.0);
    }
}

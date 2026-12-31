//! Where the lane of a part goes among the lanes of its track.

use sw_api_types::TrackId;

/// Where a lane goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// After the lane of this track, a number's graph too.
    After(TrackId),
    /// Before the other lanes.
    First,
}

/// The lanes of one track that the timeline lists.
#[derive(Debug, Default)]
pub(super) struct Listed {
    /// The lane of the items, among the lanes that scroll.
    pub(super) items: Option<TrackId>,
    /// Whether the lane of the items is pinned above them.
    pub(super) is_pinned: bool,
    /// The graphs the layout shows, by the path of the number; without a lane where a fold hides it.
    pub(super) graphs: Vec<(String, Option<TrackId>)>,
}

/// Where the lane of the part at `path` goes: after the graphs of the struct it is in, as deep as one has any, else after the
/// items. `None` where that place is folded away, and the lane with it.
pub(super) fn of(path: &str, listed: &Listed) -> Option<Place> {
    let mut within = path;
    while let Some((group, _)) = within.rsplit_once('.') {
        let inside = |own: &str| own.strip_prefix(group).is_some_and(|rest| rest.starts_with('.'));
        let mut graphs = listed.graphs.iter().filter(|(own, _)| inside(own)).peekable();
        if graphs.peek().is_some() {
            return graphs.filter_map(|(_, lane)| *lane).last().map(Place::After);
        }
        within = group;
    }
    let any = || listed.graphs.iter().filter_map(|(_, lane)| *lane).last();
    let after = listed.items.or_else(any).map(Place::After);
    after.or_else(|| listed.is_pinned.then_some(Place::First))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEMS: TrackId = TrackId(1);

    fn listed(graphs: &[(&str, Option<u64>)]) -> Listed {
        let graphs = graphs.iter().map(|(path, lane)| ((*path).to_owned(), lane.map(TrackId))).collect();
        Listed { items: Some(ITEMS), is_pinned: false, graphs }
    }

    #[test]
    fn a_part_goes_after_the_items_and_a_nested_one_into_its_group() {
        let listed = listed(&[
            ("level", Some(2)),
            ("outer.inner.a", Some(3)),
            ("outer.inner.b", Some(4)),
            ("outerly.c", Some(5)),
        ]);
        assert_eq!(of("mode", &listed), Some(Place::After(ITEMS)));
        assert_eq!(of("outer.inner.closed", &listed), Some(Place::After(TrackId(4))));
        assert_eq!(
            of("outer.open", &listed),
            Some(Place::After(TrackId(4))),
            "the group around it, not one of a longer name"
        );
        assert_eq!(of("drive.Speed.rpm", &listed), Some(Place::After(ITEMS)), "a group without graphs is none");
    }

    #[test]
    fn a_part_of_a_folded_group_has_no_lane() {
        let folded = listed(&[("level", Some(2)), ("outer.a", None)]);
        assert_eq!(of("outer.closed", &folded), None);
        assert_eq!(of("mode", &folded), Some(Place::After(ITEMS)), "the others stay");
        let all = Listed { items: None, ..folded };
        assert_eq!(of("mode", &all), Some(Place::After(TrackId(2))), "the graphs alone show");
    }

    #[test]
    fn pinned_items_leave_their_parts_among_the_other_lanes() {
        assert_eq!(of("mode", &Listed { is_pinned: true, ..Listed::default() }), Some(Place::First));
        assert_eq!(of("mode", &Listed::default()), None, "the whole track is folded or hidden");
    }
}

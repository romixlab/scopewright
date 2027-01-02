//! How the lanes of a timeline are arranged (TL-389): their order, size, and which of them show and are pinned, as the saved
//! layout says, and the edits of it that a command makes.
//!
//! eventfull draws the lane of a track, and a track has its settings and its place in the layout. A bank of digital signals in
//! one lane is a view that the host places: its settings lie under [bank_view_id], and its place is that of its track in the
//! layout's order, which eventfull keeps through a drag. [Arranged::bank_places] turns that place into the lane it follows.

mod spot;
mod told;

use crate::saved::saved_layout;
use eventfull_core::TrackId;
use eventfull_store::{LaneTrack, Store, Tracks};
use eventfull_time::ClockKey;
use eventfull_view::LayoutOwned;
use eventfull_view::lanes::{self, Entry, GraphInfo, TrackInfo};
use shrink_wrap::{Error, SerializeShrinkWrapOwned};
use std::collections::BTreeSet;
pub use told::{EDITS_TOLD_MAX, Edits};

/// The id of the lane of bank `track` among the views of a timeline, under which its layout keeps it.
pub fn bank_view_id(track: TrackId) -> String {
    format!("logic.bank.{:016x}", track.0)
}

/// A size on screen, in points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Points(pub u16);

/// How a track shows on the timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// As a lane of its own.
    Lane,
    /// A bank of digital signals, each a row of one lane.
    Bank,
    /// A bank of digital signals with a lane each, which eventfull places in the groups of their scopes.
    Signals,
    /// Not at all: its clock counts the rows of a table.
    Rows,
}

/// Where lanes are put.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceAt {
    /// Before every other lane.
    First,
    /// After every other lane.
    Last,
    /// Just before the lane of this track, in its group.
    Before(TrackId),
    /// Just after the lane of this track and those under it, in its group.
    After(TrackId),
}

/// A change of how the lanes are arranged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaneEdit {
    /// The lanes of `tracks` go to `at`, in this order.
    Place {
        /// The tracks.
        tracks: Vec<TrackId>,
        /// Where they go.
        at: PlaceAt,
    },
    /// The lane of `track` is `size` across the time axis, for the way time runs now.
    Size {
        /// The track.
        track: TrackId,
        /// The size; `None` is the lane's own.
        size: Option<Points>,
    },
    /// The lane of `track` shows, or is hidden.
    Show {
        /// The track.
        track: TrackId,
        /// Whether it shows.
        shows: bool,
    },
    /// The lane of `track` stays at the start while the others scroll, or scrolls with them.
    Pin {
        /// The track.
        track: TrackId,
        /// Whether it stays.
        pinned: bool,
    },
}

impl LaneEdit {
    /// The tracks it names.
    pub fn tracks(&self) -> Vec<TrackId> {
        match self {
            Self::Place { tracks, at } => {
                let beside = match at {
                    PlaceAt::Before(track) | PlaceAt::After(track) => Some(*track),
                    PlaceAt::First | PlaceAt::Last => None,
                };
                tracks.iter().copied().chain(beside).collect()
            }
            Self::Size { track, .. } | Self::Show { track, .. } | Self::Pin { track, .. } => vec![*track],
        }
    }
}

/// A lane as the layout has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaneNow {
    /// The track.
    pub track: TrackId,
    /// What its head says.
    pub name: String,
    /// How it shows.
    pub form: Form,
    /// Its size across the time axis, for the way time runs now; `None` is the lane's own.
    pub size: Option<Points>,
    /// Whether it shows.
    pub shows: bool,
    /// Whether it is pinned.
    pub pinned: bool,
}

/// A bank among the tracks.
struct Bank {
    track: TrackId,
    name: String,
    form: Form,
}

/// The tracks whose lanes are arranged.
pub struct Arranged<'a> {
    tracks: &'a Tracks,
    infos: Vec<TrackInfo>,
    banks: Vec<Bank>,
    /// The clock of the timeline.
    reference: ClockKey,
}

impl<'a> Arranged<'a> {
    /// The lanes of `tracks`, of `store`, on a timeline whose axis counts the clock `reference`.
    pub fn of(store: &Store, tracks: &'a Tracks, reference: ClockKey) -> Self {
        let mut banks: Vec<Bank> = Vec::new();
        for facts in tracks.banks() {
            if banks.iter().any(|bank| bank.track == facts.id) {
                continue;
            }
            // a run that does not open yet is in the next version of the tracks
            let Ok(described) = store.described(facts.run) else { continue };
            let Some(def) = described.track_by_id(facts.id) else { continue };
            let form = if sw_track_defs::rows_of(def).is_some() {
                Form::Bank
            } else {
                Form::Signals
            };
            banks.push(Bank { track: facts.id, name: facts.label.clone(), form });
        }
        let infos = tracks.facts().map(|facts| TrackInfo::of(facts, tracks)).collect();
        Self { tracks, infos, banks, reference }
    }

    /// How `track` shows; `None` for one that is not there.
    pub fn form(&self, track: TrackId) -> Option<Form> {
        if let Some(bank) = self.banks.iter().find(|bank| bank.track == track) {
            return Some(bank.form);
        }
        let info = self.infos.iter().find(|info| info.id == track)?;
        Some(if info.counts_time { Form::Lane } else { Form::Rows })
    }

    /// The lanes as `layout` has them, from the first to the last, the pinned ones before the others. The signals of a bank that
    /// have a lane each are one entry, at the end.
    pub fn now(&self, layout: &LayoutOwned) -> Vec<LaneNow> {
        let mut layout = layout.clone();
        self.complete(&mut layout);
        let mut seen = BTreeSet::new();
        let order = layout.order.iter().map(|place| place.track).filter(|track| seen.insert(*track));
        let mut lanes: Vec<LaneNow> = order.filter_map(|track| self.lane_now(&layout, track)).collect();
        lanes.sort_by_key(|lane| !lane.pinned);
        let apart = self.banks.iter().filter(|bank| bank.form == Form::Signals);
        lanes.extend(apart.map(|bank| LaneNow {
            track: bank.track,
            name: bank.name.clone(),
            form: bank.form,
            size: None,
            shows: true,
            pinned: false,
        }));
        lanes
    }

    /// The lane of `track` as `layout` has it; `None` for a track without one, and for a graph of a number of another's items.
    fn lane_now(&self, layout: &LayoutOwned, track: TrackId) -> Option<LaneNow> {
        let orientation = layout.arrangement.orientation;
        if let Some(bank) = self.banks.iter().find(|bank| bank.track == track && bank.form == Form::Bank) {
            let def = layout.view(&bank_view_id(track));
            return Some(LaneNow {
                track,
                name: bank.name.clone(),
                form: bank.form,
                size: def.and_then(|def| def.size_px(orientation)).map(Points),
                shows: def.is_none_or(|def| !def.hidden),
                pinned: def.and_then(|def| def.pinned).unwrap_or(false),
            });
        }
        let info = self.infos.iter().find(|info| info.id == track)?;
        if !info.counts_time || matches!(info.graph, Some(GraphInfo::Number { .. })) {
            return None;
        }
        let def = layout.lane(info.lane());
        Some(LaneNow {
            track,
            name: self.tracks.get(info.lane())?.display.clone(),
            form: Form::Lane,
            size: def.and_then(|def| def.size_px(orientation)).map(Points),
            shows: !layout.hides(info.lane(), &info.hints),
            pinned: def.is_some_and(|def| def.pinned),
        })
    }

    /// The layout that a project keeps as `bytes` with `edit` made in it, as the bytes to keep.
    ///
    /// # Errors
    ///
    /// The layout does not encode.
    pub fn edited(&self, bytes: Option<&[u8]>, edit: &LaneEdit) -> Result<Vec<u8>, Error> {
        let mut layout = saved_layout(bytes);
        self.apply(&mut layout, edit);
        layout.to_ww_bytes_owned()
    }

    /// Makes `edit` in `layout`. In a comparison the lanes that the projects have of one track go together.
    pub fn apply(&self, layout: &mut LayoutOwned, edit: &LaneEdit) {
        let orientation = layout.arrangement.orientation;
        match edit {
            LaneEdit::Place { tracks, at } => self.place(layout, tracks, *at),
            LaneEdit::Size { track, size } => {
                let size = size.map(|Points(size)| size);
                if self.is_bank(*track) {
                    layout.view_mut(&bank_view_id(*track)).set_size_px(orientation, size);
                } else {
                    self.lanes_of(*track).for_each(|lane| layout.lane_mut(lane).set_size_px(orientation, size));
                }
            }
            LaneEdit::Show { track, shows } => {
                if self.is_bank(*track) {
                    layout.view_mut(&bank_view_id(*track)).hidden = !shows;
                } else {
                    self.lanes_of(*track).for_each(|lane| layout.lane_mut(lane).hidden = !shows);
                }
            }
            LaneEdit::Pin { track, pinned } => {
                if self.is_bank(*track) {
                    layout.view_mut(&bank_view_id(*track)).pinned = Some(*pinned);
                } else {
                    self.lanes_of(*track).for_each(|lane| layout.lane_mut(lane).pinned = *pinned);
                }
            }
        }
    }

    /// The banks of one lane, each with the track whose lane it follows, in the order a timeline is to be given them: eventfull
    /// puts each right after its track, before those that went there already. `None` puts it before every other lane.
    pub fn bank_places(&self, layout: &LayoutOwned) -> Vec<(TrackId, Option<TrackId>)> {
        let banks = || self.banks.iter().filter(|bank| bank.form == Form::Bank).map(|bank| bank.track);
        let is_placed = |track: TrackId| layout.order.iter().any(|place| place.track == track);
        if !banks().any(is_placed) {
            return banks().map(|track| (track, None)).collect();
        }
        let mut whole = layout.clone();
        self.complete(&mut whole);
        // a lane that is hidden, pinned or in a folded group is no place to stand after
        let built = self.built(&whole);
        let main = built.groups.iter().filter(|group| group.main).flat_map(|group| &group.entries);
        let standing: BTreeSet<LaneTrack> = main
            .filter_map(|entry| match entry {
                Entry::Track { track, .. } => Some(*track),
                Entry::Group { .. } | Entry::View { .. } => None,
            })
            .collect();
        let mut after = None;
        let mut places = Vec::new();
        for lane in whole.order.iter().map(|place| place.lane()) {
            if self.is_bank(lane.track) {
                places.push((lane.track, after));
            } else if standing.contains(&lane) {
                after = Some(lane.track);
            }
        }
        places.reverse();
        places
    }

    fn is_bank(&self, track: TrackId) -> bool {
        self.banks.iter().any(|bank| bank.track == track && bank.form == Form::Bank)
    }

    /// The lanes of `track`: one, but for a comparison, where each project kept apart has one.
    fn lanes_of(&self, track: TrackId) -> impl Iterator<Item = LaneTrack> + '_ {
        self.infos.iter().filter(move |info| info.id == track).map(TrackInfo::lane)
    }

    /// The lanes as eventfull lays them out by `layout`, without the views.
    fn built(&self, layout: &LayoutOwned) -> lanes::Lanes {
        lanes::build(&self.infos, layout, self.reference, |from, to| self.tracks.has_path(from, to))
    }
}

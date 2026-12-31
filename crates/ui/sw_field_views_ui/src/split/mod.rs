//! The lanes that a track of structs, enums and arrays splits into, beside the graphs the timeline draws itself
//! (TL-381): a state per enum and bool, and a graph, a text or marks for what only some items have.
//!
//! Each is a view lane of the timeline. It reads the items as it paints, so one that is not on screen reads none.

mod fields;
mod graph;
mod lane;
#[cfg(not(target_arch = "wasm32"))]
mod menu;
mod place;

use eventfull_timeline::widget::{LaneNotes, Timeline};
use eventfull_view::LayoutOwned;
use eventfull_view::lanes::Entry;
use lane::PartLane;
pub use lane::along_axis;
#[cfg(not(target_arch = "wasm32"))]
pub use menu::{Choosing, command};
use place::{Listed, Place};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::TrackId;
use sw_capture::{ClockKey, Tick};
use sw_capture::eventfull_store::{LaneTrack, Store, TrackFacts, Tracks};
use sw_commands::Commands;
use sw_lane_split::{Choice, GraphLanes, RecordedTo, RunEnds, Source, Words};

/// The heading in a lane's info window over the parts without a lane.
const LEFT_OUT: &str = "Shown in the card of an item only";

/// What the lanes of one track share, so that each item is read once for all of them.
struct Reads {
    words: Words,
    ends: RunEnds,
}

impl Reads {
    /// Nothing read yet, of runs that are recorded as far as `recorded` says.
    fn within(recorded: &RecordedTo) -> Mutex<Self> {
        let ends = RunEnds::within(recorded);
        Mutex::new(Self { words: Words::default(), ends })
    }
}

/// A track that splits.
struct SplitTrack {
    lane: LaneTrack,
    /// Its name, which the lane of an item that is one value itself takes.
    name: String,
    clock: ClockKey,
    source: Source,
    graphs: GraphLanes,
    reads: Mutex<Reads>,
    /// Which lanes show, as the layout last said: what the menu ticks.
    chosen: Mutex<Choice>,
}

impl SplitTrack {
    fn reads(&self) -> MutexGuard<'_, Reads> {
        // a panic leaves words that were read right, or none
        self.reads.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn chosen(&self) -> Choice {
        self.chosen.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Whether `lane` shows its items or one of its graphs.
    fn shows_in(&self, lane: LaneTrack) -> bool {
        lane == self.lane || self.source.split.parts.iter().any(|part| self.graphs.get(&part.path) == Some(lane))
    }
}

/// The tracks that split, shared with the menus and the notes of their lanes.
type Tracked = Arc<Mutex<Vec<Arc<SplitTrack>>>>;

fn tracked(tracks: &Tracked) -> MutexGuard<'_, Vec<Arc<SplitTrack>>> {
    tracks.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The split lanes of one timeline.
pub struct Splits {
    tracks: Tracked,
    /// The version of the timeline's tracks and of the looks that [Self::tracks] are of.
    of: Option<(u64, u64)>,
    /// The lanes the timeline has, in their order.
    placed: Vec<(String, Place)>,
    /// The layout that the menus tick by.
    told: Option<LayoutOwned>,
    /// [Commands::splits_made] when the layout last took the choices.
    taken: u64,
    /// The choices for tracks the timeline does not list yet.
    waiting: Vec<(TrackId, Choice)>,
    /// Up to where the runs written now are recorded, which all lanes here read.
    recorded: RecordedTo,
    /// The lanes of fields put there (TL-383).
    fields: fields::FieldLanes,
}

impl Splits {
    /// None yet. Made before the layout of the project of `commands` is read, so no choice is missed.
    pub fn new(commands: &Commands) -> Self {
        Self {
            tracks: Tracked::default(),
            of: None,
            placed: Vec::new(),
            told: None,
            taken: commands.splits_made(),
            waiting: Vec::new(),
            recorded: RecordedTo::default(),
            fields: fields::FieldLanes::default(),
        }
    }

    /// Says, before a frame draws, that the session's runs are recorded up to `to`: no lane shows a value past it.
    pub fn recorded_to(&self, to: Option<Tick>) {
        self.recorded.set(to);
    }

    /// Takes the choices made through the command API since the last frame into `layout`.
    pub fn take(&mut self, commands: &Commands, layout: &mut LayoutOwned) {
        let (now, new) = commands.splits_since(self.taken);
        self.taken = now;
        for (track, choice) in new {
            self.waiting.retain(|(waits, _)| *waits != track);
            self.waiting.push((track, choice));
        }
        if self.waiting.is_empty() {
            return;
        }
        let tracks = tracked(&self.tracks);
        self.waiting.retain(|(track, choice)| {
            let Some(split) = tracks.iter().find(|split| split.lane.track == *track) else {
                return true;
            };
            sw_lane_split::apply(layout, split.lane, &split.graphs, &split.source.split, choice);
            false
        });
    }

    /// Follows the tracks and the lanes that `timeline` just drew with `layout`, on `clock`; `looks` counts the changes of
    /// what the tracks are shown by. A frame that shows other lanes is drawn again.
    pub fn follow(
        &mut self,
        ctx: &egui::Context,
        (commands, store, looks): (&Commands, &Store, u64),
        (timeline, layout, clock): (&mut Timeline, &LayoutOwned, ClockKey),
    ) {
        self.fields.follow(ctx, (commands, store, looks), (&mut *timeline, clock), &self.recorded);
        let tracks = Arc::clone(timeline.tracks());
        let of = (tracks.version(), looks);
        let is_new = self.of != Some(of);
        if is_new {
            self.of = Some(of);
            *tracked(&self.tracks) = found(commands, store, (&tracks, clock), &self.recorded);
        }
        let splits = tracked(&self.tracks).clone();
        if is_new || self.told.as_ref() != Some(layout) {
            tick(&splits, layout);
            self.told = Some(layout.clone());
        }
        let placed = places(&splits, timeline, layout);
        if !is_new && placed == self.placed {
            return;
        }
        for (id, _) in &self.placed {
            timeline.set_view(id, None);
        }
        // each goes right after its place, before those that went there already: the last one first
        for (id, place) in placed.iter().rev() {
            let lane = splits.iter().find_map(|split| PartLane::new(split, id, *place));
            timeline.set_view(id, lane.map(|lane| Box::new(lane) as _));
        }
        let changed = placed != self.placed;
        self.placed = placed;
        if changed {
            ctx.request_discard("the lanes of a track's parts are new");
        }
        // where egui draws no more passes the next frame has them
        ctx.request_repaint();
    }

    /// Lets the fields named in the pinned cards of `timeline` be dragged, offers its lanes, drawn in `area`, to one, and
    /// sends what a drop or the menu of a lane of fields asked for.
    pub fn drops(
        &mut self,
        ui: &egui::Ui,
        what: (&Commands, &Store, Option<&sw_panels::Api>),
        timeline: &Timeline,
        area: (egui::Rect, eventfull_view::Orientation),
    ) {
        self.fields.cards(ui, what, timeline);
        self.fields.drops(ui, what, (timeline, &self.tracks), area);
    }

    /// `rest` in the menu of a lane, and after them which parts of its items have a lane.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn on_lanes(&self, commands: Commands, rest: eventfull_timeline::widget::LaneActions) -> eventfull_timeline::widget::LaneActions {
        menu::offered_on_lane(Arc::clone(&self.tracks), commands, rest)
    }

    /// `rest` on a lane, and after them which parts of its items have no lane, and why.
    pub fn noted(&self, rest: LaneNotes) -> LaneNotes {
        let tracks = Arc::clone(&self.tracks);
        Box::new(move |facts| {
            let note = rest(facts);
            let split = tracked(&tracks).iter().find(|split| split.shows_in(facts.lane())).cloned();
            let Some(split) = split.filter(|split| !split.source.split.left_out.is_empty()) else {
                return note;
            };
            let rows = split
                .source
                .split
                .left_out
                .iter()
                .map(|left| (left.path.clone(), left.why.words().to_owned()))
                .collect();
            let mut note = note.unwrap_or_default();
            note.groups.push((LEFT_OUT.to_owned(), rows));
            Some(note)
        })
    }
}

/// The tracks of `tracks` on `clock` that split. One on a clock of its own, or of a project compared, does not.
fn found(
    commands: &Commands,
    store: &Store,
    (tracks, clock): (&Tracks, ClockKey),
    recorded: &RecordedTo,
) -> Vec<Arc<SplitTrack>> {
    let decoders = commands.lane_decoders();
    let stored = tracks
        .facts()
        .filter(|facts| facts.project.is_none() && facts.clock == clock && tracks.field(facts.lane()).is_none());
    let split = |facts: &TrackFacts| {
        // the lane of the items says it where its run does not read
        let source = Source::of(store, &decoders, facts).ok().flatten()?;
        let graphs = GraphLanes::of(tracks, facts.lane(), &source.split);
        Some(Arc::new(SplitTrack {
            lane: facts.lane(),
            name: facts.display.clone(),
            clock,
            source,
            graphs,
            reads: Reads::within(recorded),
            chosen: Mutex::new(Choice::All),
        }))
    };
    stored.filter_map(split).collect()
}

/// Tells each of `splits` which of its lanes `layout` shows.
fn tick(splits: &[Arc<SplitTrack>], layout: &LayoutOwned) {
    for split in splits {
        let chosen = sw_lane_split::chosen(layout, split.lane, &split.graphs, &split.source.split);
        *split.chosen.lock().unwrap_or_else(PoisonError::into_inner) = chosen;
    }
}

/// The lanes that `splits` have in `timeline` with `layout`, in their order, each with its place.
fn places(splits: &[Arc<SplitTrack>], timeline: &Timeline, layout: &LayoutOwned) -> Vec<(String, Place)> {
    let mut placed = Vec::new();
    for split in splits {
        split.reads().words.frame();
        let listed = listed(timeline, layout, split);
        placed.extend(split.source.split.own().filter_map(|part| {
            let id = sw_lane_split::view_id(split.lane.track, &part.path);
            Some((id, place::of(&part.path, &listed)?))
        }));
    }
    placed
}

/// Which lanes of `split` the timeline lists, laid out as `layout` says.
fn listed(timeline: &Timeline, layout: &LayoutOwned, split: &SplitTrack) -> Listed {
    let tracks = |entries: &[Entry]| -> BTreeSet<LaneTrack> {
        let track = |entry: &Entry| match entry {
            Entry::Track { track, .. } => Some(*track),
            Entry::Group { .. } | Entry::View { .. } => None,
        };
        entries.iter().filter_map(track).collect()
    };
    let groups = &timeline.lanes().groups;
    let pinned: BTreeSet<LaneTrack> = groups.iter().flat_map(|group| tracks(&group.pinned)).collect();
    let shown: BTreeSet<LaneTrack> = groups.iter().flat_map(|group| tracks(&group.entries)).collect();
    let graphs = split.source.split.parts.iter().filter(|part| part.kind.is_graph());
    let graphs = graphs.filter(|part| sw_lane_split::shows(layout, split.lane, &split.graphs, part));
    Listed {
        items: shown.contains(&split.lane).then_some(split.lane.track),
        is_pinned: pinned.contains(&split.lane),
        graphs: graphs
            .filter_map(|part| {
                // one pinned above the others is no place among them
                let lane = split.graphs.get(&part.path).filter(|lane| !pinned.contains(lane))?;
                Some((part.path.clone(), shown.contains(&lane).then_some(lane.track)))
            })
            .collect(),
    }
}

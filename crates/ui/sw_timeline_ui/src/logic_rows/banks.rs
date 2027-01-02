//! Digital lanes of banks of signals. eventfull draws a bank in the lanes of its signals, of one run each; the captures of an
//! analyzer lie after each other on one lane with a row for each channel, so their lane is made here: of the signals over all
//! runs shown, with the names and the menu that a lane of a series of bits has.

use super::{Chosen, Digital, Menu, Row, lock};
use eventfull_signal::SignalRead;
use eventfull_signal_view::{LogicLane, ValueStyle};
use eventfull_time::{Clock, FloatSecs, Tick};
use eventfull_timeline::lane_view::{LaneView, ViewAt, ViewCx, ViewHit, ViewPlace};
use eventfull_timeline::signals::{SignalLane, SignalSource};
use eventfull_timeline::theme::Theme;
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, Timeline};
use eventfull_view::jump::Neighbours;
use eventfull_view::{LayoutOwned, Orientation, ViewState};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use sw_api_types::ww_si::Index;
use sw_capture::eventfull_store::{Change, LaneTrack, Store, Subscription, Tracks};
use sw_capture::{Captures, RunId, TrackId};
use sw_decode::{BankTake, signal_over};
use sw_lane_split::Arranged;
pub(crate) use sw_lane_split::bank_view_id as view_id;

/// Most runs opened in a frame; the next frame goes on.
const OPENS_MAX: usize = 16;

/// A bank of a run as last opened.
struct Opened {
    /// `None` where it did not open: the run is opened again once it changes.
    take: Option<BankTake>,
    is_old: bool,
}

/// What a lane shares with the rows: the signals it goes on with, the entries of its menu, and from where to where each row
/// reached across it as it was last drawn, in points.
#[derive(Default)]
struct Shared {
    signals: Vec<Option<Arc<dyn SignalRead>>>,
    entries: Vec<LaneAction>,
    across: Vec<[f32; 2]>,
}

/// A lane as the timeline has it.
struct Shown {
    names: Vec<String>,
    runs: Vec<RunId>,
    shared: Arc<Mutex<Shared>>,
}

/// The lanes of the banks.
#[derive(Default)]
pub(super) struct BankLanes {
    changes: Option<Subscription>,
    opened: BTreeMap<(TrackId, RunId), Opened>,
    shown: BTreeMap<TrackId, Shown>,
    /// The version of the tracks and the layout that [Self::places] are of.
    placed: Option<(u64, LayoutOwned)>,
    /// The track that each bank follows, in the order the timeline was given their lanes (TL-389).
    places: Vec<(TrackId, Option<TrackId>)>,
}

impl BankLanes {
    /// The names of the rows of the lane of `track`; `None` for a lane that is no bank's.
    pub(super) fn names(&self, track: TrackId) -> Option<&[String]> {
        self.shown.get(&track).map(|shown| shown.names.as_slice())
    }

    /// From where to where each row of the lane of `track` reached across it as it was last drawn, in points. The rows are as
    /// high as a wire needs, so they end above the edge of a high lane.
    pub(super) fn across(&self, track: TrackId) -> Vec<[f32; 2]> {
        self.shown.get(&track).map(|shown| lock(&shown.shared).across.clone()).unwrap_or_default()
    }

    /// Has the lanes stand where `layout` orders them: where a place changed, each is given to `timeline` anew.
    pub(super) fn place(&mut self, captures: &Captures, layout: &LayoutOwned, timeline: &mut Timeline) {
        let tracks = Arc::clone(timeline.tracks());
        if self
            .placed
            .as_ref()
            .is_some_and(|(version, placed)| *version == tracks.version() && placed == layout)
        {
            return;
        }
        let places = Arranged::of(captures.store(), &tracks, captures.clock().key()).bank_places(layout);
        self.placed = Some((tracks.version(), layout.clone()));
        if places != self.places {
            self.shown.keys().for_each(|track| timeline.set_view(&view_id(*track), None));
            self.shown.clear();
            self.places = places;
        }
    }

    /// Has `timeline` show the banks among `lanes` with the rows they have now, and no others.
    pub(super) fn follow(
        &mut self,
        ctx: &egui::Context,
        captures: &Captures,
        (lanes, menu, chosen): (&[(&Digital, Vec<Row>)], &Menu, &Chosen),
        timeline: &mut Timeline,
    ) {
        let mut banks: Vec<&(&Digital, Vec<Row>)> = lanes.iter().filter(|(lane, _)| lane.is_bank()).collect();
        // one that the places do not have yet goes before the others
        let nth = |track: TrackId| self.places.iter().position(|(bank, _)| *bank == track).unwrap_or(usize::MAX);
        banks.sort_by_key(|(lane, _)| nth(lane.lane.track));
        self.keep(&banks, timeline);
        if banks.is_empty() {
            self.changes = None;
            return;
        }
        let store = captures.store();
        self.take_changes(store);
        let mut left = OPENS_MAX;
        for (lane, rows) in banks {
            let is_new = self.open(captures, lane, &mut left);
            self.show((*lane, rows.as_slice()), is_new, chosen, timeline);
        }
        if left == 0 {
            ctx.request_repaint();
        }
        self.offer(ctx, menu);
    }

    /// Lets go of every lane and run that `banks` does not have.
    fn keep(&mut self, banks: &[&(&Digital, Vec<Row>)], timeline: &mut Timeline) {
        let runs: BTreeSet<(TrackId, RunId)> =
            banks.iter().flat_map(|(lane, _)| lane.runs.iter().map(|run| (lane.lane.track, run.0))).collect();
        self.opened.retain(|at, _| runs.contains(at));
        self.shown.retain(|track, _| {
            let is_there = banks.iter().any(|(lane, _)| lane.lane.track == *track);
            if !is_there {
                timeline.set_view(&view_id(*track), None);
            }
            is_there
        });
    }

    /// Marks the runs of `store` that changed since the last frame.
    fn take_changes(&mut self, store: &Store) {
        let changes = self.changes.get_or_insert_with(|| store.subscribe()).take();
        for change in changes {
            let is_of = |at: &(TrackId, RunId)| match change {
                Change::Run { run, .. } => at.1 == run,
                Change::Track { run, track, .. } => *at == (track, run),
                // what a project keeps of its runs may have changed
                Change::Project { .. } => true,
                Change::Covered { .. } => false,
            };
            self.opened.iter_mut().filter(|(at, _)| is_of(at)).for_each(|(_, opened)| opened.is_old = true);
        }
    }

    /// Opens the runs of `lane` that are new or changed, at most `left`; whether there was one.
    fn open(&mut self, captures: &Captures, lane: &Digital, left: &mut usize) -> bool {
        let onto = captures.clock().key();
        let placement = captures.placement();
        let mut is_new = false;
        for (run, clock) in &lane.runs {
            let at = (lane.lane.track, *run);
            if self.opened.get(&at).is_some_and(|opened| !opened.is_old) {
                continue;
            }
            let Some(more) = left.checked_sub(1) else { break };
            *left = more;
            let place = placement.place(*clock);
            let take = place.and_then(|place| BankTake::open(captures.store(), (*run, at.0), (onto, place)).ok());
            self.opened.insert(at, Opened { take, is_old: false });
            is_new = true;
        }
        is_new
    }

    /// Gives `timeline` the lane of `rows`, where they are others than it shows, or else what its signals are told further.
    fn show(&mut self, (lane, rows): (&Digital, &[Row]), is_new: bool, chosen: &Chosen, timeline: &mut Timeline) {
        let track = lane.lane.track;
        let runs: Vec<RunId> = lane.runs.iter().map(|(run, _)| *run).collect();
        let names: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
        let is_same = self.shown.get(&track).is_some_and(|shown| shown.runs == runs && shown.names == names);
        if is_same && !is_new {
            return;
        }
        let takes: Vec<&BankTake> = runs.iter().filter_map(|run| self.opened.get(&(track, *run))?.take.as_ref()).collect();
        let over = |channel| signal_over(&takes, Index::new(channel)).ok().flatten();
        let signals: Vec<Option<Arc<dyn SignalRead>>> = (0..lane.rows).map(over).collect();
        if is_same {
            if let Some(shown) = self.shown.get(&track) {
                lock(&shown.shared).signals = signals;
            }
            return;
        }
        // until a signal is known, eventfull's own lanes say why not
        if signals.iter().any(Option::is_none) {
            self.shown.remove(&track);
            timeline.set_view(&view_id(track), None);
            return;
        }
        let shared = Arc::new(Mutex::new(Shared::default()));
        let rows = names.iter().zip(signals.into_iter().flatten());
        let after = self.places.iter().find(|(bank, _)| *bank == track).and_then(|(_, after)| *after);
        let place = ViewPlace { after, ..ViewPlace::default() };
        let signal_lane = rows.fold(SignalLane::new(lane.label.clone()).placed(place), |made, (name, signal)| {
            made.with_signal(name.clone(), signal, ValueStyle::default())
        });
        let view = BankLane {
            track: lane.lane,
            lane: signal_lane,
            sources: lane.sources(),
            shared: Arc::clone(&shared),
            chosen: Arc::clone(chosen),
        };
        timeline.set_view(&view_id(track), Some(Box::new(view)));
        self.shown.insert(track, Shown { names, runs, shared });
    }

    /// Gives each lane the entries `menu` has for it. A lane is asked for its entries in every frame, so they are made only
    /// while a menu is open, and once before.
    fn offer(&self, ctx: &egui::Context, menu: &Menu) {
        let is_open = egui::Popup::is_any_open(ctx);
        for (track, shown) in &self.shown {
            let mut shared = lock(&shown.shared);
            if is_open || shared.entries.is_empty() {
                shared.entries = menu.entries(LaneTrack::of(*track));
            }
        }
    }
}

/// The banks of `tracks` in `store` whose signals are the rows of one lane, over the runs shown.
pub(super) fn banks_of(store: &Store, tracks: &Tracks) -> Vec<Digital> {
    let mut banks: Vec<Digital> = Vec::new();
    for facts in tracks.banks() {
        let lane = LaneTrack::of(facts.id);
        if let Some(bank) = banks.iter_mut().find(|bank| bank.lane == lane) {
            bank.runs.push((facts.run, facts.clock));
            continue;
        }
        // a run that does not open yet is in the next version of the tracks
        let Ok(described) = store.described(facts.run) else { continue };
        let Some(def) = described.track_by_id(facts.id) else { continue };
        if let Some(rows) = sw_track_defs::rows_of(def) {
            banks.push(Digital {
                lane,
                label: facts.label.clone(),
                rows: rows.get(),
                names: sw_track_defs::row_names_of(def),
                runs: vec![(facts.run, facts.clock)],
                captures: Vec::new(),
            });
        }
    }
    banks
}

impl Digital {
    /// Whether it is of a bank of signals, not of a series of bits.
    pub(super) fn is_bank(&self) -> bool {
        !self.runs.is_empty()
    }

    /// The signals it shows, as eventfull names them: it draws no lanes of its own for these.
    fn sources(&self) -> Vec<SignalSource> {
        let track = self.lane.track;
        let of_run = |(at, run): (usize, RunId)| {
            // the newest run is the first
            let run = (at > 0).then_some(run);
            (0..u32::from(self.rows)).map(move |signal| SignalSource::Bank { track, run, signal })
        };
        self.runs.iter().map(|(run, _)| *run).enumerate().flat_map(of_run).collect()
    }
}

/// The lane of a bank: eventfull's lane of signals, with the menu of a track's lane.
struct BankLane {
    track: LaneTrack,
    lane: SignalLane,
    sources: Vec<SignalSource>,
    shared: Arc<Mutex<Shared>>,
    chosen: Chosen,
}

impl LaneView for BankLane {
    fn name(&self) -> &str {
        self.lane.name()
    }

    fn place(&self) -> ViewPlace {
        self.lane.place()
    }

    fn signals(&self) -> &[SignalSource] {
        &self.sources
    }

    fn jumps(&self, clock: &Clock, from: (Tick, FloatSecs), across: f32) -> Option<Result<Neighbours, String>> {
        self.lane.jumps(clock, from, across)
    }

    fn across_px(&self, theme: &Theme, o: Orientation) -> f32 {
        self.lane.across_px(theme, o)
    }

    fn paint(&mut self, ui: &mut egui::Ui, cx: &ViewCx<'_>, view: &mut ViewState) {
        let signals = core::mem::take(&mut lock(&self.shared).signals);
        for (row, signal) in signals.into_iter().enumerate() {
            if let Some(signal) = signal {
                self.lane.follow(row, signal);
            }
        }
        self.lane.paint(ui, cx, view);
        let rows = self.lane.logic().map(LogicLane::rows).unwrap_or_default();
        #[expect(clippy::cast_possible_truncation, reason = "points on screen")]
        let across = rows.iter().map(|row| [row.across0 as f32, row.across1 as f32]).collect();
        lock(&self.shared).across = across;
    }

    fn logic(&self) -> Option<&LogicLane> {
        self.lane.logic()
    }

    fn actions(&self) -> Vec<LaneAction> {
        lock(&self.shared).entries.clone()
    }

    fn act(&mut self, id: &str, _view: &mut ViewState) {
        *lock(&self.chosen) = Some(LaneActionChosen { track: self.track, id: id.to_owned() });
    }

    fn hit(&self, cx: &ViewCx<'_>, at: ViewAt) -> Option<ViewHit> {
        self.lane.hit(cx, at)
    }
}

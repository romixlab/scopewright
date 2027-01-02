//! The rows of the digital lanes (LA-4): each bears the name of its channel, and the place a capture triggered on is a
//! line across them. A row is renamed from its lane's menu; the name is kept with the project.
//!
//! eventfull draws the names. It asks for them by the label of a lane alone, so two lanes with one label, such as those of
//! two analyzers, have one set: a row they call differently shows the number of its channel, never the name of the other.
//!
//! Captures of the same channels share a lane, and each has names of its own: the lane shows those of the capture under the
//! pointer, else of the one under the cursor, else of the last.
//!
//! A capture is a series of bits or a bank of signals. eventfull draws a lane of the first, [banks] makes that of the second.

mod banks;
mod naming;

use crate::marks::{Aimed, pointed_at};
pub(crate) use banks::view_id;
use banks::{BankLanes, banks_of};
use egui::{Rect, Role, Sense, Stroke, Ui, WidgetInfo};
use eventfull_timeline::card::Card;
use eventfull_timeline::frame::{Frame, PixelGrid};
use eventfull_timeline::surface::Body;
use eventfull_timeline::theme::Theme;
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions, Timeline};
use eventfull_view::decode::Decoders;
use eventfull_view::series::SeriesLook;
use eventfull_view::{Orientation, ViewState, Viewport};
use naming::Naming;
pub use naming::{ROW_NAME, ROW_NAME_LEAVE, ROW_NAME_SET};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::ww_si::units::Channel;
use sw_api_types::ww_si::{Index, Nanos};
use sw_capture::eventfull_store::{LaneTrack, Store, TrackFacts, TrackShape, Tracks};
use sw_capture::{Captures, ClockKey, RunId, Tick, Ticks, TrackId};
use sw_commands::{Commands, LogicShot, RowAt, logic_shot, row_names};
use sw_session_clock::Placement;
use ww_tape::{Element, ElementDesc};

/// The submenu of a digital lane's menu that renames its rows.
pub const ROW_RENAME: &str = "Rename a row";
/// What the line at the place of a trigger is to a screen reader, before its time.
pub const TRIGGER_LABEL: &str = "Trigger";
/// The id of the entry that renames a row, before its number.
const RENAME_ID: &str = "logic.row.";
/// Why a row of a project compared with is not renamed.
const OTHER_PROJECT: &str = "The lane is of another project: open that one to rename its rows";
/// Most captures read in a frame; the next frame goes on.
const SHOTS_READ_MAX: usize = 16;
/// How far from the line of a trigger the pointer is still on it, in points.
const REACH_PX: f64 = 4.0;
/// Two lines closer than this draw as one, in points.
const APART_PX: f64 = 1.0;

/// A capture where it lies in the session.
#[derive(Debug, Clone)]
struct Placed {
    shift: Ticks,
    shot: Arc<LogicShot>,
}

impl Placed {
    fn at(&self, tick: Tick) -> Tick {
        Tick(tick.0.saturating_add(self.shift.0))
    }

    fn start(&self) -> Tick {
        self.at(self.shot.span.start())
    }

    fn covers(&self, tick: Tick) -> bool {
        (self.start()..=self.at(self.shot.span.end())).contains(&tick)
    }

    fn triggered(&self) -> Option<Tick> {
        self.shot.triggered.map(|tick| self.at(tick))
    }
}

/// A digital lane with its captures.
#[derive(Debug)]
struct Digital {
    lane: LaneTrack,
    /// The label eventfull asks for the names by.
    label: String,
    rows: u16,
    /// The names that the newest run of a bank gives its signals, as a file that was read does; empty for a signal without.
    names: Vec<String>,
    /// The runs of a bank of signals and their clocks, the newest first; none for a series of bits.
    runs: Vec<(RunId, ClockKey)>,
    /// In order of their start; none on a lane that no analyzer captured.
    captures: Vec<Placed>,
}

/// A row as it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    /// Its name, or its number where it has none.
    name: String,
    /// The number of its channel: on the device for a capture, else on the track as `[1]`.
    number: String,
    /// Whether the person gave it the name.
    is_given: bool,
}

/// The runs read so far, while the captures are read again.
#[derive(Default)]
struct Reading {
    /// Those read before.
    had: BTreeMap<RunId, Option<Arc<LogicShot>>>,
    now: BTreeMap<RunId, Option<Arc<LogicShot>>>,
    /// Those that did not read.
    failed: Vec<RunId>,
    /// How many more are read in this frame.
    left: usize,
    /// Whether some wait for the next frame.
    has_more: bool,
}

impl Reading {
    /// The capture that `run` of `store` is, if it is one, is read and reads.
    fn shot(&mut self, store: &Arc<Store>, run: RunId) -> Option<Arc<LogicShot>> {
        if let Some(known) = self.now.get(&run) {
            return known.clone();
        }
        let shot = match self.had.remove(&run) {
            Some(known) => known,
            None if self.left == 0 => {
                self.has_more = true;
                return None;
            }
            None => {
                self.left -= 1;
                // a run that does not read has no names here; the timeline says that it does not
                let read = logic_shot(store, run);
                if read.is_err() {
                    self.failed.push(run);
                }
                read.ok().flatten().map(Arc::new)
            }
        };
        self.now.insert(run, shot.clone());
        shot
    }

    /// The runs read. Once that is the `whole`, those that did not read are left out, so the next change reads them again:
    /// one may have been written still.
    fn done(mut self, whole: bool) -> BTreeMap<RunId, Option<Arc<LogicShot>>> {
        if whole {
            for run in &self.failed {
                self.now.remove(run);
            }
        }
        self.now
    }
}

/// The view, where its lanes are on screen and how time runs on them.
pub(crate) type Seen<'a> = (&'a ViewState, Rect, Orientation);

/// What the rows were read at: the versions of the tracks and of the project, and the places of the clocks.
type Read = (u64, u64, Arc<Placement>);

/// The rows of each digital lane as its menu offers them, renewed as they change: the timeline asks for them on its own.
type Offered = Arc<Mutex<BTreeMap<LaneTrack, Vec<Row>>>>;

/// The entry chosen in the menu of a bank's lane, until the timeline takes it.
type Chosen = Arc<Mutex<Option<LaneActionChosen>>>;

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The entries of the lanes' menus, which the timeline and the lanes of banks ask for.
#[derive(Clone, Default)]
struct Menu(Arc<Mutex<Option<LaneActions>>>);

impl Menu {
    fn entries(&self, lane: LaneTrack) -> Vec<LaneAction> {
        lock(&self.0).as_ref().map_or_else(Vec::new, |entries| entries(lane))
    }
}

/// The rows of a timeline's digital lanes, read again as its tracks or its project change.
#[derive(Default)]
pub(crate) struct LogicRows {
    read: Option<Read>,
    /// The runs read, each with the capture it is, if it is one that reads.
    shots: BTreeMap<RunId, Option<Arc<LogicShot>>>,
    lanes: Vec<Digital>,
    /// The names the person gave.
    named: BTreeMap<RowAt, String>,
    /// The time last pointed at; held while a menu or the editor is open.
    pointed: Option<Tick>,
    /// The names the timeline was given, by the label of the lane.
    given: BTreeMap<String, Vec<String>>,
    offered: Offered,
    menu: Menu,
    chosen: Chosen,
    banks: BankLanes,
    naming: Naming,
}

impl LogicRows {
    /// The entries `rest` of a lane's menu, and on a digital lane those that rename its rows.
    pub(crate) fn on_lanes(&self, rest: LaneActions) -> LaneActions {
        let offered = Arc::clone(&self.offered);
        *lock(&self.menu.0) = Some(Box::new(move |lane| {
            let mut entries = rest(lane);
            if let Some(rows) = lock(&offered).get(&lane) {
                entries.extend(rows.iter().enumerate().map(|(at, row)| entry(lane, at, row)));
            }
            entries
        }));
        let menu = self.menu.clone();
        Box::new(move |lane| menu.entries(lane))
    }

    /// The names of the rows of the lane of the bank `track` as last shown; `None` for a lane that is no bank's.
    pub(crate) fn bank_names(&self, track: TrackId) -> Option<&[String]> {
        self.banks.names(track)
    }

    /// The entry chosen in the menu of a bank's lane since the last call.
    pub(crate) fn chosen_on_bank(&self) -> Option<LaneActionChosen> {
        lock(&self.chosen).take()
    }

    /// Before `timeline` draws in `ui`: reads what changed of the captures, picks the names each lane shows and gives it the
    /// lanes of the banks; whether it is to be given other [Self::decoders].
    pub(crate) fn follow(&mut self, ui: &Ui, captures: &Captures, timeline: &mut Timeline, (view, lanes, o): Seen<'_>) -> bool {
        self.naming.escape(ui);
        self.refresh(ui.ctx(), captures, timeline.tracks());
        if !self.naming.is_open() && !egui::Popup::is_any_open(ui.ctx()) {
            self.pointed = pointed_at(ui, (&*timeline, view, lanes, o));
        }
        let at = [self.pointed, view.cursor()];
        let rows: Vec<(&Digital, Vec<Row>)> = self.lanes.iter().map(|lane| (lane, rows_of(lane, at, &self.named))).collect();
        let given = by_label(&rows);
        self.banks.follow(ui.ctx(), captures, (rows.as_slice(), &self.menu, &self.chosen), timeline);
        let offered = rows.into_iter().map(|(lane, rows)| (lane.lane, rows)).collect();
        *lock(&self.offered) = offered;
        let is_new = given != self.given;
        self.given = given;
        is_new
    }

    /// What draws the lanes of the session of `commands`, with the names of the rows.
    pub(crate) fn decoders(&self, commands: &Commands) -> Decoders {
        let mut decoders = commands.lane_decoders();
        let look = |names: &Vec<String>| Arc::new(SeriesLook { names: names.clone(), ..SeriesLook::default() });
        let looks: BTreeMap<String, Arc<SeriesLook>> = self.given.iter().map(|(label, names)| (label.clone(), look(names))).collect();
        decoders.set_series_looks(Arc::new(move |label| looks.get(label).cloned()));
        decoders
    }

    /// Reads the captures of `tracks` again if they or their project changed since.
    fn refresh(&mut self, ctx: &egui::Context, captures: &Captures, tracks: &Tracks) {
        let store = captures.store();
        let now: Read = (tracks.version(), store.project().version(), captures.placement());
        let is_read = |read: &Read| (read.0, read.1) == (now.0, now.1) && Arc::ptr_eq(&read.2, &now.2);
        if self.read.as_ref().is_some_and(is_read) {
            return;
        }
        self.named = row_names(captures);
        let mut reading = Reading {
            had: core::mem::take(&mut self.shots),
            left: SHOTS_READ_MAX,
            ..Reading::default()
        };
        let digital = tracks.stored_tracks().filter_map(|facts| {
            Some(Digital {
                lane: facts.lane(),
                label: facts.label.clone(),
                rows: rows_in(facts)?,
                names: Vec::new(),
                runs: Vec::new(),
                captures: Vec::new(),
            })
        });
        let lanes = digital.chain(banks_of(store, tracks)).map(|lane| {
            // the last first: it names the rows until the others are read
            let layers = store.stack_in(lane.lane, tracks.apart()).into_iter().rev();
            let mut placed: Vec<Placed> = layers
                .filter_map(|layer| {
                    let shot = reading.shot(store, layer.run)?;
                    Some(Placed { shift: now.2.shift(shot.clock)?, shot })
                })
                .collect();
            placed.sort_by_key(Placed::start);
            Digital { captures: placed, ..lane }
        });
        self.lanes = lanes.collect();
        let is_whole = !reading.has_more;
        self.shots = reading.done(is_whole);
        self.read = is_whole.then_some(now);
        if !is_whole {
            ctx.request_repaint();
        }
    }

    /// Opens the editor when the entry that renames a row was chosen `on_lane`; gives back what was chosen else.
    pub(crate) fn chosen(&mut self, ctx: &egui::Context, on_lane: Option<LaneActionChosen>) -> Option<LaneActionChosen> {
        let chosen = on_lane?;
        let Some(at) = chosen.id.strip_prefix(RENAME_ID).and_then(|at| at.parse::<u16>().ok()) else {
            return Some(chosen);
        };
        let row = lock(&self.offered).get(&chosen.track).and_then(|rows| rows.get(usize::from(at)).cloned());
        if let Some(row) = row {
            self.naming.open(chosen.track, Index::new(at), &row);
            ctx.request_repaint();
        }
        None
    }

    /// Sends the names over `api` and takes the answers.
    pub(crate) fn send(&mut self, ctx: &egui::Context, api: Option<&sw_panels::Api>) {
        self.naming.pump(ctx, api);
    }

    /// After the timeline drew in `ui`: the lines of the triggers across the rows, and the editor while it is open.
    pub(crate) fn show(&mut self, ui: &Ui, theme: &Theme, (timeline, view, lanes, o): Aimed<'_>) {
        if self.read.as_ref().is_some_and(|read| read.0 != timeline.tracks().version()) {
            // the frame just drawn took new tracks in: the next one names their rows
            ui.ctx().request_repaint();
        }
        for (nth, digital) in self.lanes.iter().enumerate() {
            if let Some((body, across)) = rows_on_screen(timeline, digital, o) {
                let frame = Frame { rect: body, o, k: 1.0, pixels: PixelGrid::POINTS };
                triggers(ui, theme, (nth, digital), (&frame, across, lanes), view);
            }
        }
        let at = self.naming.lane().and_then(|(lane, channel)| {
            let digital = self.lanes.iter().find(|digital| digital.lane == lane)?;
            row_on_screen(timeline, digital, (channel, o))
        });
        self.naming.show(ui, theme, at, lanes);
    }
}

/// How many rows the lane of `facts` has; `None` for one that is not digital.
fn rows_in(facts: &TrackFacts) -> Option<u16> {
    let is_levels = facts.values.as_ref().is_some_and(|value| value.element == ElementDesc::of(Element::Bool));
    match facts.kind {
        TrackShape::Series { channels } if is_levels => Some(channels),
        _ => None,
    }
}

/// The capture of `captures`, in order of their start, that names the rows: at the first of the times `at` that is on
/// one, else the last.
fn naming_one(captures: &[Placed], at: [Option<Tick>; 2]) -> Option<&Placed> {
    let on = |tick| captures.iter().rfind(|placed| placed.covers(tick));
    at.into_iter().flatten().find_map(on).or(captures.last())
}

/// The rows of `lane` as they show with the times `at` pointed at: by a name `named` holds, else as the capture there
/// has it, else as its bank does.
fn rows_of(lane: &Digital, at: [Option<Tick>; 2], named: &BTreeMap<RowAt, String>) -> Vec<Row> {
    let shot = naming_one(&lane.captures, at).map(|placed| &placed.shot);
    let row = |channel: u16| {
        let taken = shot.and_then(|shot| shot.rows.get(usize::from(channel)));
        let number = taken.map_or_else(|| format!("[{channel}]"), |row| row.channel.get().to_string());
        // the names given are of this project's own lanes
        let given = lane.lane.project.is_none().then(|| named.get(&(lane.lane.track, Index::new(channel)))).flatten();
        let signal = lane.names.get(usize::from(channel)).map(String::as_str);
        let own = taken
            .map(|row| row.name.as_str())
            .into_iter()
            .chain(signal)
            .map(str::trim)
            .find(|name| !name.is_empty());
        Row {
            name: given.map(String::as_str).or(own).unwrap_or(&number).to_owned(),
            is_given: given.is_some(),
            number,
        }
    };
    (0..lane.rows).map(row).collect()
}

/// The names of the rows of the series of bits by the label of their lane: where lanes of one label call a row differently, its
/// number.
fn by_label(lanes: &[(&Digital, Vec<Row>)]) -> BTreeMap<String, Vec<String>> {
    let mut all: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let lanes: Vec<&(&Digital, Vec<Row>)> = lanes.iter().filter(|(lane, _)| !lane.is_bank()).collect();
    for (lane, rows) in &lanes {
        let names = all.entry(lane.label.clone()).or_default();
        for (at, row) in rows.iter().enumerate() {
            match names.get_mut(at) {
                None => names.push(row.name.clone()),
                Some(name) if *name != row.name => name.clone_from(&row.number),
                Some(_) => {}
            }
        }
    }
    // eventfull numbers the rows of any other digital lane itself
    let is_named = |(lane, rows): &&(&Digital, Vec<Row>)| !lane.captures.is_empty() || rows.iter().any(|row| row.is_given);
    all.retain(|label, _| lanes.iter().any(|one| one.0.label == *label && is_named(one)));
    all
}

/// The entry of the menu of `lane` that renames its row `at`.
fn entry(lane: LaneTrack, at: usize, row: &Row) -> LaneAction {
    // a lane that no analyzer captured numbers its rows in brackets
    let number = row.number.trim_matches(['[', ']']);
    let label = if row.name == row.number {
        format!("Channel {number}")
    } else {
        format!("{} (channel {number})", row.name)
    };
    LaneAction {
        id: format!("{RENAME_ID}{at}"),
        label,
        hover: "Type another name for this row, for every capture on the lane. The device is not told".to_owned(),
        off: lane.project.is_some().then(|| OTHER_PROJECT.to_owned()),
        menu: vec![ROW_RENAME.to_owned()],
        ..LaneAction::default()
    }
}

/// Where the body of `digital` is on screen where time runs as `o` says, and from where to where its rows reach across it.
fn rows_on_screen(timeline: &Timeline, digital: &Digital, o: Orientation) -> Option<(Rect, [f32; 2])> {
    let lane = digital.lane;
    if digital.is_bank() {
        let body = timeline.view_lane_rect(&view_id(lane.track))?;
        return Some((body, [0.0, across_of(body, o)]));
    }
    let Body::Series(body) = timeline.body(lane)? else { return None };
    let (first, last) = (body.lanes.first()?, body.lanes.last()?);
    #[expect(clippy::cast_possible_truncation, reason = "points on screen")]
    let across = [first.across0 as f32, last.across1 as f32];
    Some((timeline.lane_rect(lane)?, across))
}

/// How far `body` reaches across time, which runs as `o` says.
fn across_of(body: Rect, o: Orientation) -> f32 {
    match o {
        Orientation::Horizontal => body.height(),
        Orientation::Vertical => body.width(),
    }
}

/// The start of the row of `channel` on `digital`, where time runs as `o` says.
fn row_on_screen(timeline: &Timeline, digital: &Digital, (channel, o): (Index<Channel, u16>, Orientation)) -> Option<egui::Pos2> {
    let lane = digital.lane;
    if digital.is_bank() {
        let (rect, [_, across]) = rows_on_screen(timeline, digital, o)?;
        let frame = Frame { rect, o, k: 1.0, pixels: PixelGrid::POINTS };
        // the rows of single wires are all of one size
        return Some(frame.pt(0.0, across * f32::from(channel.get()) / f32::from(digital.rows.max(1))));
    }
    let Body::Series(body) = timeline.body(lane)? else { return None };
    let row = body.lanes.get(usize::from(channel.get()))?;
    let rect = timeline.lane_rect(lane)?;
    let frame = Frame { rect, o, k: 1.0, pixels: PixelGrid::POINTS };
    #[expect(clippy::cast_possible_truncation, reason = "points on screen")]
    Some(frame.pt(0.0, row.across0 as f32))
}

/// Draws a line `across` the rows of the lane `digital`, the `nth`, at each trigger the window of `view` shows, and tells
/// about it under the pointer. Nothing is drawn beside `lanes`.
fn triggers(
    ui: &Ui,
    theme: &Theme,
    (nth, digital): (usize, &Digital),
    (frame, [from, to], lanes): (&Frame, [f32; 2], Rect),
    view: &ViewState,
) {
    let (Some(viewport), Ok(visible)) = (Viewport::new(frame.len()), view.visible()) else {
        return;
    };
    let clip = frame.rect.intersect(lanes).intersect(ui.clip_rect());
    let painter = ui.painter().with_clip_rect(clip);
    let stroke = Stroke::new(theme.sizes.emphasis_px, theme.colors.accent);
    let mut last = f64::NEG_INFINITY;
    for (at, placed) in digital.captures.iter().enumerate() {
        let Some(tick) = placed.triggered().filter(|tick| (visible.start()..=visible.end()).contains(tick)) else {
            continue;
        };
        let Ok(px) = view.px_at_tick(tick, viewport) else { continue };
        if (px - last).abs() < APART_PX {
            continue;
        }
        last = px;
        painter.line_segment([frame.sharp(px, from), frame.sharp(px, to)], stroke);
        let near = frame.rect(px - REACH_PX, px + REACH_PX, from, to).intersect(clip);
        // hover only: a click and a drag stay the lane's
        let response = ui.interact(near, ui.scope_id().with(("sw-logic-trigger", nth, at)), Sense::hover());
        let when = Nanos::new(tick.0);
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, format!("{TRIGGER_LABEL} at {when:#}")));
        response.on_hover_ui(|ui| {
            let mut card = Card::new(ui, theme);
            card.title(TRIGGER_LABEL, eventfull_view::card::Mark::None, "");
            if !placed.shot.trigger.is_empty() {
                card.text(&format!("waited for: {}", placed.shot.trigger));
            }
            card.line(&format!("at {when:#}"));
            card.note("the sample the capture triggered on");
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_capture::TickSpan;
    use sw_commands::LogicRow;

    const TRACK: TrackId = TrackId(7);

    /// A capture from `start` to `end` whose channels 4, 5 and so on have `names`.
    fn placed((start, end): (i64, i64), names: &[&str]) -> Placed {
        let rows = names
            .iter()
            .zip(4..)
            .map(|(name, channel)| LogicRow { channel: Index::new(channel), name: (*name).to_owned() });
        let shot = LogicShot {
            clock: ClockKey(7),
            span: TickSpan::new(Tick(0), Tick(end - start)).expect("in order"),
            rows: rows.collect(),
            triggered: Some(Tick(1)),
            trigger: "now".to_owned(),
        };
        Placed { shift: Ticks(start), shot: Arc::new(shot) }
    }

    fn lane(track: TrackId, captures: Vec<Placed>) -> Digital {
        let lane = LaneTrack { track, project: None, run: None };
        Digital {
            lane,
            label: "logic:4-5".to_owned(),
            rows: 2,
            names: Vec::new(),
            runs: Vec::new(),
            captures,
        }
    }

    fn names(lane: &Digital, at: [Option<Tick>; 2], named: &BTreeMap<RowAt, String>) -> Vec<String> {
        rows_of(lane, at, named).into_iter().map(|row| row.name).collect()
    }

    #[test]
    fn the_capture_pointed_at_names_the_rows_then_that_at_the_cursor_then_the_last() {
        let lane = lane(TRACK, vec![placed((0, 100), &["CS", "SCK"]), placed((200, 300), &["TX", "RX"])]);
        let none = BTreeMap::new();
        assert_eq!(names(&lane, [None, None], &none), ["TX", "RX"], "the last");
        assert_eq!(names(&lane, [Some(Tick(50)), Some(Tick(250))], &none), ["CS", "SCK"], "under the pointer");
        assert_eq!(names(&lane, [Some(Tick(150)), Some(Tick(50))], &none), ["CS", "SCK"], "the pointer is on none");
        assert_eq!(lane.captures[1].triggered(), Some(Tick(201)), "in the time of the session");
    }

    #[test]
    fn a_row_without_a_name_is_the_number_of_its_channel_and_a_name_given_wins() {
        let lane = lane(TRACK, vec![placed((0, 100), &["", "SCK"])]);
        let mut named = BTreeMap::new();
        assert_eq!(names(&lane, [None, None], &named), ["4", "SCK"]);
        named.insert((TRACK, Index::new(1)), "clock".to_owned());
        assert_eq!(names(&lane, [None, None], &named), ["4", "clock"]);
        let bare = self::lane(TRACK, Vec::new());
        assert_eq!(names(&bare, [None, None], &named), ["[0]", "clock"], "a lane that no analyzer captured");
    }

    #[test]
    fn a_bank_of_a_file_names_the_rows_that_no_capture_does() {
        let mut lane = lane(TRACK, Vec::new());
        lane.names = vec!["clk".to_owned(), String::new()];
        let mut named = BTreeMap::new();
        assert_eq!(names(&lane, [None, None], &named), ["clk", "[1]"]);
        named.insert((TRACK, Index::new(0)), "clock".to_owned());
        assert_eq!(names(&lane, [None, None], &named), ["clock", "[1]"], "a name given wins");
        lane.captures = vec![placed((0, 100), &["CS", "SCK"])];
        assert_eq!(names(&lane, [None, None], &BTreeMap::new()), ["CS", "SCK"], "so does that of a capture");
    }

    #[test]
    fn lanes_of_one_label_that_disagree_show_the_number() {
        let (none, at) = (BTreeMap::new(), [None, None]);
        let one = lane(TRACK, vec![placed((0, 100), &["CS", "SCK"])]);
        let other = lane(TrackId(8), vec![placed((0, 100), &["CS", "TX"])]);
        let given = by_label(&[(&one, rows_of(&one, at, &none)), (&other, rows_of(&other, at, &none))]);
        assert_eq!(given.get("logic:4-5").map(Vec::as_slice), Some(["CS".to_owned(), "5".to_owned()].as_slice()));
    }
}

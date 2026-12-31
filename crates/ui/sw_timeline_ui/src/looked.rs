//! What a picture of the app shows of its timelines, as text (AI-33, AI-34): the app asks with [look_at] for an area of
//! a window, and each timeline drawn there answers at the end of every frame until [looked] takes the answers.
//!
//! A timeline also tells what an area drawn over it holds, as every widget does (AI-37): its lanes and their time.

use crate::drawn::Drawn;
use egui::{Id, LayerId, Rect, vec2};
use eventfull_timeline::active::TimelineId;
use eventfull_timeline::widget::{Timeline, UnderItem, UnderTrack, UnderValues};
use eventfull_view::ViewState;
use std::sync::Arc;
use sw_across::{Across, WindowId};
use sw_api_types::ww_si::{Count, Nanos};
use sw_api_types::{
    ItemRef, ItemSeenOwned, PICTURE_CHANNELS_MAX, PICTURE_ITEMS_MAX, PICTURE_TRACKS_MAX, PictureRect, ProposedTime, RunId, SessionId,
    SessionTime, TimeFrom, TimeRange, TimelineSeenOwned, TrackId, TrackRef, TrackSeenOwned, ValueRange, ValuesSeenOwned, WidgetSourceOwned,
    cut_list, cut_text,
};
use sw_capture::eventfull_store::describe;
use sw_capture::{Captures, ClockKey, Tick};
use sw_commands::Commands;
use sw_linked_ui::names::lane_name;
use ve_picture::{Holds, Told};

/// What the timeline is, as an area over it names it.
const KIND: &str = "timeline";

/// Most looks on their way at once; the oldest goes.
const LOOKS_MAX: usize = 8;

/// An area of a window to tell of.
#[derive(Clone)]
pub struct Look {
    window: WindowId,
    /// In the window's points.
    area: Rect,
    /// The layer the timelines are on; `None` for those of every layer.
    layer: Option<LayerId>,
    /// The shape inside the area, whose items are told: whether it touches a rectangle.
    shape: Option<Arc<Touches>>,
}

/// Whether a shape touches a rectangle.
type Touches = dyn Fn(Rect) -> bool + Send + Sync;

impl Look {
    /// The tracks in `area` of `window`, in its points, without their items.
    pub fn new(window: WindowId, area: Rect) -> Self {
        Self { window, area, layer: None, shape: None }
    }

    /// On `layer` alone.
    pub fn on_layer(self, layer: Option<LayerId>) -> Self {
        Self { layer, ..self }
    }

    /// Of the tracks inside a shape alone, their items too: `touches` says whether it touches a rectangle.
    pub fn inside(self, touches: impl Fn(Rect) -> bool + Send + Sync + 'static) -> Self {
        Self { shape: Some(Arc::new(touches)), ..self }
    }
}

/// What an area shows of one timeline, rectangles in the window's points.
#[derive(Clone, Debug)]
pub struct Looked {
    /// The project it shows.
    pub project: SessionId,
    lanes: Rect,
    range: Option<TimeRange>,
    cursor: Option<SessionTime>,
    tracks: Vec<LookedTrack>,
}

#[derive(Clone, Debug)]
struct LookedTrack {
    rect: Rect,
    /// Where the lane is, without its head, when it is of a camera (CAM-1).
    camera: Option<Rect>,
    seen: TrackSeenOwned,
}

/// What a widget of recorded data tells beside its texts, as the value of its [Told] (AI-37).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shows {
    /// What it is bound to; `None` for the timeline, which shows its whole project.
    pub source: Option<WidgetSourceOwned>,
    /// When what the area covers begins.
    pub time: Option<ProposedTime>,
}

/// A look waiting for its answers.
#[derive(Clone)]
struct Asked {
    key: Id,
    look: Look,
    answers: Vec<(TimelineId, Looked)>,
    /// It is asked again each frame ([keep_looking]).
    is_kept: bool,
}

/// The looks on their way, at any window.
#[derive(Default)]
struct Looks(Vec<Asked>);

impl Looks {
    /// Takes `asked` in; past the limit the oldest that is not kept makes room.
    fn add(&mut self, asked: Asked) {
        if self.0.len() >= LOOKS_MAX {
            let oldest = self.0.iter().position(|asked| !asked.is_kept).unwrap_or_default();
            self.0.remove(oldest);
        }
        self.0.push(asked);
    }
}

/// Asks the timelines for what `look` shows, for [looked] with the same `key`; a second ask with it takes the first's
/// place.
pub fn look_at(ctx: &egui::Context, key: Id, look: Look) {
    let (across, window) = (Across::of(ctx), look.window);
    across.with(|looks: &mut Looks| {
        looks.0.retain(|asked| asked.key != key);
        looks.add(Asked { key, look, answers: Vec::new(), is_kept: false });
    });
    across.wake_window(window);
}

/// What the look `key` showed of the timelines drawn since the last call, and goes on looking at `look`: for a film,
/// which asks at the start of every frame of its window (PLAT-82). It wakes no window. [looked] ends it.
pub fn keep_looking(ctx: &egui::Context, key: Id, look: Look) -> Vec<Looked> {
    Across::of(ctx).with(|looks: &mut Looks| {
        let Some(asked) = looks.0.iter_mut().find(|asked| asked.key == key) else {
            looks.add(Asked { key, look, answers: Vec::new(), is_kept: true });
            return Vec::new();
        };
        asked.look = look;
        core::mem::take(&mut asked.answers).into_iter().map(|(_, looked)| looked).collect()
    })
}

/// What the look `key` showed when each timeline there was last drawn; ends the look.
pub fn looked(ctx: &egui::Context, key: Id) -> Vec<Looked> {
    Across::of(ctx).with(|Looks(all)| {
        let at = all.iter().position(|asked| asked.key == key);
        let answers = at.map_or_else(Vec::new, |at| all.remove(at).answers);
        answers.into_iter().map(|(_, looked)| looked).collect()
    })
}

/// Answers each look at the window `ui` is in from `drawn`, just drawn there.
pub(crate) fn answer(ui: &egui::Ui, commands: &Commands, drawn: &Drawn) {
    tell(ui, commands, drawn);
    let (across, window) = (Across::of(ui.ctx()), WindowId::of(ui.ctx()));
    let looks: Vec<(Id, Look)> = across.with(|Looks(all)| {
        let here = all.iter().filter(|asked| asked.look.window == window);
        here.map(|asked| (asked.key, asked.look.clone())).collect()
    });
    for (key, look) in looks {
        // one that shows no lane answers too: who looks for cameras then knows that it was asked
        let answer = is_seen(ui, &look).then(|| under(commands, On::from(drawn), &look));
        let id = drawn.timeline.id();
        across.with(|Looks(all)| {
            let Some(asked) = all.iter_mut().find(|asked| asked.key == key) else {
                return;
            };
            asked.answers.retain(|(timeline, _)| *timeline != id);
            asked.answers.extend(answer.map(|answer| (id, answer)));
        });
    }
}

/// Tells what an area over the timeline `drawn` in `ui` holds; nothing of one that touches no lane.
fn tell(ui: &egui::Ui, commands: &Commands, drawn: &Drawn) {
    ve_picture::tell(ui, ui.max_rect(), Holds::Recorded, |region| {
        let inside = region.clone();
        let look = Look::new(WindowId::of(ui.ctx()), region.bounds()).inside(move |rect| inside.touches(rect));
        of(commands, On::from(drawn), &look).map(|looked| looked.summed_up())
    });
}

/// Whether `look` is at `ui`: it is on the layer asked for, else not all under windows over it.
fn is_seen(ui: &egui::Ui, look: &Look) -> bool {
    let seen = look.area.intersect(ui.clip_rect());
    if !seen.is_positive() {
        return false;
    }
    if let Some(layer) = look.layer {
        return layer == ui.layer_id();
    }
    let on_top = |at| ui.ctx().layer_id_at(at).is_none_or(|layer| layer == ui.layer_id());
    let shares = [0.1, 0.5, 0.9];
    shares.iter().any(|x| shares.iter().any(|y| on_top(seen.min + seen.size() * vec2(*x, *y))))
}

/// A timeline as last drawn.
#[derive(Clone, Copy)]
pub(crate) struct On<'a> {
    pub(crate) timeline: &'a Timeline,
    pub(crate) captures: &'a Captures,
    pub(crate) view: &'a ViewState,
}

impl<'a> From<&'a Drawn> for On<'a> {
    fn from(drawn: &'a Drawn) -> Self {
        Self {
            timeline: &drawn.timeline,
            captures: &drawn.captures,
            view: &drawn.view,
        }
    }
}

/// What all of a timeline drawn off screen for the session of `commands` shows, rectangles in the picture's points.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn whole(ctx: &egui::Context, commands: &Commands, drawn: On<'_>) -> Option<Looked> {
    of(commands, drawn, &Look::new(WindowId::of(ctx), Rect::EVERYTHING))
}

/// What `look` shows of `drawn`; `None` when it touches none of its lanes.
fn of(commands: &Commands, drawn: On<'_>, look: &Look) -> Option<Looked> {
    Some(under(commands, drawn, look)).filter(|looked| !looked.tracks.is_empty())
}

/// What `look` shows of `drawn`, without a track when it touches none of its lanes.
fn under(commands: &Commands, drawn: On<'_>, look: &Look) -> Looked {
    let lanes = drawn.timeline.bodies_rect().unwrap_or(Rect::NOTHING);
    let under = drawn
        .timeline
        .under_area(look.area, &|rect| look.shape.as_ref().is_none_or(|touches| touches(rect)));
    let range = under.time.and_then(|(from, to)| TimeRange::new(time(from), time(to)).ok());
    let teller = Teller { drawn, look };
    Looked {
        project: commands.focused(),
        lanes: lanes.intersect(look.area),
        range,
        cursor: drawn.view.cursor().map(time),
        tracks: under.tracks.iter().filter_map(|under| teller.track(under)).collect(),
    }
}

/// `tick` of the view's clock: the session's.
fn time(tick: Tick) -> SessionTime {
    SessionTime::new(Nanos::new(tick.0))
}

/// How many of `all` are past `max`, as the wire counts them.
fn past(all: usize, max: usize) -> u32 {
    u32::try_from(all.saturating_sub(max)).unwrap_or(u32::MAX)
}

/// Tells what lies under a look as the API's types.
struct Teller<'a> {
    drawn: On<'a>,
    look: &'a Look,
}

impl Teller<'_> {
    fn track(&self, under: &UnderTrack) -> Option<LookedTrack> {
        let timeline = self.drawn.timeline;
        let lane = [timeline.head_rect(under.lane), timeline.lane_rect(under.lane)]
            .into_iter()
            .flatten()
            .reduce(Rect::union)?;
        let store = self.drawn.captures.store();
        let track = under.track.track;
        let runs = under.track.run.map_or_else(|| sw_jobs::runs_over(store, track), |run| vec![run]);
        let items: &[UnderItem] = if self.look.shape.is_some() { &under.items } else { &[] };
        // a glyph of a lane that merges runs does not say which one it is of
        let only = match *runs {
            [run] => Some(run),
            _ => None,
        };
        // a graph is one number of the track's items, and is named by it
        let graph = timeline.tracks().field(under.lane).and_then(|_| timeline.tracks().get(under.lane));
        let name = graph.map_or_else(|| lane_name(self.drawn.captures, track), |facts| facts.display.clone());
        let clock = runs.first().and_then(|run| self.clock(TrackRef { run: *run, track }));
        let left_out = if self.look.shape.is_some() { under.left_out } else { 0 };
        Some(LookedTrack {
            rect: lane.intersect(self.look.area),
            camera: timeline.lane_rect(under.lane).filter(|_| sw_camera::is_camera_lane(store, track)),
            seen: TrackSeenOwned {
                track: cut_list(runs.iter().map(|run| TrackRef { run: *run, track })),
                name: cut_text(&name),
                rect: PictureRect { x: 0, y: 0, width: 0, height: 0 },
                scale: under.scale.map(|(low, high)| ValueRange { low, high }),
                items: cut_list(items.iter().map(|item| self.item(item, clock, only.map(|run| TrackRef { run, track })))),
                items_left_out: Count::new(past(items.len(), PICTURE_ITEMS_MAX).saturating_add(past(left_out, 0))),
                values: cut_list(under.values.iter().take(PICTURE_CHANNELS_MAX).map(values)),
            },
        })
    }

    /// The clock `track` counts.
    fn clock(&self, track: TrackRef) -> Option<ClockKey> {
        let store = self.drawn.captures.store();
        let described = store.described(track.run).ok()?;
        let def = described.tracks.values().find(|def| describe::track_def_id(def) == track.track)?;
        let clock = described.clocks.get(&def.clock.get())?;
        Some(store.clock_names().name(track.run, clock.key()))
    }

    fn item(&self, under: &UnderItem, clock: Option<ClockKey>, track: Option<TrackRef>) -> ItemSeenOwned {
        // an item whose clock no map ties to the session's has no session time
        let on = |tick| self.drawn.captures.on_session((clock?, tick)).ok().flatten().map(time);
        let range = on(under.start)
            .zip(on(under.end))
            .and_then(|(start, end)| TimeRange::new(start, end.max(start)).ok());
        let first = track.zip(under.ordinals.as_ref());
        ItemSeenOwned {
            first: first.map(|(track, ordinals)| item(track.run, track, ordinals.start)),
            count: Count::new(under.count),
            range,
            text: cut_text(&under.text),
        }
    }
}

fn item(run: RunId, track: TrackRef, ordinal: u64) -> ItemRef {
    ItemRef { run, track: track.track, ordinal }
}

fn values(under: &UnderValues) -> ValuesSeenOwned {
    ValuesSeenOwned {
        channel: u16::try_from(under.channel).unwrap_or(u16::MAX),
        name: under.name.as_deref().map(cut_text),
        range: ValueRange { low: under.low, high: under.high },
        first: under.first,
        last: under.last,
    }
}

impl Looked {
    /// Its lanes by name and the start of their time. What each holds is with the picture of the area.
    fn summed_up(&self) -> Told {
        let names: Vec<&str> = self.tracks.iter().map(|track| track.seen.name.as_str()).collect();
        let lanes = if names.len() == 1 { "lane" } else { "lanes" };
        let time = self.range.map(|range| ProposedTime { at: range.start, from: TimeFrom::Drawing });
        Told::new(KIND, "Timeline")
            .with_line(format!("{} {lanes}: {}", names.len(), names.join(", ")))
            .with_value(Shows { source: None, time })
    }

    /// Where the lane of `track` is, with its head, in the window's points, and what it is called; `None` when it is not
    /// on screen.
    pub fn lane(&self, track: TrackId) -> Option<(Rect, &str)> {
        let is_it = |of: &&LookedTrack| of.seen.track.iter().any(|at| at.track == track);
        self.tracks.iter().find(is_it).map(|found| (found.rect, found.seen.name.as_str()))
    }

    /// Where the lanes of cameras on it are, without their heads, in the window's points.
    pub fn cameras(&self) -> impl Iterator<Item = Rect> {
        self.tracks.iter().filter_map(|track| track.camera)
    }

    /// What the picture `at` places shows of it: `at` gives a rectangle of the window on the picture, `None` off it.
    /// `None` when none of its tracks is on the picture.
    pub fn told(self, at: impl Fn(Rect) -> Option<PictureRect>) -> Option<TimelineSeenOwned> {
        let on = |of: LookedTrack| Some(TrackSeenOwned { rect: at(of.rect)?, ..of.seen });
        let tracks: Vec<_> = self.tracks.into_iter().filter_map(on).collect();
        let whole = tracks.first()?.rect;
        Some(TimelineSeenOwned {
            project: self.project,
            // a picture of heads alone shows no lanes
            rect: at(self.lanes).unwrap_or(PictureRect { width: 0, height: 0, ..whole }),
            range: at(self.lanes).and(self.range),
            cursor: self.cursor,
            tracks_left_out: Count::new(past(tracks.len(), PICTURE_TRACKS_MAX)),
            tracks: cut_list(tracks),
        })
    }
}

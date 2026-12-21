//! The timeline panel (TL-1): the tracks of the session's store on one time axis, drawn by eventfull's timeline. Each
//! recorded stream of a device has a lane, and the Who track shows each act on hardware as a span on its actor's lane
//! (AI-8). Each I2C bus the session made calls on has a lane of its transactions (I2C-2). With no track yet it still
//! draws the ruler, the time axis and the lane area, and the lane area says what will show and offers the ways to
//! start: connect a device, open a project, import a file, the demo; the one not built yet is off with the reason. A
//! click on any of them is the app's to follow ([take_start]), and a file dropped on the lanes starts at [time_at]
//! the pointer (FILE-3). Once File, Import read a file, the view glides to it ([glide_to_runs], FILE-5).
//!
//! A sound file opened into the session draws as a waveform lane; Space with the cursor on it plays it through the
//! sound device (FILE-2, module `play`). Its lane's menu offers Analyse ▸ Spectrogram: the spectrogram shows as a
//! heat-map lane right under it, its settings in that lane's own menu (TL-10, module `analyse`). Any series lane's menu
//! offers Analyse ▸ Bursts: an events lane right under it, its thresholds and presets in its own menu (TL-15, module
//! `bursts`).
//!
//! The commentary lane sits under the ruler (TL-11): the project's comment threads, each a mark at its place. C opens
//! the composer on the selection; a post, reply or resolve there is a command of the session, sent as the person at the
//! window (module `comments`).
//!
//! Any events lane's menu also offers Analyse ▸ Table and Histogram: each opens a widget of the layout bound to the
//! track (TL-18 module `table`, TL-19 module `histogram`). The timeline and those widgets share one view context on
//! the session's clock (module `linked`): a selection, a hover or a highlight in one shows in the others. Any series
//! lane's menu offers Analyse ▸ XY with ▸ each other channel of its run: the XY view, a widget bound to the pair on the
//! same context (TL-262, module `xy`).
//!
//! The panel draws the session's store of the moment: it is built again when a project opens, is saved under a new
//! name or closes (PLAT-8).
//!
//! The panel is a `ve_widget` widget: the shell's open-widget menu offers it, and it takes the session's commands and
//! the wgpu render state from the widgets' context (`sw_panels`).

#[cfg(not(target_arch = "wasm32"))]
mod analyse;
mod app_bar;
#[cfg(not(target_arch = "wasm32"))]
mod bursts;
mod comments;
mod compared;
mod cursor;
mod demo;
mod described;
mod folds;
mod glide;
mod hints;
mod histogram;
mod linked;
mod notes;
mod onto;
#[cfg(not(target_arch = "wasm32"))]
mod play;
mod puck;
#[cfg(not(target_arch = "wasm32"))]
mod rate;
mod table;
mod transport;
mod xy;

use comments::Sending;
use eventfull_gpu::GpuLanes;
use eventfull_time::{Clock, FloatSecs};
use eventfull_timeline::theme::{self, Theme};
use eventfull_timeline::widget::{
    ColourHook, Frame, HeadExtras, LaneActionChosen, LaneActions, LaneNote, SelectionActions, Timeline, UnsavedChosen,
};
use eventfull_view::arrange::NarrowRuler;
use eventfull_view::comments::{CommentView, CommentWriter};
use eventfull_view::heatmap::AxisDirection;
use eventfull_view::series::ValueAxis;
use eventfull_view::{LayoutOwned, PlayClock, ViewState, Window};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use sw_api_types::TrackId;
use sw_api_types::ww_si::{Micros, Millis, Secs};
use sw_capture::eventfull_store::{LaneTrack, Store, StoreError};
#[cfg(not(target_arch = "wasm32"))]
use sw_capture::Captures;
use sw_capture::{ClockKey, Tick, TickSpan};
use sw_commands::Commands;
use sw_jobs::heads::Head;
use sw_panels::Api;
use ve_theme::Tokens;
use ve_widget::context::Context;
use ve_widget::ve_frame::Status;
use ve_widget::{FrameSpec, Owner, Widget, WidgetInfo};

pub use app_bar::{AppBar, app_bar};
pub use demo::{allow_demo, demo_plays_over, end_demo};
pub use described::decoders;
pub use glide::{glide_to_runs, glide_to_session};
pub use hints::{Start, shown_span, take_start, time_at};
pub use onto::{Onto, Zone, onto_at};
pub use puck::{Puck, give_puck, given_puck};
pub use sw_demo::NAME as DEMO_NAME;

/// Whether `widget` is the timeline panel.
pub fn is_timeline(widget: &dyn Widget) -> bool {
    widget.base_title() == INFO.base_title
}
pub use histogram::{EVENT_HISTOGRAM, HistogramWidget};
pub use linked::view_context;
pub use sw_jobs::xy::XY_VIEW;
pub use table::{EVENT_TABLE, EventTableWidget};
pub use transport::{REWIND, STOP, TransportBar, transport};
pub use xy::{SAMPLES_MAX, XyFailure, XyWidget};

/// The widget's entry in the open-widget menu.
const INFO: WidgetInfo = WidgetInfo {
    base_title: "Timeline",
    group_path: "session",
    tags: &["timeline", "tracks", "who", "acts"],
    spawn_fn: || Box::new(TimelinePanel::default()),
};
inventory::submit!(INFO);

/// The session time a fresh panel shows.
const WINDOW_SPAN: Secs<u32> = Secs::new(10);
/// How often a panel that follows the session's time redraws while nothing else moves.
const FOLLOW_REPAINT: Millis<u64> = Millis::new(100);
/// What the panel is headed while the session has no track.
pub const EMPTY_TITLE: &str = "No tracks yet";
/// What the panel is headed while the session has no track and the demo loop plays over it.
pub const DEMO_TITLE: &str = "Demo playing";
/// Id of the empty timeline's action that connects a device.
const CONNECT: &str = "timeline.connect";
/// Id of the empty timeline's action that opens a project.
const OPEN_PROJECT: &str = "timeline.open_project";
/// Id of the empty timeline's action that imports a file.
const IMPORT_FILE: &str = "timeline.import_file";
/// Id of the empty timeline's action that starts the demo.
const DEMO: &str = "timeline.demo";
/// What stands before the cause when the timeline did not draw.
const NOT_DRAWN: &str = "The timeline could not draw";
/// The reference clock's name in the ruler's head.
const CLOCK_NAME: &str = "session time · 1 ns";

/// The timeline panel: every track of the session's store, following the session's time while it records.
#[derive(Default, Serialize, Deserialize)]
pub struct TimelinePanel {
    /// Transient: the session, taken from the context in [Widget::init].
    #[serde(skip)]
    commands: Option<Commands>,
    /// Transient: the session's command API behind its gate, which the commentary lane's changes go to.
    #[serde(skip)]
    api: Option<Api>,
    /// Transient: the commentary lane's changes on their way to the session.
    #[serde(skip)]
    sending: Sending,
    /// Transient: built at the first frame that finds a track in the store.
    #[serde(skip)]
    drawn: Option<Drawn>,
    /// Transient: the last frame found no track in the store.
    #[serde(skip)]
    empty: bool,
    /// Transient: why the last frame drew nothing.
    #[serde(skip)]
    error: Option<String>,
    /// Transient: the panel's owner, the project in front, which a band on its head names while a view of
    /// another project is open (PLAT-68).
    #[serde(skip)]
    owned: linked::Owned,
    /// Transient: the sound device and the player of the file played last.
    #[serde(skip)]
    playback: Playback,
    /// Transient: the analyses of tracks in their lanes' menus, through the session's commands.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    analyses: Option<analyse::Analyses>,
    /// Transient: the cursor last sent to the session's view (AI-5).
    #[serde(skip)]
    cursor: cursor::Shared,
    /// Transient: the zones over a sound lane while a file is dragged over it (FILE-4).
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    onto: onto::Hover,
    /// Transient: the start page's demo loop while the session holds no track (PLAT-56).
    #[serde(skip)]
    demo: demo::Demo,
    /// Transient: whether it is drawn, and its name with the bottom bar's transport (TL-286).
    #[serde(skip)]
    seen: transport::Seen,
}

/// The panel's playback of sound files.
#[cfg(not(target_arch = "wasm32"))]
type Playback = play::Playback;

/// The web build plays no sound: eventfull's player reads and plays on threads of its own.
#[cfg(target_arch = "wasm32")]
#[derive(Default)]
struct Playback;

#[cfg(target_arch = "wasm32")]
impl Playback {
    /// No file ever plays.
    const fn plays(&self) -> bool {
        false
    }

    const fn stop(&mut self) {}

    /// No lane has a player here.
    const fn lane_start(&self) -> Option<Tick> {
        None
    }

    /// No sound device is opened, so none fails.
    const fn fault(&self) -> Option<&str> {
        None
    }
}

/// What the panel draws with: the timeline, its view and layout, and the lane bodies on the GPU.
struct Drawn {
    /// The count of the session's stores it was built on ([Commands::stores]); another count rebuilds it.
    stores: u64,
    timeline: Timeline,
    /// The captures the timeline reads, where a played file's sound is read too.
    #[cfg(not(target_arch = "wasm32"))]
    captures: Captures,
    view: ViewState,
    /// The clock the view's playhead moves by, the timeline's too, so play goes on from a frame drawn to one not.
    clock: Arc<dyn PlayClock>,
    layout: LayoutOwned,
    /// The session's name, which heads the window.
    name: String,
    /// The keeper of a comparison's layout; `None` for a session that is no comparison.
    kept: Option<compared::Kept>,
    /// The span bars' painter; none without a wgpu render state, when only the labels draw.
    lanes: Option<GpuLanes>,
    /// Where the lanes were on screen in the last frame.
    lanes_area: egui::Rect,
    /// Whether the session recorded or a file played at the last frame: follow turns on as either starts, off as it
    /// stops.
    moved: bool,
    /// Who holds the window while the session records.
    replay: transport::Replay,
    /// Where the run ends for the overview strip: the session's time while it records, follows or holds nothing yet,
    /// held still otherwise.
    run_end: Tick,
    /// How the session's gaps fold by default, as last set: a change, such as its first dated run, sets it again.
    folds: Option<folds::Folds>,
    /// The heat-map lanes set falling as they first showed, at most a session's `HEAT_MAPS_MAX` (TL-266): a turn in
    /// a lane's menu after that stands.
    fallen: Vec<TrackId>,
}

/// The host's colour for each project open, read through `commands`, resolved against `ui`'s current theme, for
/// eventfull's lane heads and source badges (PLAT-8, TRK-22).
fn project_colours(ui: &egui::Ui, commands: &Commands) -> ColourHook {
    let tokens = Tokens::of_ui(ui);
    let commands = commands.clone();
    Box::new(move |project| tokens.colors.cat.get(usize::from(commands.project_colour(project)?.get())).copied())
}

/// What the lane of a track on `clock` says of its place: estimated for a project saved before sessions had clocks of
/// their own (PLAT-19); nothing otherwise.
pub(crate) fn estimated_note(clock: ClockKey) -> Option<LaneNote> {
    sw_capture::is_estimated(clock).then(|| LaneNote {
        text: "Place estimated: the project was saved before sessions kept their start in UTC, so this tape is placed \
               by the file's time."
            .to_owned(),
        ..LaneNote::default()
    })
}

impl Drawn {
    fn new(
        commands: &Commands,
        (ctx, cx): (&egui::Context, &Context),
        ((actions, spans), sending): (Menus, &Sending),
        clock: Arc<dyn PlayClock>,
    ) -> Result<Self, String> {
        // Counted first: a store taken after a move is drawn again at the next frame, never missed.
        let stores = commands.stores();
        let captures = commands.captures();
        let key = captures.clock().key();
        let mut view = view_on(captures.clock().clone(), WINDOW_SPAN)?;
        // Nothing moves until the session records or a file plays: an idle session holds the view still.
        view.set_following(false).map_err(|e| e.to_string())?;
        glide::open(&mut view, commands, &linked::view_context(ctx, key))?;
        // TODO(AI-8): put each actor's Who lane beside the device tracks its acts touched.
        let mut timeline = Timeline::new(Arc::clone(captures.store()), ctx, &view);
        timeline.set_play_clock(Arc::clone(&clock));
        timeline.set_decoders(Arc::new(decoders(commands.describers())));
        timeline.set_lane_actions(actions);
        timeline.set_selection_actions(spans);
        timeline.set_lane_notes(Some(notes::lane_notes(Arc::clone(captures.store()), commands.clone())));
        let named = commands.clone();
        timeline.set_run_names(Some(Box::new(move |run| named.file_of(run))));
        timeline.set_comments(Some(CommentView::new(key)));
        timeline.set_comment_writer(sending.outbox(commands).map(|outbox| Box::new(outbox) as Box<dyn CommentWriter>));
        let lanes = sw_panels::render_state(cx).and_then(|rs| GpuLanes::new(ctx, Some(&rs)).ok());
        let (layout, kept) =
            compared::Kept::of(commands).map_or_else(|| (LayoutOwned::new("session"), None), |(layout, kept)| (layout, Some(kept)));
        Ok(Self {
            stores,
            timeline,
            #[cfg(not(target_arch = "wasm32"))]
            captures: captures.clone(),
            view,
            clock,
            layout,
            name: commands.session_name(),
            kept,
            lanes,
            lanes_area: egui::Rect::NOTHING,
            moved: false,
            replay: transport::Replay::default(),
            run_end: Tick(commands.now().raw()),
            folds: None,
            fallen: Vec::new(),
        })
    }

    /// Sets the axis of each heat-map lane of `falling` falling, once, as it first shows (TL-266).
    fn fall(&mut self, falling: &[TrackId]) {
        for &track in falling {
            if !self.fallen.contains(&track) {
                self.layout.lane_mut(track).fixed_axis = AxisDirection::Falling;
                self.fallen.push(track);
            }
        }
    }

    /// Draws a frame of the session at `now`; the entry chosen in a lane's menu and the choice on an unsaved lane's
    /// band, if one was, and where the lanes are on screen. `commands` resolves a comparison's lane heads and source
    /// badges to their project's colour (TRK-22); `heads` says what sets a result lane apart from its siblings
    /// (TL-249).
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        (now, playback): (Now, &mut Playback),
        (commands, heads): (&Commands, &[Head]),
    ) -> Result<(Chosen, egui::Rect), String> {
        self.timeline.set_project_colours(Some(project_colours(ui, commands)));
        #[cfg(not(target_arch = "wasm32"))]
        self.drive(ui.ctx(), playback)?;
        self.follow(now, playback)?;
        let theme = if ui.visuals().dark_mode { Theme::DARK } else { Theme::LIGHT };
        self.glide_to_given(ui.ctx(), commands, &theme)?;
        // The project's name follows a rename and a first save (FILE-14); the demo loop's at rest stands in for it.
        self.name = if now.demo {
            sw_demo::NAME.to_owned()
        } else {
            commands.session_name()
        };
        let frame = Frame {
            title: &self.name,
            clock_name: CLOCK_NAME,
            markers: &[],
            run: self.run(now),
            narrow_ruler: NarrowRuler::AsSet,
        };
        let rect = ui.available_rect_before_wrap();
        let lanes = self.lanes.as_mut().map(|l| l as &mut dyn eventfull_timeline::surface::SurfaceProvider);
        let mut named = |track: LaneTrack, ui: &mut egui::Ui| {
            if let Some(head) = heads.iter().find(|head| head.track == track.track) {
                ui.label(&head.text).on_hover_text(&head.hover);
            }
        };
        let named = (!heads.is_empty()).then_some(&mut named as &mut dyn HeadExtras);
        let response = self
            .timeline
            .show_with(ui, rect, &theme, &mut self.view, &mut self.layout, &frame, lanes, named)
            .map_err(|e| e.to_string())?;
        ui.advance_cursor_after_rect(rect);
        self.lanes_area = hints::lanes_rect(&theme, rect, (&self.layout, &frame), self.timeline.own_bar());
        hints::publish_pointer(ui.ctx(), &self.view, self.lanes_area, self.layout.arrangement.orientation);
        let spanned = response.selection_action.and_then(|id| Some((id, self.view.selection().range()?)));
        Ok(((response.lane_action, response.unsaved, spanned), self.lanes_area))
    }

    /// The run the session at `now` shows. An empty session has none: the overview strip draws no window box over it.
    /// A file placed past the session's time ends the run, so play from a cursor on it does not wrap to the start
    /// (FILE-7).
    fn run(&self, now: Now) -> Option<TickSpan> {
        if now.empty {
            return None;
        }
        TickSpan::new(Tick(0), self.run_end.max(now.runs_end))
    }

    /// Moves `playback`'s player on by a frame, asking `ctx` for the next one while it plays.
    #[cfg(not(target_arch = "wasm32"))]
    fn drive(&mut self, ctx: &egui::Context, playback: &mut Playback) -> Result<(), String> {
        let stage = play::Stage { captures: &self.captures, clock: self.view.clock().key(), ctx };
        playback.drive(&mut self.view, &stage)?;
        if playback.plays() {
            ctx.request_repaint();
        }
        Ok(())
    }

    /// Moves the view with the session at `now`, unless a playhead holds the window ([transport::Replay]), and where
    /// the run ends.
    fn follow(&mut self, now: Now, playback: &Playback) -> Result<(), String> {
        let replays = self.moved && self.view.transport().playing().is_some();
        let moves = now.records || playback.plays() || replays;
        if moves != self.moved {
            self.moved = moves;
            self.view.set_following(moves).map_err(|e| e.to_string())?;
        }
        self.hold(now)?;
        let live = self.replay == transport::Replay::Live;
        if live {
            self.view.follow_to(now.at).map_err(|e| e.to_string())?;
        }
        if now.records || now.empty || (live && self.view.transport().holds()) {
            self.run_end = now.at;
        }
        // past a stopped run, each lane marks the time up to now as not recording (TL-276)
        self.timeline.set_now((!now.empty).then_some(now.at));
        self.fold(now.folds)
    }

    /// Folds the view's gaps as `folds` says, when that changed since the last frame, such as by a first dated run.
    fn fold(&mut self, folds: folds::Folds) -> Result<(), String> {
        if self.folds != Some(folds) {
            self.folds = Some(folds);
            folds.apply(&mut self.view)?;
        }
        Ok(())
    }
}

/// What a frame's person chose: an entry of a lane's menu, Save or Discard on an unsaved lane's band, an entry of the
/// selection's menu with the selected range.
type Chosen = (Option<LaneActionChosen>, Option<UnsavedChosen>, Option<(String, TickSpan)>);

/// The host's entries of a lane's menu and of the selection's.
type Menus = (Option<LaneActions>, Option<SelectionActions>);

/// The session as a frame draws it.
#[derive(Clone, Copy)]
struct Now {
    /// The session's time.
    at: Tick,
    /// Whether the session records.
    records: bool,
    /// Whether its store holds no track yet.
    empty: bool,
    /// Where its last closed run ends, such as a file placed past its time.
    runs_end: Tick,
    /// How its gaps fold by default, by whether it holds a dated run (FILE-13).
    folds: folds::Folds,
    /// Whether the demo loop plays over it, at rest between scenes.
    demo: bool,
}

impl Now {
    /// The start card's title, while the session holds no track.
    fn card(&self) -> Option<&'static str> {
        self.empty.then_some(if self.demo { DEMO_TITLE } else { EMPTY_TITLE })
    }
}

/// A view on `clock` that shows `span` from time 0.
fn view_on(clock: Clock, span: Secs<u32>) -> Result<ViewState, String> {
    let anchor = eventfull_time::AxisAnchor::new(clock.key(), Tick(0));
    let window = Window::new(anchor, FloatSecs::of(0.0), FloatSecs::of(f64::from(span.get()))).map_err(|e| e.to_string())?;
    ViewState::new(clock, window).map_err(|e| e.to_string())
}

/// What the person chose in a frame `shown` drew, and why it was not drawn; over the lanes of a session that holds no
/// track yet, the hints under `card`, their title.
fn chosen(ui: &mut egui::Ui, shown: Result<(Chosen, egui::Rect), String>, card: Option<&str>) -> (Chosen, Option<String>) {
    match shown {
        Ok((chosen, lanes)) => {
            if let Some(title) = card {
                hints::empty(ui, lanes, title);
                ui.ctx().request_repaint_after(Duration::from_millis(FOLLOW_REPAINT.get()));
            }
            (chosen, None)
        }
        Err(error) => {
            ui.label(format!("{NOT_DRAWN}: {error}"));
            ((None, None, None), Some(error))
        }
    }
}

/// Whether `store` holds no track yet, of a run being written or of a finished one the project shows, such as a file
/// opened into the session.
fn holds_none(store: &Store) -> Result<bool, StoreError> {
    let now = store.snapshot()?;
    let shown = store.project().state();
    let closed = shown.runs.values().any(|run| !run.hidden && !run.removed && !run.tracks.is_empty());
    Ok(now.layers.is_empty() && !closed && now.runs.values().all(|run| run.tracks.is_empty()))
}

impl TimelinePanel {
    /// Where `track`'s lane is on screen, when the last frame drew it.
    pub fn lane_rect(&self, track: TrackId) -> Option<egui::Rect> {
        self.drawn.as_ref()?.timeline.lane_rect(track)
    }

    /// The stretches of `track`'s lane the last frame marked not recording, in ticks of the session's clock (TL-276).
    pub fn not_recording(&self, track: TrackId) -> Vec<TickSpan> {
        let Some(drawn) = &self.drawn else { return Vec::new() };
        drawn.timeline.unrecorded(track).into_iter().map(|m| m.span).collect()
    }

    /// The commentary lane's threads, focus and draft, once the panel draws a track.
    pub fn comments(&self) -> Option<&CommentView> {
        self.drawn.as_ref()?.timeline.comments()
    }

    /// Where the commentary lane is on screen, when the last frame drew it.
    pub fn comment_lane_rect(&self) -> Option<egui::Rect> {
        self.drawn.as_ref()?.timeline.comment_lane_rect()
    }

    /// Where the mark of the thread of `root` is on the commentary lane, when the last frame drew it.
    pub fn comment_mark_rect(&self, root: sw_api_types::EntryRef) -> Option<egui::Rect> {
        self.drawn.as_ref()?.timeline.comment_mark_rect(root)
    }

    /// What the last change of the commentary lane that failed came to, until the next one goes through.
    pub fn comment_failed(&self) -> Option<&str> {
        self.sending.failed()
    }

    /// Where the head of `track`'s lane, with its name, was on screen in the last frame; a right-click there opens
    /// its menu.
    pub fn head_rect(&self, track: TrackId) -> Option<egui::Rect> {
        self.drawn.as_ref()?.timeline.head_rect(track)
    }

    /// Where the i button on `track`'s lane name was in the last frame; hovering it shows the lane's relations.
    pub fn info_button(&self, track: TrackId) -> Option<egui::Rect> {
        self.drawn.as_ref()?.timeline.info_button(track)
    }

    /// The lines a hovered head drew in the last frame to the lanes it derives from and those derived from it.
    pub fn lineage_links(&self) -> &[eventfull_timeline::widget::LinkDrawn] {
        self.drawn.as_ref().map_or(&[], |drawn| drawn.timeline.lineage_links())
    }

    /// Whether the last frame drew what the store holds, its reads done.
    pub fn settled(&self) -> bool {
        if let Some(settled) = self.demo.settled() {
            return settled;
        }
        self.drawn.as_ref().map_or(self.empty, |d| d.timeline.settled())
    }

    /// The session time the view shows, once the panel draws.
    pub fn window(&self) -> Option<Window> {
        Some(self.drawn.as_ref()?.view.window())
    }

    /// How the view shows gaps where no track has data, and the shortest it folds, once the panel draws (TL-50).
    pub fn idle(&self) -> Option<(eventfull_view::IdleMode, eventfull_time::FloatSecs)> {
        let view = &self.drawn.as_ref()?.view;
        Some((view.idle(), view.settings().idle_min()))
    }

    /// The UTC of session time 0 the ruler reads dates from, once the panel draws: none in an undated session (FILE-13).
    pub fn wall_zero(&self) -> Option<eventfull_time::Tick> {
        self.drawn.as_ref()?.view.wall_zero()
    }

    /// Whether the view follows the session's time: it does while the session records.
    pub fn follows(&self) -> bool {
        self.drawn.as_ref().is_some_and(|d| d.view.transport().holds())
    }

    /// Where the cursor stood at the last frame, once the panel draws and the cursor is set.
    pub fn cursor(&self) -> Option<Tick> {
        self.drawn.as_ref()?.view.cursor()
    }

    /// Where the lanes were on screen in the last frame, once the panel draws.
    pub fn lanes_rect(&self) -> Option<egui::Rect> {
        Some(self.drawn.as_ref()?.lanes_area)
    }

    /// Whether the session's store held no track at the last frame: the panel says what will show.
    pub fn is_empty(&self) -> bool {
        self.empty
    }

    /// Time into the start page's demo loop while it plays (PLAT-56); none once it stopped or before it began.
    pub fn demo_at(&self) -> Option<Micros<u32>> {
        self.demo.at()
    }

    /// The points of the path the demo loop's XY tile draws, while its scene shows it (PLAT-59).
    pub fn demo_xy_points(&self) -> Option<usize> {
        self.demo.xy_points()
    }

    /// What drawing the demo loop's XY tile took in the last frame, while its scene shows it (PLAT-59).
    pub fn demo_xy_cost(&self) -> Option<eventfull_timeline::xy::XyCost> {
        self.demo.xy_cost()
    }

    /// The value axis each of the demo loop's lanes of `kind` was last drawn on, and how many marks the lane draws
    /// where that axis widened (PLAT-63); empty while no scene shows such a lane.
    pub fn demo_axes(&self, kind: sw_demo::LaneKind) -> Vec<(ValueAxis, usize)> {
        let lanes = self.demo.series_lanes(kind);
        lanes.filter_map(|lane| Some((lane.axis?, lane.widenings.len()))).collect()
    }

    /// Where the demo loop's newest time stands across the view, a share of its width from the left (PLAT-56); none
    /// while no scene shows.
    pub fn demo_place(&self) -> Option<f64> {
        self.demo.place()
    }

    /// Whether a sound file plays.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn plays(&self) -> bool {
        self.playback.plays()
    }

    /// Plays sound files on `device` and runs their player on `wall` while no sound plays, in place of the system's
    /// default device and clock.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_sound_out(&mut self, device: Arc<dyn eventfull_player::AudioOut>, wall: Arc<dyn eventfull_view::PlayClock>) {
        self.playback.out = play::SoundOut::new(device, wall);
    }

    /// Moves the playhead by `clock` from the next session drawn on, in place of the system's clock.
    pub fn set_play_clock(&mut self, clock: Arc<dyn PlayClock>) {
        self.seen.set_clock(clock);
    }

    /// Draws anew when there is nothing drawn yet or the session moved to another store.
    ///
    /// # Errors
    ///
    /// Why nothing can be drawn.
    fn rebuild(&mut self, ctx: &egui::Context, cx: &Context, commands: &Commands) -> Result<(), String> {
        // A project opened, saved under a new name or closed puts the tapes in another store.
        if self.drawn.as_ref().is_some_and(|drawn| drawn.stores != commands.stores()) {
            self.drawn = None;
            self.playback.stop();
        }
        if self.drawn.is_none() {
            let none = holds_none(commands.captures().store()).map_err(|e| e.to_string());
            self.empty = none == Ok(true);
            let menus = self.menus(commands);
            self.drawn = Some(none.and_then(|_| Drawn::new(commands, (ctx, cx), (menus, &self.sending), self.seen.clock()))?);
        }
        Ok(())
    }

    /// The session of `commands` as a frame draws it, once the panel is built.
    fn now(&mut self, commands: &Commands) -> Now {
        // The first track comes without a word to the panel; one that goes leaves the hints again.
        if self.empty || self.drawn.as_ref().is_some_and(|drawn| !drawn.timeline.settled()) {
            self.empty = matches!(holds_none(commands.captures().store()), Ok(true));
        }
        Now {
            at: Tick(commands.now().raw()),
            records: commands.records(),
            empty: self.empty,
            runs_end: commands.runs_end().map_or(Tick(0), |end| Tick(end.raw())),
            folds: folds::Folds::of(commands),
            demo: self.demo.plays(),
        }
    }

    /// The entries the panel puts in a lane's menu and in the selection's (TL-255), over the session's store.
    #[cfg(not(target_arch = "wasm32"))]
    fn menus(&self, commands: &Commands) -> Menus {
        let Some(analyses) = &self.analyses else { return (None, None) };
        let spans = analyse::Analyses::span_actions(commands.clone());
        (Some(analyses.actions(Arc::clone(commands.captures().store()))), Some(spans))
    }

    /// What the head of each result lane with siblings says (TL-249).
    #[cfg(not(target_arch = "wasm32"))]
    fn heads(&self) -> Vec<Head> {
        self.analyses.as_ref().map(analyse::Analyses::heads).unwrap_or_default()
    }

    /// The tracks of the heat maps whose lowest bin draws on top (TL-266).
    #[cfg(not(target_arch = "wasm32"))]
    fn falling(&self) -> Vec<TrackId> {
        self.analyses.as_ref().map(analyse::Analyses::falling).unwrap_or_default()
    }

    /// The web build makes no heat map.
    #[cfg(target_arch = "wasm32")]
    fn falling(&self) -> Vec<TrackId> {
        Vec::new()
    }

    /// The web build analyses nothing: no head has siblings to tell apart.
    #[cfg(target_arch = "wasm32")]
    fn heads(&self) -> Vec<Head> {
        Vec::new()
    }

    /// The web build puts no entries in a lane's menu or the selection's: it opens no sound file to analyse.
    #[cfg(target_arch = "wasm32")]
    fn menus(&self, _commands: &Commands) -> Menus {
        (None, None)
    }

    /// What the last analysis command that failed came to.
    fn analysis_failed(&self) -> Option<&str> {
        #[cfg(not(target_arch = "wasm32"))]
        return self.analyses.as_ref().and_then(analyse::Analyses::failed);
        #[cfg(target_arch = "wasm32")]
        return None;
    }

    /// What the last keep of a comparison's layout that failed came to.
    fn layout_failed(&self) -> Option<&str> {
        self.drawn.as_ref()?.kept.as_ref()?.failed()
    }

    /// Why the last frame drew nothing, if it did not.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

/// Takes the answers of `analyses` and runs what was `chosen`: an entry in a lane's menu over `store`, a discard of
/// an unsaved result.
#[cfg(not(target_arch = "wasm32"))]
fn analysed(analyses: &mut analyse::Analyses, ctx: &egui::Context, chosen: &Chosen, store: &Arc<Store>) {
    analyses.poll(ctx, store);
    if let Some(entry) = &chosen.0 {
        analyses.choose(entry, store);
    }
    if let Some(unsaved) = &chosen.1 {
        analyses.unsaved(unsaved);
    }
    if let Some((id, range)) = &chosen.2 {
        analyses.analyse_span(id, *range, store);
    }
    // The store says nothing to the panel while a spectrogram grows.
    if analyses.computing() {
        ctx.request_repaint_after(Duration::from_millis(FOLLOW_REPAINT.get()));
    }
}

#[typetag::serde]
impl Widget for TimelinePanel {
    fn init(&mut self, cx: &Context) {
        self.commands = sw_panels::commands(cx);
        self.owned.init(cx);
        self.api = sw_panels::api(cx);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.analyses = self.api.clone().map(analyse::Analyses::new);
        }
    }

    fn base_title(&self) -> &'static str {
        INFO.base_title
    }

    fn logic(&mut self, cx: &Context) {
        if let Some(ctx) = sw_panels::egui_context(cx) {
            self.play_unseen(&ctx, cx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &Context, id: egui::Id) {
        let Some(commands) = self.commands.clone() else {
            ui.label("No session: the timeline shows the tracks of an open session.");
            return;
        };
        if !theme::install_fonts(ui.ctx()) {
            ui.ctx().request_repaint();
            return;
        }
        let key = self.seen.draw(ui.ctx());
        if let Err(error) = self.rebuild(ui.ctx(), cx, &commands) {
            ui.label(format!("{NOT_DRAWN}: {error}"));
            self.error = Some(error);
            return;
        }
        let heads = self.heads();
        let falling = self.falling();
        let now = self.now(&commands);
        let Some(drawn) = &mut self.drawn else { return };
        self.sending.frame(ui, self.api.as_ref());
        let session = demo::Session {
            empty: now.empty,
            records: now.records,
            id: commands.focused(),
            snapshots: commands.snapshots(),
        };
        let mut ask = transport::take(ui.ctx(), key);
        if self.demo.frame(ui, (cx, id), (&session, &mut ask), &drawn.view) {
            transport::publish(ui.ctx(), key, self.demo.transport());
            return;
        }
        // the loop starts and ends in its frame
        let now = Now { demo: self.demo.plays(), ..now };
        let card = now.card();
        let hosting = app_bar::Hosting::begin(ui.ctx(), id, &mut drawn.timeline);
        let steered = drawn.steer(ui.ctx(), id);
        let asked = drawn.asked(ask, (now, self.playback.lane_start()));
        drawn.fall(&falling);
        let shown = drawn.show(ui, (now, &mut self.playback), (&commands, &heads));
        // the timeline's own keys play, pause and stop too
        let asked = asked.and(drawn.hold(now));
        hosting.end(ui.ctx(), drawn.timeline.bar_parts());
        let at_rest = self.demo.plays().then(|| self.demo.transport());
        transport::publish(ui.ctx(), key, at_rest.unwrap_or_else(|| transport::State::of(&drawn.view, drawn.run(now))));
        let (chosen, not_drawn) = chosen(ui, shown, card);
        let rests = (drawn.view.cursor(), drawn.view.transport().holds() || self.playback.plays());
        let unshared = self.cursor.frame(ui.ctx(), self.api.as_ref(), rests);
        self.error = unshared.or(steered.err()).or(asked.err()).or(not_drawn);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(analyses) = &mut self.analyses {
            analysed(analyses, ui.ctx(), &chosen, drawn.captures.store());
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.onto.frame(
            ui,
            self.api.as_ref(),
            (&drawn.timeline, drawn.captures.store(), drawn.layout.arrangement.orientation),
        );
        #[cfg(target_arch = "wasm32")]
        debug_assert!(chosen.0.is_none(), "the web build puts no entries in a lane's menu");
        #[cfg(target_arch = "wasm32")]
        debug_assert!(chosen.2.is_none(), "the web build puts no entries in the selection's menu");
        if let Some(kept) = &mut drawn.kept {
            kept.frame(ui.ctx(), self.api.as_ref(), &drawn.layout);
        }
        if drawn.view.transport().holds() {
            ui.ctx().request_repaint_after(Duration::from_millis(FOLLOW_REPAINT.get()));
        }
    }

    fn owner(&self) -> Option<Owner> {
        let commands = self.commands.as_ref()?;
        self.owned.owner(commands, commands.focused())
    }

    fn frame_spec(&self) -> FrameSpec {
        let led = match (&self.error, self.drawn.as_ref().map(|d| d.lanes.is_some())) {
            (Some(error), _) => Some((Status::Crit, error.clone())),
            (None, Some(false)) => Some((Status::Warn, "no GPU: lanes show their labels only".to_owned())),
            _ => self
                .playback
                .fault()
                .map(|fault| (Status::Warn, format!("{fault}: sound files play without sound")))
                .or_else(|| self.analysis_failed().map(|failed| (Status::Warn, failed.to_owned())))
                .or_else(|| self.layout_failed().map(|failed| (Status::Warn, failed.to_owned())))
                .or_else(|| self.demo.failed().map(|failed| (Status::Warn, failed.to_owned()))),
        };
        FrameSpec {
            led,
            about: "The session's tracks on one time axis: a lane per recorded stream. The Who track shows each act on hardware, a lane per actor. Space, or Play in the bottom bar, moves the playhead over the tracks from the cursor; a lane's menu offers what it can be analysed with.".to_owned(),
            flush: true,
            ..FrameSpec::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::estimated_note;
    use sw_capture::{HOST_CLOCK, SessionClock, Tick};

    #[test]
    fn only_a_track_of_a_project_saved_before_clocks_says_its_place_is_estimated() {
        let note = estimated_note(HOST_CLOCK).expect("a note on the old host clock");
        assert!(note.summary().starts_with("Place estimated"), "{}", note.summary());
        assert_eq!(estimated_note(SessionClock::new([1; 16], Tick(0)).key()), None, "a session's own clock");
    }
}

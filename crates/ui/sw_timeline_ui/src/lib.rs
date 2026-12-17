//! The timeline panel (TL-1): the tracks of the session's store on one time axis, drawn by eventfull's timeline. Each
//! recorded stream of a device has a lane, and the Who track shows each act on hardware as a span on its actor's lane
//! (AI-8). Each I2C bus the session made calls on has a lane of its transactions (I2C-2). With no track yet it says
//! what will show and offers the ways to start: connect a device, open a capture, the demo; the ones not built yet are
//! off with the reason. A click on connect is the app's to follow ([take_start]).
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
//! the session's clock (module `linked`): a selection, a hover or a highlight in one shows in the others.
//!
//! The panel draws the session's store of the moment: it is built again when a project opens, is saved under a new
//! name or closes (PLAT-8).
//!
//! The panel is a `ve_widget` widget: the shell's open-widget menu offers it, and it takes the session's commands and
//! the wgpu render state from the widgets' context (`sw_panels`).

mod act;
#[cfg(not(target_arch = "wasm32"))]
mod analyse;
mod burst;
#[cfg(not(target_arch = "wasm32"))]
mod bursts;
mod comments;
mod histogram;
mod i2c;
mod linked;
#[cfg(not(target_arch = "wasm32"))]
mod play;
#[cfg(not(target_arch = "wasm32"))]
mod rate;
mod table;
mod uart;

use comments::Sending;
use eventfull_gpu::GpuLanes;
use eventfull_timeline::theme::{self, Theme};
use eventfull_timeline::widget::{Frame, LaneActionChosen, LaneActions, LaneNote, Timeline};
use eventfull_view::arrange::NarrowRuler;
use eventfull_view::comments::{CommentView, CommentWriter};
use eventfull_view::{LayoutOwned, ViewState, Window};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use sw_api_types::TrackId;
use sw_api_types::ww_si::{Millis, Secs};
use sw_capture::eventfull_store::{Store, StoreError};
use sw_capture::{ClockKey, Tick, TickSpan};
use sw_commands::Commands;
use sw_panels::Api;
use ve_theme::{EmptyAction, EmptyState};
use ve_widget::context::Context;
use ve_widget::ve_frame::Status;
use ve_widget::{FrameSpec, Widget, WidgetInfo};

pub use act::decoders;
pub use histogram::{EVENT_HISTOGRAM, HistogramWidget};
pub use linked::view_context;
pub use table::{EVENT_TABLE, EventTableWidget};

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
/// Id of the empty timeline's action that connects a device.
const CONNECT: &str = "timeline.connect";
/// Id of the empty timeline's action that opens a capture or imports a file.
const OPEN: &str = "timeline.open";
/// Id of the empty timeline's action that starts the demo.
const DEMO: &str = "timeline.demo";
/// What stands before the cause when the timeline did not draw.
const NOT_DRAWN: &str = "The timeline could not draw";
/// The reference clock's name in the ruler's head.
const CLOCK_NAME: &str = "session time · 1 ns";

/// The timeline panel: every track of the session's store, following the session's time until a pan or zoom lets go.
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
    /// Transient: the sound device and the player of the file played last.
    #[serde(skip)]
    playback: Playback,
    /// Transient: the analyses of tracks in their lanes' menus, through the session's commands.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    analyses: Option<analyse::Analyses>,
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
    /// No player ever owns the view's time.
    const fn holds(&self) -> bool {
        false
    }

    const fn stop(&mut self) {}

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
    /// The store the timeline reads, where a played file's sound is read too.
    #[cfg(not(target_arch = "wasm32"))]
    store: Arc<Store>,
    view: ViewState,
    layout: LayoutOwned,
    /// The span bars' painter; none without a wgpu render state, when only the labels draw.
    lanes: Option<GpuLanes>,
}

/// What the lane of a track on `clock` says of its place: estimated for a project saved before sessions had clocks of
/// their own (PLAT-19); nothing otherwise.
fn estimated_note(clock: ClockKey) -> Option<LaneNote> {
    sw_capture::is_estimated(clock).then(|| LaneNote {
        text: "Place estimated: the project was saved before sessions kept their start in UTC, so this tape is placed \
               by the file's time."
            .to_owned(),
        written_by: Vec::new(),
    })
}

impl Drawn {
    fn new(
        commands: &Commands,
        ctx: &egui::Context,
        cx: &Context,
        (actions, sending): (Option<LaneActions>, &Sending),
    ) -> Result<Self, String> {
        // Counted first: a store taken after a move is drawn again at the next frame, never missed.
        let stores = commands.stores();
        let captures = commands.captures();
        let clock = captures.clock().clone();
        let key = clock.key();
        let anchor = eventfull_time::AxisAnchor::new(key, Tick(0));
        let window = Window::new(
            anchor,
            eventfull_time::FloatSecs::of(0.0),
            eventfull_time::FloatSecs::of(f64::from(WINDOW_SPAN.get())),
        )
        .map_err(|e| e.to_string())?;
        let mut view = ViewState::new(clock, window).map_err(|e| e.to_string())?;
        view.set_following(true).map_err(|e| e.to_string())?;
        view.link(&linked::view_context(ctx, key)).map_err(|e| e.to_string())?;
        // TODO(AI-8): put each actor's Who lane beside the device tracks its acts touched.
        let mut timeline = Timeline::new(Arc::clone(captures.store()), ctx, &view);
        timeline.set_decoders(Arc::new(decoders()));
        timeline.set_lane_actions(actions);
        timeline.set_lane_notes(Some(Box::new(|facts| estimated_note(facts.clock))));
        timeline.set_comments(Some(CommentView::new(key)));
        timeline.set_comment_writer(sending.outbox(commands).map(|outbox| Box::new(outbox) as Box<dyn CommentWriter>));
        let lanes = sw_panels::render_state(cx).and_then(|rs| GpuLanes::new(ctx, Some(&rs)).ok());
        Ok(Self {
            stores,
            timeline,
            #[cfg(not(target_arch = "wasm32"))]
            store: Arc::clone(captures.store()),
            view,
            layout: LayoutOwned::new("session"),
            lanes,
        })
    }

    /// Draws a frame; the entry chosen in a lane's menu, if one was.
    fn show(&mut self, ui: &mut egui::Ui, now: Tick, playback: &mut Playback) -> Result<Option<LaneActionChosen>, String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let stage = play::Stage {
                store: &self.store,
                clock: self.view.clock().key(),
                ctx: ui.ctx(),
            };
            playback.drive(&mut self.view, &stage)?;
            if playback.plays() {
                ui.ctx().request_repaint();
            }
        }
        // A file's player owns the view's time while it holds: the window follows its playhead, not the session's.
        if !playback.holds() {
            self.view.follow_to(now).map_err(|e| e.to_string())?;
        }
        let theme = if ui.visuals().dark_mode { Theme::DARK } else { Theme::LIGHT };
        let frame = Frame {
            title: "Session",
            clock_name: CLOCK_NAME,
            markers: &[],
            run: TickSpan::new(Tick(0), now),
            narrow_ruler: NarrowRuler::AsSet,
        };
        let rect = ui.available_rect_before_wrap();
        let lanes = self.lanes.as_mut().map(|l| l as &mut dyn eventfull_timeline::surface::SurfaceProvider);
        let response = self
            .timeline
            .show(ui, rect, &theme, &mut self.view, &mut self.layout, &frame, lanes)
            .map_err(|e| e.to_string())?;
        ui.advance_cursor_after_rect(rect);
        Ok(response.lane_action)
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

/// What a click on the empty timeline asks of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// Show the Devices page, where a device is connected.
    Connect,
}

/// Where a click on the empty timeline waits for the app, in egui's memory of the frame.
fn start_id() -> egui::Id {
    egui::Id::new("sw_timeline_ui::start")
}

/// What a click on an empty timeline asked since the last call; the app follows it.
pub fn take_start(ctx: &egui::Context) -> Option<Start> {
    ctx.data_mut(|data| data.remove_temp::<Option<Start>>(start_id()).flatten())
}

/// Whether `widget` is the timeline panel.
pub fn is_timeline(widget: &dyn Widget) -> bool {
    widget.base_title() == INFO.base_title
}

/// What the panel says while the session has no track: the ways to start.
fn empty(ui: &mut egui::Ui) {
    let shown = EmptyState::new(EMPTY_TITLE)
        .text(
            "Connect a device, tick its sources in the Sources tool and press Record: its streams show here while they \
             are recorded, and so does each act on hardware. Or open what was recorded before, or try the demo.",
        )
        .action(EmptyAction::new(
            CONNECT,
            "Connect a device",
            "Shows the Devices page: pick a device the WireWeaver hub finds",
        ))
        .action(
            EmptyAction::new(OPEN, "Open a capture or import a file", "Open a saved session or import a CSV file")
                .disabled_because("Comes with captures (PLAT-11) and import (FILE-1): nothing can be opened yet."),
        )
        .action(
            EmptyAction::new(DEMO, "Try the demo", "Record a fake Portwright live, with no hardware")
                .disabled_because("Comes with the demo session (PLAT-10): the app has no fake device yet."),
        )
        .show(ui);
    // TODO(AI-1): a click on open or demo runs its command once the feature behind it exists.
    if shown.clicked.as_deref() == Some(CONNECT) {
        ui.ctx().data_mut(|data| data.insert_temp(start_id(), Some(Start::Connect)));
    }
}

impl TimelinePanel {
    /// Where `track`'s lane is on screen, when the last frame drew it.
    pub fn lane_rect(&self, track: TrackId) -> Option<egui::Rect> {
        self.drawn.as_ref()?.timeline.lane_rect(track)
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

    /// Whether the last frame drew what the store holds, its reads done.
    pub fn settled(&self) -> bool {
        self.drawn.as_ref().map_or(self.empty, |d| d.timeline.settled())
    }

    /// Whether the session's store held no track at the last frame: the panel says what will show.
    pub fn is_empty(&self) -> bool {
        self.empty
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

    /// The entries the panel puts in a lane's menu, over the session's store.
    #[cfg(not(target_arch = "wasm32"))]
    fn lane_actions(&self, commands: &Commands) -> Option<LaneActions> {
        Some(self.analyses.as_ref()?.actions(Arc::clone(commands.captures().store())))
    }

    /// The web build puts no entries in a lane's menu: it opens no sound file to analyse.
    #[cfg(target_arch = "wasm32")]
    fn lane_actions(&self, _commands: &Commands) -> Option<LaneActions> {
        None
    }

    /// What the last analysis command that failed came to.
    fn analysis_failed(&self) -> Option<&str> {
        #[cfg(not(target_arch = "wasm32"))]
        return self.analyses.as_ref().and_then(analyse::Analyses::failed);
        #[cfg(target_arch = "wasm32")]
        return None;
    }

    /// Why the last frame drew nothing, if it did not.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

/// Takes the answers of `analyses` and runs the entry `chosen` in a lane's menu over `store`.
#[cfg(not(target_arch = "wasm32"))]
fn analysed(analyses: &mut analyse::Analyses, ctx: &egui::Context, chosen: Option<&LaneActionChosen>, store: &Store) {
    analyses.poll(ctx);
    if let Some(chosen) = chosen {
        analyses.choose(chosen, store);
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
        self.api = self.commands.clone().map(|commands| Arc::new(commands.served()) as Api);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.analyses = self.commands.clone().map(|commands| analyse::Analyses::new(Arc::new(commands.served())));
        }
    }

    fn base_title(&self) -> &'static str {
        INFO.base_title
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &Context, _id: egui::Id) {
        let Some(commands) = &self.commands else {
            ui.label("No session: the timeline shows the tracks of an open session.");
            return;
        };
        if !theme::install_fonts(ui.ctx()) {
            ui.ctx().request_repaint();
            return;
        }
        // A project opened, saved under a new name or closed puts the tapes in another store.
        if self.drawn.as_ref().is_some_and(|drawn| drawn.stores != commands.stores()) {
            self.drawn = None;
            self.playback.stop();
        }
        if self.drawn.is_none() {
            let none = holds_none(commands.captures().store()).map_err(|e| e.to_string());
            self.empty = none == Ok(true);
            if self.empty {
                self.error = None;
                empty(ui);
                // The first track comes without a word to the panel.
                ui.ctx().request_repaint_after(Duration::from_millis(FOLLOW_REPAINT.get()));
                return;
            }
            let actions = self.lane_actions(commands);
            match none.and_then(|_| Drawn::new(commands, ui.ctx(), cx, (actions, &self.sending))) {
                Ok(drawn) => self.drawn = Some(drawn),
                Err(error) => {
                    ui.label(format!("{NOT_DRAWN}: {error}"));
                    self.error = Some(error);
                }
            }
        }
        let Some(drawn) = &mut self.drawn else { return };
        self.sending.frame(ui, self.api.as_ref());
        let now = Tick(commands.now().raw());
        let chosen = match drawn.show(ui, now, &mut self.playback) {
            Ok(chosen) => {
                self.error = None;
                chosen
            }
            Err(error) => {
                ui.label(format!("{NOT_DRAWN}: {error}"));
                self.error = Some(error);
                None
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(analyses) = &mut self.analyses {
            analysed(analyses, ui.ctx(), chosen.as_ref(), &drawn.store);
        }
        #[cfg(target_arch = "wasm32")]
        debug_assert!(chosen.is_none(), "the web build puts no entries in a lane's menu");
        if drawn.view.transport().holds() {
            ui.ctx().request_repaint_after(Duration::from_millis(FOLLOW_REPAINT.get()));
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        let led = match (&self.error, self.drawn.as_ref().map(|d| d.lanes.is_some())) {
            (Some(error), _) => Some((Status::Crit, error.clone())),
            (None, Some(false)) => Some((Status::Warn, "no GPU: lanes show their labels only".to_owned())),
            _ => self
                .playback
                .fault()
                .map(|fault| (Status::Warn, format!("{fault}: sound files play without sound")))
                .or_else(|| self.analysis_failed().map(|failed| (Status::Warn, failed.to_owned()))),
        };
        FrameSpec {
            led,
            about: "The session's tracks on one time axis: a lane per recorded stream. The Who track shows each act on hardware, a lane per actor. A sound file opened into the session draws as a waveform; Space with the cursor on it plays it, and its lane's menu offers Analyse ▸ Spectrogram.".to_owned(),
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

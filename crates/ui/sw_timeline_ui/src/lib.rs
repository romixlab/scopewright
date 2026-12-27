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
//! window (module `comments`). The project's markers have a lane there too, and show on the ruler and in the overview
//! (TL-366, module `marks`).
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
mod ask;
#[cfg(not(target_arch = "wasm32"))]
mod bursts;
mod comments;
mod compared;
mod cursor;
mod demo;
mod demo_leave;
mod demo_xy;
mod drawn;
#[cfg(not(target_arch = "wasm32"))]
mod exporting;
mod facts;
mod folds;
mod frequency;
mod glide;
mod head;
mod hints;
mod histogram;
mod kept;
#[cfg(not(target_arch = "wasm32"))]
mod lane_asks;
#[cfg(not(target_arch = "wasm32"))]
mod lane_entries;
mod lane_folds;
#[cfg(not(target_arch = "wasm32"))]
mod lane_looks;
#[cfg(not(target_arch = "wasm32"))]
mod lanes_picture;
mod last_frame;
mod levels;
mod linked;
mod live;
mod looked;
mod marks;
mod menus;
mod names;
mod notes;
mod onto;
#[cfg(not(target_arch = "wasm32"))]
mod operators;
#[cfg(not(target_arch = "wasm32"))]
mod pictures;
mod place;
#[cfg(not(target_arch = "wasm32"))]
mod play;
#[cfg(target_arch = "wasm32")]
mod play_web;
#[cfg(not(target_arch = "wasm32"))]
mod portrait;
mod project_look;
mod puck;
#[cfg(not(target_arch = "wasm32"))]
mod rate;
#[cfg(not(target_arch = "wasm32"))]
mod scripted;
mod scripts;
mod selected;
mod shown;
#[cfg(not(target_arch = "wasm32"))]
mod spans;
#[cfg(not(target_arch = "wasm32"))]
mod spectrum;
mod spotlight;
mod stage;
mod stage_panel;
mod start_page;
mod start_script;
mod table;
mod table_context;
#[cfg(not(target_arch = "wasm32"))]
mod to_table;
#[cfg(not(target_arch = "wasm32"))]
mod toasts;
mod transport;
mod ways;
mod xy;
mod xy_look;
mod xy_read;

use comments::Sending;
use drawn::{Chosen, Drawn, Menus, Now};
use eventfull_timeline::active::{self, TimelineId};
use eventfull_timeline::theme;
use eventfull_view::PlayClock;
use eventfull_view::status::LaneState;
use head::Heads;
use hints::Card;
use play::Playback;
#[cfg(target_arch = "wasm32")]
use play_web as play;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use sw_api_types::TrackId;
use sw_api_types::ww_si::Millis;
use sw_capture::Tick;
use sw_capture::eventfull_store::{LaneTrack, Store, StoreError};
use sw_commands::Commands;
use sw_panels::{Api, Home};
use ve_widget::context::Context;
use ve_widget::ve_frame::Status;
use ve_widget::{FrameSpec, Owner, Widget, WidgetInfo};

// what a drawing offers, in the menus of the selection (PLAT-79)

pub use app_bar::{AppBar, WindowTools, app_bar, has_timeline, window_tools};
pub use demo_leave::{allow_demo, demo_plays_over, end_demo};
pub use demo_xy::{DemoXyWidget, demo_xy_scene, is_demo_xy};
pub use glide::glide_to_runs;
pub use hints::{DEMO_TITLE, ELSEWHERE, EMPTY_TITLE, Start, shown_span, take_record, take_start, time_at};
pub use lane_folds::give_lane_folds;
pub use levels::give_levels;
pub use looked::{Look, Looked, Shows, keep_looking, look_at, looked};
pub use marks::{
    MARKER_ENTRY, MARKER_LEAVE, MARKER_NAME, MARKER_REMOVE, MARKER_RENAME, MARKER_SET, PICK_LABEL, PIN_LABEL, TimeAsk, ask_time,
    give_marker_key, take_time_picked,
};
pub use onto::{Onto, Zone, onto_at};
#[cfg(not(target_arch = "wasm32"))]
pub use portrait::Portrait;
pub use project_look::give_project_timeline;
pub use puck::{Puck, forget_puck, give_puck, given_puck};
pub use selected::{
    AreaMade, AreaWanted, HostOffer, drawing_taken, offer_drawing, offer_on_selections, selected_elsewhere, take_agent_wanted,
    take_area_made, take_area_wanted,
};
pub use shown::{is_pointed, point_at};
pub use spotlight::give_spotlight;
pub use stage::{OWN_TITLE, StartShows, give_start_page};
pub use sw_demo::NAME as DEMO_NAME;

/// Whether `widget` is the timeline panel.
pub fn is_timeline(widget: &dyn Widget) -> bool {
    widget.base_title() == INFO.base_title
}
pub use histogram::{EVENT_HISTOGRAM, HistogramWidget};
pub use kept::missing_ui;
pub use linked::{Bound, Drawing, Follow, draws, view_context};
pub use live::Growth;
#[cfg(not(target_arch = "wasm32"))]
pub use spectrum::{SPECTRUM_VIEW, SpectrumWidget};
pub use sw_jobs::xy::XY_VIEW;
pub use table::{EVENT_TABLE, EventTableWidget};
pub use transport::now::{PlayingNow, playing_now};
pub use transport::{BACK, NEXT, RECORD, RECORDING, STOP, THROUGH, TransportBar, transport};
pub use ways::{StartDevice, give_start_devices, keep_to_page_device};
pub use xy::{XyWidget, is_xy};
pub use xy_read::give_xy_samples_max;

/// The widget's entry in the open-widget menu.
const INFO: WidgetInfo = WidgetInfo {
    base_title: "Timeline",
    group_path: "session",
    tags: &["timeline", "tracks", "who", "acts"],
    spawn_fn: || Box::new(TimelinePanel::default()),
};
inventory::submit!(INFO);

/// How often a panel that follows the session's time redraws while nothing else moves.
const FOLLOW_REPAINT: Millis<u64> = Millis::new(100);
/// What stands before the cause when the timeline did not draw.
const NOT_DRAWN: &str = "The timeline could not draw";
/// What the panel says while a sound card records and the timeline plays (TL-376).
const HEARD_BY_A_CARD: &str = "A sound card records while sound plays: a microphone, or an input of the system's own sound, records what the speakers play. Nothing is muted for it and no input is played by itself; headphones or pause keep it out";
/// The timeline panel: every track of the session's store, following the session's time while it records.
#[derive(Default, Serialize, Deserialize)]
pub struct TimelinePanel {
    /// Where it stands in each project it showed: its window, playhead and lane scroll.
    #[serde(default)]
    places: place::Places,
    /// Transient: the session, taken from the context in [Widget::init].
    #[serde(skip)]
    commands: Option<Commands>,
    /// Transient: the window it is in.
    #[serde(skip)]
    home: Home,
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
    /// Transient: the export windows its lanes' menus opened (FILE-15).
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    exports: sw_export_ui::ExportWindows,
    /// Transient: the cursor last sent to the session's view (AI-5).
    #[serde(skip)]
    cursor: cursor::Shared,
    /// Transient: the scripts tied to its places (SCR-13).
    #[serde(skip)]
    scripts: sw_script_track_ui::ScriptTrack,
    /// Transient: its selection and window in the shared view (AI-28).
    #[serde(skip)]
    shown: shown::Shown,
    /// Transient: the zones over a sound lane while a file is dragged over it (FILE-4).
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    onto: onto::Hover,
    /// Transient: its part in the start page, the demo loop included, while the session holds no track (PLAT-56).
    #[serde(skip)]
    start: start_page::StartPage,
    /// Transient: whether it is drawn, and its name with the bottom bar's transport (TL-286).
    #[serde(skip)]
    seen: transport::Seen,
}

/// What the person chose in a frame `shown` drew, and why it was not drawn; over the lanes of a session that holds no
/// track yet, `card`.
fn chosen(ui: &mut egui::Ui, shown: Result<(Chosen, egui::Rect), String>, card: Option<Card>) -> (Chosen, Option<String>) {
    match shown {
        Ok((chosen, lanes)) => {
            if let Some(card) = card {
                card.show(ui, lanes);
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

    /// Moves the playhead by `clock` from the next session drawn on, in place of the system's clock.
    pub fn set_play_clock(&mut self, clock: Arc<dyn PlayClock>) {
        self.seen.set_clock(clock);
    }

    /// Draws anew when there is nothing drawn yet or the session moved to another store.
    ///
    /// # Errors
    ///
    /// Why nothing can be drawn.
    fn rebuild(&mut self, ctx: &egui::Context, commands: &Commands) -> Result<(), String> {
        // A project opened, saved under a new name or closed puts the tapes in another store.
        if self.drawn.as_ref().is_some_and(|drawn| drawn.stores != commands.stores()) {
            self.drawn = None;
            self.playback.stop();
        }
        if self.drawn.is_none() {
            let none = holds_none(commands.captures().store()).map_err(|e| e.to_string());
            self.empty = none == Ok(true);
            let menus = scripts::on_lanes(&self.scripts, commands.clone(), self.menus(commands));
            let named = (self.seen.clock(), self.seen.id());
            let drawn = none.and_then(|_| Drawn::new(commands, (ctx, &self.home), (menus, &self.sending), named, &self.places))?;
            let drawn = self.drawn.insert(drawn);
            if let Some(api) = &self.api {
                drawn.tell_areas(commands, api);
            }
        }
        Ok(())
    }

    /// The session of `commands` as a frame draws it, once the panel is built.
    fn now(&mut self, commands: &Commands) -> Now {
        // The first track comes without a word to the panel; one that goes leaves the hints again.
        if self.empty || self.drawn.as_ref().is_some_and(|drawn| !drawn.timeline.settled()) {
            self.empty = matches!(holds_none(commands.captures().store()), Ok(true));
        }
        self.playback.leave_out(commands.silenced());
        Now {
            at: Tick(commands.now().raw()),
            records: commands.records(),
            empty: self.empty,
            runs: commands.runs_extent(),
            folds: folds::Folds::of(commands),
            demo: self.start.plays(),
        }
    }

    /// The session of `commands` as the start page's demo loop sees it in this frame of the timeline `key`.
    fn demo_session(&self, commands: &Commands, now: Now, key: TimelineId) -> demo::Session {
        demo::Session {
            empty: now.empty,
            records: now.records,
            id: commands.focused(),
            home: self.home.clone(),
            describers: Arc::clone(commands.describers()),
            snapshots: commands.snapshots(),
            timeline: key,
            asking: self.api.clone().map(|api| stage::Asking { api, commands: commands.clone() }),
        }
    }

    /// The entries the panel puts in a lane's menu and in the selection's (TL-255), over the session's store.
    #[cfg(not(target_arch = "wasm32"))]
    fn menus(&self, commands: &Commands) -> Menus {
        let Some(analyses) = &self.analyses else { return (None, None) };
        let spans = analyse::Analyses::span_actions(commands.clone());
        let lanes = exporting::offered_on_lane(lane_asks::offered_on_lane(commands.clone(), analyses.actions(commands.clone())));
        let lanes = lane_looks::offered_on_lane(commands.clone(), lanes);
        let lanes = lane_entries::offered_again(commands.clone(), lanes);
        (Some(lanes), Some(spans))
    }

    /// What the heads of the session's result lanes hold.
    #[cfg(not(target_arch = "wasm32"))]
    fn heads(&self, commands: &Commands) -> Heads {
        let analyses = self.analyses.as_ref();
        analyses
            .map(|analyses| analyses.heads(commands.captures().store(), self.wall_zero()))
            .unwrap_or_default()
    }

    /// The tracks of the heat maps whose lowest bin draws on top (TL-266).
    #[cfg(not(target_arch = "wasm32"))]
    fn falling(&self) -> Vec<TrackId> {
        self.analyses.as_ref().map(analyse::Analyses::falling).unwrap_or_default()
    }

    /// The states of the lanes the store does not tell of: a result that failed, and why (TL-315), or computes
    /// (TL-361), and a recording that waits for its device (REC-19).
    fn lane_states(&self, commands: &Commands) -> Vec<(LaneTrack, LaneState)> {
        let waiting = live::waiting(commands);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(analyses) = &self.analyses {
            let results = analyses.lane_states(commands.captures().store());
            return results.into_iter().chain(waiting).collect();
        }
        waiting.collect()
    }

    /// The web build makes no heat map.
    #[cfg(target_arch = "wasm32")]
    fn falling(&self) -> Vec<TrackId> {
        Vec::new()
    }

    /// The web build analyses nothing: its heads hold nothing.
    #[cfg(target_arch = "wasm32")]
    fn heads(&self, _commands: &Commands) -> Heads {
        Heads::default()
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

    /// Makes the timeline of the session of `commands` ready to draw; `false` where `ui` says why it is not.
    fn prepare(&mut self, ui: &mut egui::Ui, commands: &Commands) -> bool {
        if let Err(error) = self.rebuild(ui.ctx(), commands) {
            ui.label(format!("{NOT_DRAWN}: {error}"));
            self.error = Some(error);
            return false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(analyses) = &mut self.analyses {
            analyses.over(commands);
            analyses.select(self.drawn.as_ref().and_then(|drawn| drawn.view.selection().range()));
        }
        true
    }

    /// What the last keep of the timeline's layout that failed came to.
    fn layout_failed(&self) -> Option<&str> {
        self.drawn.as_ref()?.kept.failed()
    }

    /// Why the last frame drew nothing, if it did not.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[typetag::serde]
impl Widget for TimelinePanel {
    fn init(&mut self, cx: &Context) {
        self.commands = sw_panels::commands(cx);
        self.home = Home::of(cx);
        self.owned.init(&self.home);
        self.api = sw_panels::api(cx, &self.home);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.analyses = self.api.clone().map(analyse::Analyses::new);
        }
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
        self.start.moved();
        if let Some(drawn) = &mut self.drawn {
            drawn.changed_window(ctx);
        }
    }

    fn base_title(&self) -> &'static str {
        INFO.base_title
    }

    fn logic(&mut self, _cx: &Context) {
        if let Some(ctx) = self.home.ctx() {
            self.play_unseen(&ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &Context, id: egui::Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Timeline);
        let Some(commands) = self.commands.clone() else {
            ui.label("No session: the timeline shows the tracks of an open session.");
            return;
        };
        if !theme::install_fonts(ui.ctx()) {
            ui.ctx().request_repaint();
            return;
        }
        let key = self.seen.draw();
        if !self.prepare(ui, &commands) {
            return;
        }
        let heads = self.heads(&commands);
        let falling = self.falling();
        let states = self.lane_states(&commands);
        let now = self.now(&commands);
        let session = self.demo_session(&commands, now, key);
        let Some(drawn) = &mut self.drawn else { return };
        self.sending.frame(ui, self.api.as_ref());
        drawn.marks.send(ui.ctx(), self.api.as_ref());
        let mut ask = transport::take(ui.ctx(), key, Some((&commands, &drawn.view)), &mut self.scripts.asker);
        if self.start.frame(ui, id, (&session, &mut ask), &drawn.view) {
            hints::tell_start(ui.ctx(), session.id);
            transport::publish_start(ui.ctx(), key, self.start.transport());
            return;
        }
        // the loop starts and ends in its frame
        let now = Now { demo: self.start.plays(), ..now };
        let card = self.start.card();
        if sw_panels::tile::header_clicked(ui.ctx()) {
            // the person turned to this tile: the keys and the transport go to its timeline
            active::set(ui.ctx(), key);
        }
        let hosting = app_bar::Hosting::begin(ui.ctx(), id, &mut drawn.timeline);
        let steered = drawn.steer(ui.ctx());
        let asked = drawn.asked(ask, now);
        drawn.fall(&falling);
        drawn.mark(states);
        scripts::before(&mut self.scripts, (ui.ctx(), self.api.as_ref(), &commands), drawn);
        let shown = drawn.show(ui, (now, &mut self.playback), (&commands, &heads));
        // the timeline's own keys play, pause and stop too
        let asked = asked.and(drawn.hold(now));
        self.seen.play_alone(ui.ctx(), &mut drawn.view);
        self.places.keep(drawn, now.records);
        hosting.end(ui.ctx(), drawn.timeline.bar_parts());
        // the loop at rest, or in another timeline
        self.start.publish(ui.ctx(), key, || transport::State::of(&drawn.view, drawn.run(now), now.records));
        transport::now::tell(ui.ctx(), key, (commands.focused(), &drawn.view, self.playback.heard()));
        let (mut chosen, not_drawn) = chosen(ui, shown, card);
        let scripted = scripts::after(&mut self.scripts, (ui, self.api.as_ref(), &commands), (drawn, now), &mut chosen);
        hints::tell_start(ui.ctx(), session.id);
        let moving = drawn.view.transport().holds() || self.playback.plays();
        let unshared = self.cursor.frame(ui.ctx(), self.api.as_ref(), (&drawn.view, moving));
        let unshown = self.shown.frame(ui.ctx(), self.api.as_ref(), (&commands, &mut *drawn, moving), shown::Lanes::Drawn);
        self.error = unshared.or(unshown).or(steered.err()).or(asked.err()).or(scripted.err()).or(not_drawn);
        #[cfg(not(target_arch = "wasm32"))]
        menus::run(
            (self.analyses.as_mut(), &mut self.exports, self.api.as_ref().map(|api| (api, &self.home))),
            (ui, (&commands, &heads, now)),
            &chosen,
            drawn,
        );
        #[cfg(not(target_arch = "wasm32"))]
        self.onto.frame(
            ui,
            self.api.as_ref(),
            (&drawn.timeline, drawn.captures.store(), drawn.layout.arrangement.orientation),
        );
        ask::dragged(ui, &commands, drawn);
        frequency::on_lanes(ui, (&drawn.timeline, drawn.captures.store()), drawn.layout.arrangement.orientation);
        #[cfg(target_arch = "wasm32")]
        menus::none(&chosen);
        let names = drawn.captures.store().clock_names();
        drawn.kept.frame(ui.ctx(), self.api.as_ref(), (&drawn.layout, &names));
        // a recording's lanes grow also in a view that let go of the live edge
        if now.records || drawn.view.transport().holds() {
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
                .or_else(|| self.playback.heard_by_a_card().then(|| (Status::Warn, HEARD_BY_A_CARD.to_owned())))
                .or_else(|| self.analysis_failed().map(|failed| (Status::Warn, failed.to_owned())))
                .or_else(|| self.layout_failed().map(|failed| (Status::Warn, failed.to_owned())))
                .or_else(|| self.start.failed().map(|failed| (Status::Warn, failed))),
        };
        FrameSpec {
            led,
            about: "The session's tracks on one time axis: a lane per recorded stream. The Who track shows each act on hardware, a lane per actor. Space, or Play in the bottom bar, moves the playhead over the tracks from the cursor to the end of a recording, Shift+Space to the end of the project; a lane's menu offers what it can be analysed with.".to_owned(),
            flush: true,
            ..FrameSpec::default()
        }
    }
}

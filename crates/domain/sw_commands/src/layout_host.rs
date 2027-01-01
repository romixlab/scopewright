//! What the `layouts` area needs of the process and its sessions (PLAT-9), and what the app's own windows tell and take of
//! their tiles, widgets, XY views and panel lanes.

use crate::commands::Commands;
use crate::process::Process;
use crate::state::Session;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use sw_actors::{Connection, ProjectKey};
use sw_agent::TileId;
use sw_api_types::{SessionId, TrackId, TrackPair, TrackRef, WidgetRefOwned};
use sw_calls::Leaves;
use sw_capture::Tick;
use sw_layout_commands::layouts::{Arranger, Files};
use sw_layout_commands::panel_lanes::{self, PanelLaneLink, PanelLanes};
use sw_layout_commands::places::{self, Placement, Places, Reveal};
use sw_layout_commands::text::LayoutTexts;
use sw_layout_commands::xy::{XyViewLink, XyViews};
use sw_layout_commands::{LayoutHost, LayoutSession, tiling};
use sw_layouts::Current;
use sw_session::View;
use sw_session_host::lock::locked;
use sw_tiling::{Teller, Tiler, TilesTold, Tiling, Viewer};
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, Error};

impl LayoutSession for Session {
    fn key(&self) -> ProjectKey {
        Self::key(self)
    }

    fn view(&self) -> MutexGuard<'_, View> {
        Self::view(self)
    }

    fn change_view<T>(&self, change: impl FnOnce(&mut View) -> T) -> T {
        Self::change_view(self, change)
    }

    fn publish_presence(&self) {
        Self::publish_presence(self);
    }

    fn ended(&self, project: ProjectKey) -> BoxFuture<'static, ()> {
        Box::pin(Self::ended(self, project))
    }
}

impl LayoutHost for Process {
    fn layout(&self) -> &Mutex<Current> {
        &self.layout
    }

    fn layout_files(&self) -> &Mutex<Option<Arc<Files>>> {
        &self.files
    }

    fn arranger(&self) -> &Mutex<Option<Arc<dyn Arranger>>> {
        &self.arranger
    }

    fn layout_texts(&self) -> &Mutex<LayoutTexts> {
        &self.layout_texts
    }

    fn project_files(&self) -> Vec<PathBuf> {
        crate::app_reads::project_files(self)
    }

    fn xy_views(&self) -> &Mutex<XyViews> {
        &self.xy_views
    }

    fn panel_lanes(&self) -> &Mutex<PanelLanes> {
        &self.panel_lanes
    }

    fn places(&self) -> &Mutex<Places> {
        &self.places
    }

    fn tiling(&self) -> &Mutex<Tiling> {
        &self.tiling
    }

    fn leaves(&self) -> Leaves<'_> {
        Leaves::of(&self.bindings)
    }

    fn viewer(&self, cx: &CallContext) -> Result<Viewer, Error> {
        sw_pictures::viewer(self, cx)
    }

    fn tile_of(&self, connection: Connection) -> Option<TileId> {
        Self::tile_of(self, connection)
    }

    fn session_by_id(&self, id: SessionId) -> Option<Arc<Session>> {
        self.with_sessions(|sessions| sessions.get(id).cloned())
    }

    fn shown_on(self: &Arc<Self>, caller: Connection, project: Option<ProjectKey>) -> Arc<Session> {
        Commands { process: Arc::clone(self), caller, project }.shown()
    }

    fn given(&self, cx: &CallContext, path: &str, file: PathBuf) -> Option<PathBuf> {
        crate::far_reads::given(self, cx, path, file)
    }
}

impl Commands {
    /// Makes a view of `pair` known to the commands for as long as it holds the link.
    pub fn xy_view(&self, pair: TrackPair) -> Arc<XyViewLink> {
        locked(&self.process.xy_views).open(pair)
    }

    /// Makes a small lane known to the commands for as long as its panel holds the link. The lane is of the project this
    /// handle shows, now and later.
    pub fn panel_lane(&self) -> Arc<PanelLaneLink> {
        locked(&self.process.panel_lanes).open((self.caller, self.project))
    }

    /// Where the project this handle reads has `track` recorded at `at` of its session's time, a running recording
    /// included; `None` where it has not: before the first value, in a gap, between two recordings, and where the project
    /// does not read. A value holds until the next one.
    pub fn recorded_at(&self, track: TrackId, at: Tick) -> Option<TrackRef> {
        let session = self.shown();
        let run = panel_lanes::run_at(&*session, track, at).ok().flatten()?;
        // the runs of a compared project are none of this one
        let is_own = session.tapes().run(run).is_some();
        is_own.then_some(TrackRef { run, track })
    }

    /// Takes the projects whose timeline is to come to the front.
    pub fn take_timeline_reveals(&self) -> Vec<SessionId> {
        locked(&self.process.places).take_timelines()
    }

    /// Takes where `widget` opens; `None` for a tab as always.
    pub fn take_placement(&self, widget: &WidgetRefOwned) -> Option<Placement> {
        locked(&self.process.places).take_placement(widget)
    }

    /// The project whose data `widget` shows (DATA-1); `None` for one on a track, a device or data of this PC, and for one
    /// a loaded layout brought.
    pub fn home_of(&self, widget: &WidgetRefOwned) -> Option<SessionId> {
        places::home_of(&*self.process, widget)
    }

    /// Takes the widgets to bring to the front, in the order they were asked for.
    pub fn take_reveals(&self) -> Vec<Reveal> {
        locked(&self.process.places).take_reveals()
    }

    /// Whether a script that play started may move the view of the shown session now: a hand of the person on it is then told
    /// with `view.take_over`.
    pub fn is_toured(&self) -> bool {
        self.shown().view().is_toured()
    }

    /// Lets the `layouts.tiles` commands arrange the app's tiles through `tiler`.
    pub fn use_tiler(&self, tiler: Arc<dyn Tiler>) {
        locked(&self.process.tiling).tiler = Some(tiler);
    }

    /// Notes the tiles of the window `teller` as they are now; `None` once it closed.
    pub fn tell_tiles(&self, teller: Teller, told: Option<TilesTold>) {
        tiling::tell(&*self.process, teller, told);
    }

    /// Takes the widgets a command closed, whose tiles are to close.
    pub fn take_closed(&self) -> Vec<WidgetRefOwned> {
        locked(&self.process.tiling).take_closed()
    }
}

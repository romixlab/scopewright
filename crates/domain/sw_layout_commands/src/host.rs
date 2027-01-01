//! What the area needs of the app that serves it.

use crate::layouts::{Arranger, Files};
use crate::panel_lanes::PanelLanes;
use crate::places::Places;
use crate::text::LayoutTexts;
use crate::xy::XyViews;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use sw_actors::{Connection, ProjectKey};
use sw_agent::TileId;
use sw_api_types::SessionId;
use sw_calls::Leaves;
use sw_layouts::Current;
use sw_recording::{RecordHost, RecordedSession};
use sw_session::View;
use sw_tiling::{Tiling, Viewer};
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, Error};

/// A session that windows show.
pub trait LayoutSession: RecordedSession {
    /// The project it holds now.
    fn key(&self) -> ProjectKey;

    /// What its callers see and select, held for as long as the guard lives.
    fn view(&self) -> MutexGuard<'_, View>;

    /// Runs `change` on the view, and notes a change of it.
    fn change_view<T>(&self, change: impl FnOnce(&mut View) -> T) -> T;

    /// Gives the presence in the view to every caller that follows it.
    fn publish_presence(&self);

    /// Ends once it holds `project` no more.
    fn ended(&self, project: ProjectKey) -> BoxFuture<'static, ()>;
}

/// What the area needs of the app that serves it.
///
/// The gate of the app decided on a call before it comes here. What it left for the command to look at again is in
/// [Self::leaves].
pub trait LayoutHost: RecordHost<Session: LayoutSession> {
    /// The layout of now.
    fn layout(&self) -> &Mutex<Current>;

    /// The saved layouts, once the app gave its folders.
    fn layout_files(&self) -> &Mutex<Option<Arc<Files>>>;

    /// The app shell a layout arranges, once the app gave one.
    fn arranger(&self) -> &Mutex<Option<Arc<dyn Arranger>>>;

    /// What the layouts set as a text took the place of.
    fn layout_texts(&self) -> &Mutex<LayoutTexts>;

    /// The files on disk of the open projects.
    fn project_files(&self) -> Vec<PathBuf>;

    /// The open XY views.
    fn xy_views(&self) -> &Mutex<XyViews>;

    /// The small lanes of the open panels.
    fn panel_lanes(&self) -> &Mutex<PanelLanes>;

    /// Where the widgets just opened go, and those to bring to the front.
    fn places(&self) -> &Mutex<Places>;

    /// What the app's windows tell of their tiles.
    fn tiling(&self) -> &Mutex<Tiling>;

    /// What the gate left for the calls it let through.
    fn leaves(&self) -> Leaves<'_>;

    /// What the caller of `cx` sees of the tiles.
    ///
    /// # Errors
    ///
    /// When nobody knows the caller.
    fn viewer(&self, cx: &CallContext) -> Result<Viewer, Error>;

    /// The tile the program on `connection` runs in.
    fn tile_of(&self, connection: Connection) -> Option<TileId>;

    /// The open session `id`.
    fn session_by_id(&self, id: SessionId) -> Option<Arc<Self::Session>>;

    /// The session a window on `caller` shows now, or the one of `project` for what stays on that.
    fn shown_on(self: &Arc<Self>, caller: Connection, project: Option<ProjectKey>) -> Arc<Self::Session>;

    /// The file to read for the caller of `cx`, who names `path`, found as `file`. For an agent on another PC it is the
    /// one its person was shown; `None` where that is another.
    fn given(&self, cx: &CallContext, path: &str, file: PathBuf) -> Option<PathBuf>;
}

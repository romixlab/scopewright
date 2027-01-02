//! `layouts`: the saved layouts on the shelf of `sw_layouts`, and the widgets of the current one.
//!
//! The current layout is behind a lock; the files are read and written with no lock held. An agent's export and
//! import paths are relative to the layouts folder, which holds the saved layouts in a folder of their own (AI-9). An
//! import reads anywhere the user can while the setting `agents.read_anywhere` is on; an export stays inside the
//! folder unless `agents.write_anywhere` is on, and writes a `.json` file, no part of its path beginning with a dot.
//!
//! A layout keeps the roles a person named or pinned (PLAT-9): a save takes them from the hub area, a load gives
//! them back to it, and the roles find their devices again. It keeps the shell's arrangement too: a save asks the
//! [Arranger] for it, a load hands it over. Without an arranger, as in a headless session, the arrangement stays as
//! it was loaded.
//!
//! A project keeps a layout of its own (PLAT-8): a project's save asks the arranger for the arrangement of the window
//! that shows it, and an open hands the one it kept to the window that will show it.

pub(crate) mod wire;

use crate::belonging::{is_elsewhere, shows_of};
use crate::text::{LayoutTexts, TextLevel};
use crate::tiling::{self, TilesLevel};
use crate::{LayoutHost, LayoutSession as _, panel_lanes, xy};
use std::sync::Arc;
use sw_actors::Access;
use sw_api_types::{
    LAYOUT_NAME_MAX, LookupError, SessionId, SessionSpan, TileNumber, TrackPair, WIDGET_KIND_MAX, WidgetRefOwned, WidgetSourceOwned,
};
use sw_devices::Wanted;
use sw_jobs::Host as _;
use sw_jobs::views::{self, NotShown};
use sw_jobs::xy::XY_VIEW;
use sw_layouts::tiles::{Goes, is_share};
use sw_layouts::{Arrangement, Current, Layout, LayoutName, LayoutsError, Shelf, Source, Widget};
use sw_layouts_api::{
    LAYOUT_PATH_MAX, LAYOUT_WIDGETS_MAX, LAYOUTS_MAX, LayoutError, LayoutInfoOwned, OpenedWidgetOwned, PANEL_LANE_NAME_MAX,
    PANEL_LANES_MAX, PanelLaneLook, PanelLaneOwned, WidgetPlace, XyGrid, XyScreen, XyTube,
};
use sw_paths::Folders;
use sw_recording::cuts::Cut;
use sw_recording::{RecordedSession as _, hub};
use sw_session_api::ChangeKind;
use sw_session_host::calls::{connection, invalid};
use sw_session_host::lock::locked;
use sw_tiling::PutBack;
use wire::{api, info, layout_name, named_role, roles_error, series_channel, source_of, wanted, widget_ref};
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Percent;

/// A layout name as the commands take it.
type Name = MaxLen<String, LAYOUT_NAME_MAX>;
/// A file path as the commands take it.
type Path = MaxLen<String, LAYOUT_PATH_MAX>;
/// What a layouts command answers.
type Reply<T> = Result<T, CallError<LayoutError>>;

/// Longest a save waits for the shell's arrangement.
pub const ARRANGEMENT_WAIT_MAX: SessionSpan = SessionSpan::new(2_000_000_000);

/// Why the arrangement of a window is not known.
pub(crate) const NOT_ARRANGED: &str = "the window did not give its arrangement in time";

/// The app shell a layout arranges: its windows, pages, tiles and panels, in the shell's own form.
pub trait Arranger: Send + Sync {
    /// The shell's arrangement now; `None` once the shell is gone.
    fn arrangement(&self) -> BoxFuture<'static, Option<Arrangement>>;

    /// Arranges the shell as `arrangement` says, on the shell's next frame.
    fn arrange(&self, arrangement: Arrangement);

    /// Arranges the shell as [Self::arrange] does, and keeps each open tile that `arrangement` has as it is now.
    fn arrange_kept(&self, arrangement: Arrangement) {
        self.arrange(arrangement);
    }

    /// The arrangement of the window that shows session `id`'s project, its tiles, tabs and widgets, for the
    /// project to keep at a save (PLAT-8); `None` when no window shows it.
    fn project_arrangement(&self, id: SessionId) -> BoxFuture<'static, Option<Arrangement>>;

    /// Arranges the window that shows session `id`'s project as `arrangement`, the layout the project kept at its
    /// last save, once a window shows it (PLAT-8).
    fn arrange_project(&self, id: SessionId, arrangement: Arrangement);
}

// A layout holds every role a session may have, each with a serial the hub may send.
const _: () = assert!(sw_layouts::ROLES_MAX == sw_devices_api::ROLES_MAX, "a layout holds a session's roles");
const _: () = assert!(sw_layouts::SERIAL_MAX == sw_devices_api::SERIAL_MAX, "a pin holds a hub's serial");
const _: () = assert!(sw_layouts::WIDGETS_MAX == LAYOUT_WIDGETS_MAX, "`widgets` answers every widget of a layout");

/// Refuses a view that draws nothing of the track it is asked for, saying what it lacks.
fn shown(shows: Result<(), NotShown>) -> Reply<()> {
    shows.map_err(|why| {
        CallError::Api(match why {
            NotShown::Unknown => LayoutError::Lookup { lookup: LookupError::UnknownTrack },
            NotShown::NoSamples(track) => LayoutError::NoSamples { track },
            NotShown::NoEvents(track) => LayoutError::NoEvents { track },
            NotShown::NoChannel(track, channels) => LayoutError::NoChannel { track, channels },
        })
    })
}

/// The name of `layouts.import`'s read of the file, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
pub const IMPORT_TASK: &str = "sw-layout-import";

/// The saved layouts and where agents may read and write layout files.
pub struct Files {
    folders: Folders,
    shelf: Shelf,
}

impl Files {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(folders: Folders) -> Self {
        let shelf = Shelf::new(folders.saved_layouts());
        Self { folders, shelf }
    }

    /// The app's folders.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn folders(&self) -> &Folders {
        &self.folders
    }
}

/// The `layouts` area, as the app serves it.
pub struct LayoutsArea<'a, H> {
    process: &'a Arc<H>,
}

impl<'a, H: LayoutHost> LayoutsArea<'a, H> {
    /// Opens a widget of `kind` on the tracks `source` names in `session`, at the place given in the caller's window; refused for
    /// a view that draws nothing of them.
    pub fn open_on(
        &self,
        (cx, session): (&CallContext, &H::Session),
        (kind, source): (MaxLen<String, WIDGET_KIND_MAX>, Option<WidgetSourceOwned>),
        (place, at, share): (Option<WidgetPlace>, Option<TileNumber>, Option<Percent<u8>>),
    ) -> Reply<WidgetRefOwned> {
        let kept = source.clone().map(|source| source_of(source, 1)).transpose()?;
        if !self.current().has_kind(&kind) {
            return Err(CallError::Api(LayoutError::UnknownWidgetKind));
        }
        let store = Arc::clone(session.tapes().captures().store());
        match &source {
            Some(WidgetSourceOwned::Pair(pair)) => shown(views::shows_pair(&store, &kind, *pair))?,
            Some(WidgetSourceOwned::Track(track)) => shown(views::shows(&store, &kind, *track))?,
            _ => {}
        }
        let opened = {
            let mut current = self.current();
            let widget = current.open_widget(&kind, kept).map_err(|e| api(e, 0))?;
            let opened = WidgetRefOwned { kind, source, instance: widget.instance };
            // While the layout is held: who reads the widget from it finds its place.
            crate::places::place(&**self.process, cx, &opened, (place, at, share))?;
            crate::places::settle(&**self.process, &current, &opened, session.id());
            opened
        };
        self.process.note(ChangeKind::Layout);
        Ok(opened)
    }

    pub fn new(process: &'a Arc<H>) -> Self {
        Self { process }
    }

    fn current(&self) -> std::sync::MutexGuard<'_, Current> {
        locked(self.process.layout())
    }

    /// The layout files, or why there are none.
    fn files(&self) -> Result<Arc<Files>, CallError<LayoutError>> {
        locked(self.process.layout_files())
            .clone()
            .ok_or_else(|| Error::unavailable("no folder for layout files").into())
    }

    /// The path the caller may use to `access` `path`: a person's as given, an agent's as its reach allows. An agent
    /// or a script writes a layout file alone.
    fn confined(&self, (cx, access): (&CallContext, Access), files: &Files, (arg, path): (u8, &str)) -> Reply<std::path::PathBuf> {
        let me = self.process.actors().me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
        std::fs::create_dir_all(files.folders.layouts()).map_err(|e| api(LayoutsError::Io(e), 0))?;
        let reach = (self.process.actors().reach(), access);
        let confined = sw_actors::confine_file(me.kind, reach, &files.folders.layouts(), (path, sw_layouts::EXTENSION));
        let file = confined.map_err(|refused| {
            if refused.is_name() {
                invalid(arg, &refused.to_string())
            } else {
                CallError::Api(LayoutError::PathRefused)
            }
        })?;
        if me.kind != sw_api_types::ActorKind::Person && sw_export_programs::closed(&files.folders, &file) {
            return Err(CallError::Api(LayoutError::PathRefused));
        }
        if access == Access::Write {
            return Ok(file);
        }
        self.process.given(cx, path, file).ok_or(CallError::Api(LayoutError::PathRefused))
    }

    /// Notes that the layouts changed, and tells the view of each session the name of the current one.
    pub(crate) fn changed(&self) {
        let name = self.current().name().map(|name| MaxLen::new(name.as_str().to_owned()).expect("a layout name fits"));
        for session in self.process.sessions() {
            session.change_view(|view| view.set_layout(name.clone()));
        }
        self.process.note(ChangeKind::Layout);
    }

    /// The arranger, once the app gave one.
    fn arranger(&self) -> Option<Arc<dyn Arranger>> {
        locked(self.process.arranger()).clone()
    }

    /// Arranges the app's shell as `shell`, where a layout has one and the app gave an arranger.
    fn arrange(&self, shell: Arrangement) {
        if let Some(arranger) = self.arranger()
            && !shell.is_null()
        {
            arranger.arrange(shell);
        }
    }

    /// Takes the shell's arrangement into the current layout, waiting at most [ARRANGEMENT_WAIT_MAX].
    async fn take_arrangement(&self) -> Reply<()> {
        let Some(arranger) = self.arranger() else { return Ok(()) };
        match waited(&**self.process, arranger.arrangement()).await {
            Some(Some(shell)) => self.current().set_shell(shell),
            Some(None) => {}
            None => return Err(Error::unavailable(NOT_ARRANGED).into()),
        }
        Ok(())
    }

    /// Saves the current layout as `name`, a new name with `add`, an existing one without.
    async fn store(&self, name: &Name, add: bool) -> Reply<()> {
        let name = layout_name(name, 0)?;
        let files = self.files()?;
        self.take_arrangement().await?;
        let mut layout = self.current().layout().clone();
        layout.roles = hub::named(&**self.process).into_iter().map(named_role).collect();
        let stored = if add {
            files.shelf.add(&name, &layout)
        } else {
            files.shelf.replace(&name, &layout)
        };
        stored.map_err(|e| api(e, 0))?;
        self.current().saved(name);
        self.changed();
        Ok(())
    }
}

/// What `given` answers, `None` once [ARRANGEMENT_WAIT_MAX] passed on `process`'s clock without an answer.
pub(crate) async fn waited<H: LayoutHost>(process: &H, given: BoxFuture<'static, Option<Arrangement>>) -> Option<Option<Arrangement>> {
    let given = async { Some(given.await) };
    let expired = process.clock().sleep_until(process.clock().now() + ARRANGEMENT_WAIT_MAX);
    futures_lite::future::or(given, async {
        expired.await;
        None
    })
    .await
}

/// What shows the layout of now again, with its roles; `None` while no window shows one.
///
/// # Errors
///
/// The window did not give its arrangement within [ARRANGEMENT_WAIT_MAX].
pub(crate) async fn put_back<H: LayoutHost>(process: &Arc<H>) -> Result<Option<PutBack>, Error> {
    let arranger = locked(process.arranger()).clone();
    let Some(arranger) = arranger else { return Ok(None) };
    let shell = waited(&**process, arranger.arrangement()).await;
    let Some(shell) = shell.ok_or_else(|| Error::unavailable(NOT_ARRANGED))? else {
        return Ok(None);
    };
    let before = locked(process.layout()).clone();
    let roles = hub::named(&**process);
    // the process keeps it: it keeps no process
    let process = Arc::downgrade(process);
    Ok(Some(Arc::new(move || {
        let Some(process) = process.upgrade() else { return };
        let wanted = hub::want(&*process, &roles).map_err(|error| error.to_string());
        if let Err(why) = wanted.and_then(|()| hub::rearrange(&process).map_err(|error| error.to_string())) {
            logweaver_marks::warn!(name: "layouts.roles_kept", "the roles of the layout before are not bound again: {why}", why: str = &why);
        }
        *locked(process.layout()) = before.clone();
        arranger.arrange(shell.clone());
        LayoutsArea::new(&process).changed();
    })))
}

/// The layout for session `id`'s project to keep at a save: the arrangement of the window that shows it (PLAT-8).
/// `None` without an arranger, while no window shows it, or once [ARRANGEMENT_WAIT_MAX] passed: the project then
/// keeps the layout it had.
pub async fn project_layout<H: LayoutHost>(process: &H, id: SessionId) -> Option<Layout> {
    let arranger = locked(process.arranger()).clone()?;
    let shell = waited(process, arranger.project_arrangement(id)).await.flatten()?;
    Some(Layout { shell, ..Layout::default() })
}

/// Hands the layout `session`'s project kept to the window that will show it (PLAT-8). A layout this version
/// does not read, or none, leaves the window as it is.
pub fn arrange_project<H: LayoutHost>(process: &H, session: &H::Session) {
    let Some(arranger) = locked(process.arranger()).clone() else {
        return;
    };
    // Read first: the tapes' lock ends before the shell is called.
    let layout = session.tapes().project_layout();
    match layout {
        Ok(Some(layout)) if !layout.shell.is_null() => arranger.arrange_project(session.id(), layout.shell),
        Ok(_) => {}
        Err(error) => {
            let why = error.to_string();
            logweaver_marks::warn!(name: "layouts.project_unread", "the project's layout is not read: {why}", why: str = &why);
        }
    }
}

impl<H: LayoutHost> sw_layouts_api::Layouts for LayoutsArea<'_, H> {
    type Tiles<'a>
        = TilesLevel<'a, H>
    where
        Self: 'a;

    fn tiles(&self) -> TilesLevel<'_, H> {
        TilesLevel::new(self.process)
    }

    type Text<'a>
        = TextLevel<'a, H>
    where
        Self: 'a;

    fn text(&self) -> TextLevel<'_, H> {
        TextLevel::new(self.process)
    }

    async fn list(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<LayoutInfoOwned>, LAYOUTS_MAX>> {
        let names = self.files()?.shelf.names().map_err(|e| api(e, 0))?;
        let current = self.current();
        let infos = names
            .iter()
            .take(LAYOUTS_MAX)
            .map(|name| info(name.as_str(), current.name() == Some(name), &current));
        Ok(MaxLen::new(infos.collect()).expect("at most LAYOUTS_MAX"))
    }

    async fn current(&self, _cx: &CallContext) -> Reply<LayoutInfoOwned> {
        let current = self.current();
        let name = current.name().map_or("", LayoutName::as_str);
        Ok(info(name, true, &current))
    }

    async fn load(&self, cx: &CallContext, name: Name) -> Reply<()> {
        let cut = Cut::begun(&**self.process, cx, "layouts.load");
        let name = layout_name(&name, 0)?;
        let layout = self.files()?.shelf.read(&name).map_err(|e| api(e, 0))?;
        let me = self.process.actors().me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
        crate::tour::before_load(self.process, cx, me.id).await?;
        let wanted: Vec<Wanted> = layout.roles.iter().map(wanted).collect();
        // any device may get another role
        let _taken = cut.take(None)?;
        hub::want(&**self.process, &wanted).map_err(roles_error)?;
        hub::rearrange(self.process).map_err(|e| Error::internal(e.to_string()))?;
        let shell = layout.shell.clone();
        self.current().loaded(name, layout);
        // this is the layout as it came now
        *locked(self.process.layout_texts()) = LayoutTexts::default();
        self.arrange(shell);
        self.changed();
        Ok(())
    }

    async fn save(&self, _cx: &CallContext, name: Name) -> Reply<()> {
        self.store(&name, true).await
    }

    async fn replace(&self, _cx: &CallContext, name: Name) -> Reply<()> {
        self.store(&name, false).await
    }

    async fn rename(&self, _cx: &CallContext, name: Name, to: Name) -> Reply<()> {
        let (from, to) = (layout_name(&name, 0)?, layout_name(&to, 1)?);
        self.files()?.shelf.rename(&from, &to).map_err(|e| api(e, 1))?;
        self.current().renamed(&from, to);
        self.changed();
        Ok(())
    }

    async fn delete(&self, _cx: &CallContext, name: Name) -> Reply<()> {
        let name = layout_name(&name, 0)?;
        self.files()?.shelf.delete(&name).map_err(|e| api(e, 0))?;
        self.current().deleted(&name);
        self.changed();
        Ok(())
    }

    async fn export(&self, cx: &CallContext, name: Name, path: Path) -> Reply<()> {
        let name = layout_name(&name, 0)?;
        let files = self.files()?;
        let to = self.confined((cx, Access::Write), &files, (1, &path))?;
        files.shelf.export(&name, &to).map_err(|e| api(e, 1))
    }

    async fn import(&self, cx: &CallContext, path: Path) -> Reply<LayoutInfoOwned> {
        let files = self.files()?;
        let from = self.confined((cx, Access::Read), &files, (0, &path))?;
        let shelf = Arc::clone(&files);
        let name = sw_session_host::host::blocking(&**self.process.tasks(), IMPORT_TASK, move || shelf.shelf.import(&from))
            .await?
            .map_err(|e| api(e, 0))?;
        self.process.note(ChangeKind::Layout);
        Ok(info(name.as_str(), false, &self.current()))
    }

    async fn open_widget(
        &self,
        cx: &CallContext,
        kind: MaxLen<String, WIDGET_KIND_MAX>,
        source: Option<WidgetSourceOwned>,
        place: Option<WidgetPlace>,
        at: Option<TileNumber>,
        share: Option<Percent<u8>>,
    ) -> Reply<OpenedWidgetOwned> {
        let is_approved = tiling::approved(&**self.process, cx, tiling::OPENING);
        let who = tiling::who(&**self.process, cx)?;
        if share.is_some_and(|share| !is_share(share)) {
            return Err(invalid(4, "a share is 5 to 95 percent"));
        }
        if let Some(at) = at {
            let goes = Goes { place: place.unwrap_or(WidgetPlace::Beside), at, share };
            sw_tiling::anchored(&locked(self.process.tiling()), &who, &goes).map_err(CallError::Api)?;
            check_asked(is_approved, sw_tiling::opening_asks(&locked(self.process.tiling()), &who, &goes))?;
        }
        let opened = self.open_on((cx, &*self.process.session_of(cx)?), (kind, source), (place, at, share))?;
        // the person's calls come from the app itself, which draws the tile once they are answered
        let tile = if who.is_agent() {
            tiling::told(&**self.process).tile_of(&opened).await
        } else {
            None
        };
        Ok(OpenedWidgetOwned { widget: opened, tile })
    }

    async fn reveal(&self, cx: &CallContext, widget: WidgetRefOwned) -> Reply<()> {
        if !self.current().layout().widgets.iter().filter_map(widget_ref).any(|open| open == widget) {
            return Err(CallError::Api(LayoutError::UnknownWidget));
        }
        crate::places::reveal(&**self.process, cx, widget)?;
        self.process.note(ChangeKind::Layout);
        Ok(())
    }

    async fn widgets(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<WidgetRefOwned>, LAYOUT_WIDGETS_MAX>> {
        let current = self.current();
        let widgets = current.layout().widgets.iter().filter_map(widget_ref).take(LAYOUT_WIDGETS_MAX);
        Ok(MaxLen::new(widgets.collect()).expect("at most LAYOUT_WIDGETS_MAX"))
    }

    async fn close_widget(&self, cx: &CallContext, widget: WidgetRefOwned) -> Reply<()> {
        let is_approved = tiling::approved(&**self.process, cx, tiling::CLOSING);
        let who = tiling::who(&**self.process, cx)?;
        if is_elsewhere(&**self.process, &who, &widget) {
            return Err(invalid(
                0,
                "that widget is of another project than this call is for: name it as `project`, or make it your default with session.attach",
            ));
        }
        check_asked(is_approved, sw_tiling::closing_asks(&locked(self.process.tiling()), &who, &widget))?;
        let kept = Widget {
            kind: widget.kind.as_str().to_owned(),
            source: widget.source.clone().map(|source| source_of(source, 0)).transpose()?,
            instance: widget.instance,
        };
        self.current().close_widget(&kept).map_err(|e| api(e, 0))?;
        locked(self.process.tiling()).close(widget.clone());
        crate::places::unsettle(&**self.process, &widget);
        self.process.note(ChangeKind::Layout);
        if who.is_agent() {
            tiling::told(&**self.process).gone(&widget).await;
        }
        Ok(())
    }

    async fn set_xy_tube(&self, _cx: &CallContext, pair: TrackPair, tube: XyTube) -> Reply<()> {
        xy::set_tube(&**self.process, pair, tube)
    }

    async fn set_xy_grid(&self, _cx: &CallContext, pair: TrackPair, grid: XyGrid, strength: Percent<u8>) -> Reply<()> {
        xy::set_grid(&**self.process, pair, grid, strength)
    }

    async fn set_xy_screen(&self, _cx: &CallContext, pair: TrackPair, screen: XyScreen, glass: Percent<u8>) -> Reply<()> {
        xy::set_screen(&**self.process, pair, screen, glass)
    }

    async fn set_xy_selection(&self, _cx: &CallContext, pair: TrackPair, shown: bool) -> Reply<()> {
        xy::set_selection(&**self.process, pair, shown)
    }

    async fn panel_lanes(&self, cx: &CallContext) -> Reply<MaxLen<Vec<PanelLaneOwned>, PANEL_LANES_MAX>> {
        panel_lanes::list(self.process, cx)
    }

    async fn set_panel_lane(
        &self,
        cx: &CallContext,
        tile: TileNumber,
        lane: MaxLen<String, PANEL_LANE_NAME_MAX>,
        look: PanelLaneLook,
    ) -> Reply<()> {
        panel_lanes::set(self.process, cx, (tile, &lane), look)
    }
}

/// Refuses a call that reaches a tile its caller does not see, unless the person was asked: the tiles changed since.
fn check_asked(is_approved: bool, asks: bool) -> Result<(), Error> {
    if asks && !is_approved {
        return Err(Error::denied(
            "the tiles changed since the call was let through: call again, and the person is asked",
        ));
    }
    Ok(())
}

/// The pairs of the XY views the current layout holds.
pub(crate) fn xy_pairs<H: LayoutHost>(process: &H) -> Vec<TrackPair> {
    let current = locked(process.layout());
    let views = current.layout().widgets.iter().filter(|widget| widget.kind == XY_VIEW);
    let pairs = views.filter_map(|view| match view.source {
        Some(Source::Pair { x, y }) => Some(TrackPair { x: series_channel(x), y: series_channel(y) }),
        _ => None,
    });
    pairs.collect()
}

/// The widgets of the current layout on tracks or data of the project `session` holds now.
pub fn widgets_of<H: LayoutHost>(process: &H, session: &H::Session) -> Vec<Widget> {
    let store = Arc::clone(session.tapes().captures().store());
    let of_it = |widget: &&Widget| widget_ref(widget).is_some_and(|widget| shows_of(process, (session.id(), &store), &widget));
    let current = locked(process.layout());
    let of_it = current.layout().widgets.iter().filter(of_it);
    of_it.cloned().collect()
}

/// Closes `widgets`, whose project closed: the app closed their tiles with it.
pub fn close_widgets<H: LayoutHost>(process: &H, widgets: &[Widget]) {
    let mut current = locked(process.layout());
    // one the caller closed meanwhile is gone already
    let closed = widgets.iter().filter(|widget| current.close_widget(widget).is_ok()).count();
    drop(current);
    for widget in widgets.iter().filter_map(widget_ref) {
        crate::places::unsettle(process, &widget);
    }
    if closed > 0 {
        process.note(ChangeKind::Layout);
    }
}

/// The widgets of the current layout.
pub fn open_widgets<H: LayoutHost>(process: &H) -> Vec<WidgetRefOwned> {
    locked(process.layout()).layout().widgets.iter().filter_map(widget_ref).collect()
}

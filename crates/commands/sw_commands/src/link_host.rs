//! What the links need of the process (AI-28), and the links as the app reads them.

use crate::commands::Commands;
use crate::process::Process;
use crate::state::Session;
use std::sync::atomic::Ordering;
use std::sync::{Arc, MutexGuard};
use sw_agent::{Preset, TellError, TileId};
use sw_api_types::{
    LimitError, ProjectId, RoleOwned, SessionId, SessionTime, SourceRefOwned, TargetOwned, TimeRange, TrackId, ViewStateOwned,
    WidgetRefOwned, WidgetSourceOwned,
};
use sw_areas::Areas;
use sw_capture::{ClockKey, Tick};
use sw_layouts::{LayoutsError, Source};
use sw_links::{Followed, HandOver, HandOverError, LinkCard, LinkHost, LinkedSession, Links};
use sw_session::{Mover, View};
use sw_session_api::ChangeKind;
use sw_session_host::Tasks;
use sw_session_host::calls::wrong_state;
use sw_session_host::lock::locked;
use sw_view_api::{LinkId, LinkInfoOwned, ViewError};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

impl LinkedSession for Session {
    fn id(&self) -> SessionId {
        self.id
    }

    fn stores(&self) -> u64 {
        self.stores.load(Ordering::Acquire)
    }

    fn view(&self) -> MutexGuard<'_, View> {
        Self::view(self)
    }

    fn change_view<T>(&self, change: impl FnOnce(&mut View) -> T) -> T {
        Self::change_view(self, change)
    }

    fn note(&self, what: ChangeKind) {
        Self::note(self, what);
    }

    fn publish_presence(&self) {
        Self::publish_presence(self);
    }
}

impl LinkHost for Process {
    type Session = Session;

    fn links(&self) -> MutexGuard<'_, Links> {
        locked(&self.links)
    }

    fn areas(&self) -> MutexGuard<'_, Areas> {
        locked(&self.areas)
    }

    fn tasks(&self) -> &Arc<dyn Tasks> {
        &self.tasks
    }

    fn session(&self, id: SessionId) -> Option<Arc<Session>> {
        self.with_sessions(|sessions| sessions.get(id).cloned())
    }

    fn session_of(&self, cx: &CallContext) -> Result<Arc<Session>, Error> {
        Self::session(self, cx)
    }

    fn holder(&self, project: ProjectId) -> Option<Arc<Session>> {
        crate::compare::holder(self, project)
    }

    fn knows_role(&self, role: &str) -> bool {
        let is_mounted = self.devices.index_of(role).is_some_and(|at| self.devices.inner_at(at).is_none());
        is_mounted || sw_recording::hub::named(self).iter().any(|named| named.role == role)
    }

    fn reveal_timeline(&self, session: SessionId) {
        sw_layout_commands::places::reveal_timeline(self, session);
    }

    fn open_device(&self, cx: &CallContext, role: RoleOwned) -> Result<(), CallError<ViewError>> {
        open_device(self, cx, role)
    }
}

/// Opens the view of the device connected as `role`, or asks the app to bring the open one to the front.
fn open_device(process: &Process, cx: &CallContext, role: RoleOwned) -> Result<(), CallError<ViewError>> {
    let of = Source::Device { role: role.0.as_str().to_owned(), path: String::new() };
    let named = |instance| WidgetRefOwned {
        kind: MaxLen::new(Commands::DEVICE_VIEW.to_owned()).expect("a short kind"),
        source: Some(WidgetSourceOwned::Device(SourceRefOwned {
            role: role.clone(),
            path: MaxLen::new(String::new()).expect("empty"),
        })),
        instance,
    };
    let open = {
        let mut current = locked(&process.layout);
        let widgets = &current.layout().widgets;
        let open = widgets
            .iter()
            .find(|widget| widget.kind == Commands::DEVICE_VIEW && widget.source.as_ref() == Some(&of));
        let open = open.map(|widget| named(widget.instance));
        if open.is_none() {
            let widget = current.open_widget(Commands::DEVICE_VIEW, Some(of)).map_err(not_opened)?;
            // While the layout is held: who reads the widget from it finds its place.
            sw_layout_commands::places::place(process, cx, &named(widget.instance), (None, None, None))?;
        }
        open
    };
    if let Some(open) = open {
        sw_layout_commands::places::reveal(process, cx, open)?;
    }
    process.note(ChangeKind::Layout);
    Ok(())
}

/// Why the view of a device did not open.
fn not_opened(error: LayoutsError) -> CallError<ViewError> {
    match error {
        LayoutsError::TooMany { max } => CallError::Api(ViewError::Limit {
            limit: LimitError::TooMany { max: u32::try_from(max).unwrap_or(u32::MAX) },
        }),
        LayoutsError::UnknownKind => Error::unavailable("this app has no view of a device").into(),
        other => wrong_state(&other.to_string()),
    }
}

impl Commands {
    /// The kind of the widget a link to a source opens: the view of a device's whole API.
    pub const DEVICE_VIEW: &str = "device-api";

    /// The name of the look at a link's target for its chip, run through [Tasks::blocking].
    pub const LINK_TASK: &str = sw_links::LINK_TASK;

    /// Where link `link` of `session` leads, looked up now, which may read the project's files; `None` for a number not given.
    pub fn link_of(&self, session: SessionId, link: LinkId) -> Option<LinkInfoOwned> {
        sw_links::linked(&*self.process, session, link)
    }

    /// How often the view of `session` was asked for a selection, and for a window, that it held already. Either count
    /// moves before the change of the view is told.
    pub fn shown_again(&self, session: SessionId) -> (u64, u64) {
        locked(&self.process.links).shown_again(session)
    }

    /// When `target` is in the time of `session` and the lanes it is on, looked up now, which may read the project's
    /// files; `None` for one that is gone or, as a source, in no time.
    pub fn target_place(&self, session: SessionId, target: &TargetOwned) -> Option<(TimeRange, Vec<String>)> {
        sw_links::target_place(&*self.process, session, target)
    }

    /// The session that gave out `link`; `None` for a number not given, or once that session closed.
    pub fn session_of_link(&self, link: LinkId) -> Option<SessionId> {
        sw_links::session_of(&*self.process, link)
    }

    /// What the chip of link `link` of `session` shows, as far as it is known: it never waits for a file, so a window may
    /// ask each frame. `None` for a number not given.
    pub fn link_card(&self, session: SessionId, link: LinkId) -> Option<LinkCard> {
        sw_links::card(&self.process, session, link)
    }

    /// When the target of a link of `session` is, and the lanes it is on, as [Self::link_card] knows them; `None` while
    /// it is looked up, and for a target of no link.
    pub fn place_known(&self, session: SessionId, target: &TargetOwned) -> Option<(TimeRange, Vec<String>)> {
        sw_links::place_known(&self.process, session, target)
    }

    /// Takes the link followed last in `session`, once, for a timeline that stands where `read`, the shared view, says.
    /// `None` too while `read` is from before the click.
    pub fn take_followed(&self, session: SessionId, read: &ViewStateOwned) -> Option<Followed> {
        sw_links::take_followed(&*self.process, session, read)
    }

    /// The agents a hand-over can go to, from whichever project, each with its name. A shell is none.
    pub fn agents_here(&self) -> Vec<(TileId, String)> {
        let seats = self.agents().seats().into_iter();
        seats.filter(|seat| seat.preset != Preset::Shell).map(|seat| (seat.tile, seat.name)).collect()
    }

    /// What to hand over of the lanes of `tracks` over `span` or whole: the link's target, and the lanes' names, the
    /// span and how many items start in it as text. `None` when that is nothing: several whole lanes, or a lane without
    /// data. What this process cannot read is not counted, and then no count is told; such a lane is called what
    /// `known` says. However many `tracks` there are, `known` is asked for the first 64 at most.
    pub fn handed(&self, tracks: &[TrackId], known: impl Fn(TrackId) -> String, span: Option<TimeRange>) -> Option<HandOver> {
        sw_links::handed(&*self.shown(), tracks, known, span)
    }

    /// Selects `range` on the timeline of the project shown, shows it and brings the timeline to the front.
    ///
    /// # Errors
    ///
    /// In words, when the project closed meanwhile.
    pub fn show_span(&self, range: TimeRange) -> Result<(), String> {
        let shown = sw_links::show_target(&*self.process, self.focused(), self.person_here()?, &TargetOwned::Range(range));
        shown.map_err(|error| error.to_string())
    }

    /// Who acts through these commands, as a view knows them.
    pub(crate) fn person_here(&self) -> Result<Mover, String> {
        let me = self.process.actors.me(self.caller).map_err(|error| error.to_string())?;
        Ok(Mover { actor: me.id, kind: me.kind })
    }

    /// Moves the timeline of the project shown to the time from `first` to `last` on `clock`, such as those of the rows picked in a
    /// table: the playhead goes to one moment, a stretch is selected. The timeline is not brought to the front.
    ///
    /// # Errors
    ///
    /// In words, when the project does not know where the clock lies in its time.
    pub fn show_moments(&self, clock: ClockKey, (first, last): (Tick, Tick)) -> Result<(), String> {
        let session = self.shown();
        let captures = session.tapes().captures().clone();
        let on_session = |at: Tick| {
            let placed = captures.on_session((clock, at)).map_err(|error| error.to_string())?;
            let Tick(at) = placed.ok_or("the project does not know when the clock of these times ran")?;
            Ok::<_, String>(SessionTime::new(Nanos::new(at)))
        };
        let (start, end) = (on_session(first.min(last))?, on_session(last.max(first))?);
        sw_links::point_out(&*self.process, &*session, self.person_here()?, TimeRange { start, end }).map_err(|error| error.to_string())
    }

    /// Puts `what` with a link to it on the prompt of the agent in `tile`; the person presses Enter.
    ///
    /// # Errors
    ///
    /// [HandOverError] when the session has no room for a link, the agent ended or reads nothing, or `tile` holds a
    /// shell.
    pub fn hand_over(&self, tile: TileId, what: HandOver) -> Result<(), HandOverError> {
        self.hand_to(self.focused(), tile, what).map(drop)
    }

    /// Puts `what` of the project of `session` with a link to it on the prompt of the agent in `tile`; the link's number.
    ///
    /// # Errors
    ///
    /// When the agent ended, the tile runs a shell, or no link could be made.
    pub fn hand_to(&self, session: SessionId, tile: TileId, what: HandOver) -> Result<LinkId, HandOverError> {
        let seat = self.agents().seats().into_iter().find(|seat| seat.tile == tile);
        let seat = seat.ok_or(HandOverError::Tell(TellError::Ended))?;
        if seat.preset == Preset::Shell {
            return Err(HandOverError::Shell);
        }
        let name = MaxLen::new(sw_links::link_name(&what.name)).expect("clipped to MARKER_NAME_MAX");
        let link = sw_links::made(&*self.process, session, (what.target, name)).map_err(HandOverError::Link)?;
        // its calls go to another project unless they name this one
        let is_default = self.working_project(tile).session() == Some(session);
        let what = if is_default {
            what.what
        } else {
            format!("in project {}: {}", session.0, what.what)
        };
        let line = sw_agent::line_of(&sw_links::short(link), &what);
        self.agents().tell(tile, &line).map_err(HandOverError::Tell)?;
        Ok(link)
    }
}

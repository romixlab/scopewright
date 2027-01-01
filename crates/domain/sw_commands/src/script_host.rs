//! What the scripts need of the process (SCR-1), and the scripts as the app reads them.

use crate::commands::Commands;
use crate::process::Process;
use crate::process::works::Program;
use crate::served::Served;
use crate::session::{filter_fields_of, filter_source_of};
use crate::state::Session;
use crate::working::fixed_to;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, MutexGuard};
use sw_actors::{Actors, Connection, ProjectKey};
use sw_api::{Caller, ScopewrightByPath};
use sw_api_types::{ActorId, EntryRef, SessionId, SessionTime, TrackId, TrackRef};
use sw_lane_filter::{Fields, Source};
use sw_script::{Api, Guards};
use sw_script_api::{
    BenchReportOwned, ChecksOwned, EntriesError, EntryListOwned, ScriptId, ScriptInfoOwned, ScriptRunId, ScriptRunSpec, ScriptUse,
    ScriptsError,
};
use sw_script_track::{Analysed, ComputedPart, EntriesArea, StartArea, StartDesk, StartHost, TrackHost, Tracks};
use sw_scripts::{ScriptDraft, ScriptHost, ScriptedSession, Scripting, ScriptsEnd, StaysOn};
use sw_session::{Editor, ItemError, Tapes};
use sw_session_api::{ChangeKind, SessionInfoOwned};
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use sw_session_host::{Clock, Tasks};
use sw_view_api::CaptionOwned;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_si::Nanos;

impl ScriptedSession for Session {
    fn id(&self) -> SessionId {
        self.id
    }

    fn key(&self) -> ProjectKey {
        Self::key(self)
    }

    fn record(&self) -> [u8; 16] {
        self.record
    }

    fn stores(&self) -> u64 {
        self.stores.load(Ordering::Acquire)
    }

    fn has_left(&self) -> bool {
        self.left.load(Ordering::Acquire)
    }

    fn info(&self) -> SessionInfoOwned {
        Self::info(self)
    }

    fn tapes(&self) -> MutexGuard<'_, Tapes> {
        Self::tapes(self)
    }

    fn note(&self, what: ChangeKind) {
        Self::note(self, what);
    }

    fn edit_scripts(
        &self,
        cx: &CallContext,
        edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<EntryRef, ItemError>,
        refused: impl FnOnce(&ItemError) -> Option<ScriptsError>,
    ) -> Result<EntryRef, CallError<ScriptsError>> {
        self.edit(cx, crate::edits::Args::FIRST, edit, refused)
    }
}

impl ScriptHost for Process {
    type Session = Session;

    type Entries<'a> = EntriesArea<'a, Self>;

    type Start<'a> = StartArea<'a, Self>;

    fn entries(self: &Arc<Self>) -> EntriesArea<'_, Self> {
        EntriesArea::new(self)
    }

    fn start_page(self: &Arc<Self>) -> StartArea<'_, Self> {
        StartArea::new(self)
    }

    fn scripting(&self) -> &Scripting {
        &self.scripts
    }

    fn actors(&self) -> &Arc<Actors> {
        &self.actors
    }

    fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    fn tasks(&self) -> &Arc<dyn Tasks> {
        &self.tasks
    }

    fn sessions(&self) -> Vec<Arc<Session>> {
        Self::sessions(self)
    }

    fn session(&self, id: SessionId) -> Option<Arc<Session>> {
        self.with_sessions(|sessions| sessions.get(id).cloned())
    }

    fn session_of(&self, cx: &CallContext) -> Result<Arc<Session>, Error> {
        Self::session(self, cx)
    }

    fn api(self: &Arc<Self>, caller: Connection) -> Api {
        let commands = Commands { process: self.clone(), caller, project: None };
        let cx = commands.caller();
        let root = ScopewrightByPath::<Served>::new(commands.served()).with_api(crate::commands::api());
        Api::new(Arc::new(root), cx)
    }

    fn seat_script<T>(
        &self,
        (connection, of): (Connection, Connection),
        project: ProjectKey,
        join: impl FnOnce() -> Result<(T, ActorId), Error>,
    ) -> Result<(T, ActorId), Error> {
        // Before the script joins, while its starter surely sits there: it never acts without its starter's bounds.
        let seat = locked(&self.seats).seat_of(of);
        let (held, actor) = join()?;
        locked(&self.seats).take_as(connection, seat);
        let project = self.open_project(project.session).filter(|(open, _)| *open == project);
        let (project, _) = project.ok_or_else(|| Error::unavailable("the script's project closed before the run started"))?;
        locked(&self.works).join_script((connection, Program::Actor(actor)), of, project);
        Ok((held, actor))
    }

    fn run_on_demo(
        self: &Arc<Self>,
        cx: &CallContext,
        spec: ScriptRunSpec,
    ) -> impl Future<Output = Result<ScriptRunId, CallError<ScriptsError>>> + Send {
        crate::script_demo::run(self, cx, spec)
    }

    fn device_at(&self, at: u32) -> Option<(String, Option<String>)> {
        crate::gate::seat(self, at)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn guards(self: &Arc<Self>) -> Option<Arc<dyn Guards>> {
        Some(Arc::new(crate::script_guards::DeviceGuards(Arc::downgrade(self))))
    }

    /// No script runs on the web.
    #[cfg(target_arch = "wasm32")]
    fn guards(self: &Arc<Self>) -> Option<Arc<dyn Guards>> {
        None
    }

    fn text_changed(&self, session: &Arc<Session>, actor: ActorId, script: ScriptId) {
        self.decoders.text_changed(&crate::decoders::host_of(session), script);
        sw_jobs::scripted::text_changed(session, actor, script);
        self.looks.moved();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn library(&self) -> Option<PathBuf> {
        locked(&self.folders).as_ref().map(|folders| folders.root().join("library"))
    }

    /// The web keeps no files.
    #[cfg(target_arch = "wasm32")]
    fn library(&self) -> Option<PathBuf> {
        None
    }

    fn output_folder(&self) -> Option<PathBuf> {
        self.script_output()
    }
}

impl StartHost for Process {
    fn start_desk(&self) -> &StartDesk {
        &self.start_desk
    }
}

impl TrackHost for Process {
    fn tracks(&self) -> &Tracks {
        &self.script_track
    }

    fn context(self: &Arc<Self>, caller: Connection, project: ProjectKey) -> CallContext {
        let commands = Commands { process: self.clone(), caller, project: None };
        fixed_to(&commands.caller().cx(), Some(project))
    }

    fn let_move(&self, session: &Session, actor: ActorId) {
        // with as many actors present as the view shows, the script's own moves are refused, which it says itself
        if session.view().lead(actor).is_ok() {
            session.publish_presence();
        }
    }

    fn caller(self: &Arc<Self>, cx: &CallContext) -> Caller {
        let commands = Commands { process: self.clone(), caller: connection(cx), project: None };
        Caller::in_context(Arc::new(commands.served()), cx.clone())
    }

    fn analysed(&self, session: &Session) -> Analysed {
        // the jobs first: one that ends between the two would have ended without a result
        let jobs = session.work.jobs().list().cloned().collect();
        let lanes = sw_jobs::scripted::list(session);
        Analysed { lanes, jobs }
    }

    fn computed(&self, session: &Session) -> Vec<ComputedPart> {
        crate::lane_checks::computed(self, session)
    }

    fn tour_began(&self, session: &Session, entry: EntryRef, actor: ActorId) {
        sw_layout_commands::tour::began(self, session, entry, actor);
    }

    fn tour_ended(&self, session: &Session, entry: EntryRef) {
        sw_layout_commands::tour::ended(self, session, entry);
    }

    fn cursor(&self, session: &Session) -> Option<SessionTime> {
        session.view().get().cursors.playhead
    }

    fn newest(&self, session: &Session, track: TrackRef) -> Option<SessionTime> {
        let end = SessionTime::new(Nanos::new(i64::MAX));
        sw_track_reads::value_at(session, track, end).ok()?.map(|item| item.at)
    }

    fn filter_source(&self, session: &Arc<Session>) -> Arc<dyn Source> {
        filter_source_of(self, session)
    }

    fn filter_fields(&self, session: &Arc<Session>, track: TrackId) -> Result<Fields, String> {
        filter_fields_of(self, session, track).map_err(|error| error.to_string())
    }

    fn edit_entries(
        &self,
        cx: &CallContext,
        session: &Session,
        edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<EntryRef, ItemError>,
        refused: impl FnOnce(&ItemError) -> Option<EntriesError>,
    ) -> Result<EntryRef, CallError<EntriesError>> {
        session.edit(cx, crate::edits::Args::FIRST, edit, refused)
    }
}

impl Commands {
    /// The scripts tied to places of the shown session's timeline, each with how it went last (SCR-13).
    pub fn script_entries(&self) -> EntryListOwned {
        sw_script_track::listed(&self.process, &self.shown())
    }

    /// The checks of the shown session and what each found last (SCR-13).
    pub fn script_checks(&self) -> ChecksOwned {
        sw_script_track::checks_found(&self.process, &self.shown())
    }

    /// How the last bench run of the shown session went, or goes (SCR-13).
    pub fn script_bench(&self) -> Option<BenchReportOwned> {
        sw_script_track::bench_reported(&*self.process, &self.shown())
    }

    /// The caption under the timeline of the shown session (SCR-13).
    pub fn caption_shown(&self) -> Option<CaptionOwned> {
        sw_layout_commands::tour::caption(&*self.shown())
    }

    /// The programs of the shown session, by name, as of its last command, edit or opening.
    pub fn programs_shown(&self) -> Vec<ScriptInfoOwned> {
        self.process.scripts.of_use(self.shown().id, ScriptUse::Program)
    }

    /// What the person typed into `script` of `session` last, also once it is saved ([ScriptDraft::is_unsaved]).
    pub fn script_draft(&self, session: SessionId, script: ScriptId) -> Option<Arc<ScriptDraft>> {
        self.process.scripts.drafts.of(session, script)
    }

    /// Keeps `draft` as what the person typed into `script` of `session`. A session that is not open keeps none.
    pub fn keep_script_draft(&self, session: SessionId, script: ScriptId, draft: Arc<ScriptDraft>) {
        sw_scripts::keep_draft(&*self.process, session, script, draft);
    }

    /// The names of the scripts that run in `session`, of every open project for `None`, the oldest first.
    pub fn running_scripts(&self, session: Option<SessionId>) -> Vec<String> {
        sw_scripts::running(&*self.process, session)
    }

    /// Stops every script, before a quit.
    pub fn end_scripts(&self) -> ScriptsEnd {
        sw_scripts::end_all(&self.process)
    }

    /// What the scripts of the open projects left on.
    pub fn left_on(&self) -> Vec<StaysOn> {
        sw_scripts::left_on(&*self.process)
    }

    /// What scripts of projects that closed left on, since the last call.
    pub fn take_left_on(&self) -> Vec<StaysOn> {
        sw_scripts::take_left_on(&*self.process)
    }
}

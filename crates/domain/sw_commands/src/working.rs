//! The project of each call of an agent or a script (AI-25, AI-27): the one the call names, else the default of its program.
//!
//! An agent may work in every open project at once. Its default is the project that was in front as it started, or the one its own
//! `session.attach` went to; it never follows what stands in front. Once the default closes, a call that names no project runs
//! nowhere, and the refusal lists those that are open.
//!
//! The project of a call is fixed once, before the gate asks anybody: by the caller's face ([CallProject]) or by the gate, which hands
//! its key to the command as the call's principal. So the command runs in that project or nowhere ([Process::session]).
//!
//! A person's window is no program: it acts on the session it shows ([sw_session_host::sessions]).

use crate::Commands;
use crate::process::Process;
use crate::state::Session;
use futures_lite::{Stream as _, future, stream};
use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::Arc;
use std::task::Poll;
use sw_actors::{Connection, ProjectKey};
use sw_agent::{Seat, Shown, SitError, TileId, Token};
use sw_api_types::{ActorId, ActorKind, SessionId};
use sw_session_api::SessionInfoOwned;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use wire_weaver::call::{CallError, Error, ErrorKind, ItemStream, item_stream};
use wire_weaver::{CallContext, ConnectionId, Principal};

/// Most open projects a refusal or a greeting names; the others are counted, with the command that lists them.
const NAMED_MAX: usize = 12;

/// Most characters of a project's name in the line for an agent that starts, which has little room.
const FRONT_NAME_MAX: usize = 24;

/// Why a call ends whose project closed before it ran.
pub(crate) const PROJECT_CLOSED: &str =
    "the project this call was for closed: session.list names the open ones; call again with one of them as `project`";

/// The default project of a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkingProject {
    /// This one.
    Chosen(ProjectKey),
    /// None: the default closed, and its agent made none since.
    NoneChosen,
}

impl WorkingProject {
    /// The project, if one is chosen.
    pub const fn key(self) -> Option<ProjectKey> {
        match self {
            Self::Chosen(key) => Some(key),
            Self::NoneChosen => None,
        }
    }

    /// The session of the project, if one is chosen.
    pub fn session(self) -> Option<SessionId> {
        self.key().map(|key| key.session)
    }
}

impl From<Option<ProjectKey>> for WorkingProject {
    fn from(key: Option<ProjectKey>) -> Self {
        key.map_or(Self::NoneChosen, Self::Chosen)
    }
}

/// A program that calls: all connections of one tile's agent are one program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Program {
    /// The one in this tile.
    Tile(TileId),
    /// An agent in no tile, or a script.
    Actor(ActorId),
}

/// One program.
#[derive(Debug, Clone)]
struct Worker {
    /// Where its calls go that name no project.
    at: WorkingProject,
    /// The person said that it may change what all projects share: track layout, format, a device's name or pin.
    may_share: bool,
    /// The open projects whose camera frames the person let it see (CAM-3).
    frames: Vec<ProjectKey>,
    /// The open projects its calls were for, in the order it came to them.
    worked: Vec<ProjectKey>,
}

impl Worker {
    const fn new(at: WorkingProject) -> Self {
        Self { at, may_share: false, frames: Vec::new(), worked: Vec::new() }
    }
}

/// The programs and their connections: at most as many as the actors take and tiles run.
#[derive(Debug, Default)]
pub(crate) struct Works {
    workers: BTreeMap<Program, Worker>,
    joined: BTreeMap<Connection, Program>,
}

impl Works {
    /// Notes that `program` starts anew with the default `at`.
    pub(crate) fn start(&mut self, program: Program, at: WorkingProject) {
        self.workers.insert(program, Worker::new(at));
    }

    /// Notes that `connection` is one of `program`, whose default is `at` if it is new.
    pub(crate) fn join(&mut self, connection: Connection, program: Program, at: WorkingProject) {
        self.workers.entry(program).or_insert_with(|| Worker::new(at));
        self.joined.insert(connection, program);
    }

    /// Notes that the script on `connection`, `program`, starts in `at` and may do what its starter on `of` may.
    pub(crate) fn join_script(&mut self, (connection, program): (Connection, Program), of: Connection, at: ProjectKey) {
        let mut worker = Worker::new(WorkingProject::Chosen(at));
        worker.may_share = self.may_share(of);
        worker.frames = self.frames_of(of).to_vec();
        self.workers.insert(program, worker);
        self.joined.insert(connection, program);
    }

    /// Whether `connection` is one of a program.
    pub(crate) fn has(&self, connection: Connection) -> bool {
        self.joined.contains_key(&connection)
    }

    /// Forgets the connections that are not `connected`, and the programs that ended: those in no tile with their last
    /// connection, those in tiles once their tile is not among `tiles`.
    pub(crate) fn follow(&mut self, connected: &[Connection], tiles: &[TileId]) {
        self.joined.retain(|connection, _| connected.contains(connection));
        let joined = &self.joined;
        self.workers.retain(|program, _| match program {
            Program::Tile(tile) => tiles.contains(tile),
            Program::Actor(_) => joined.values().any(|joined| joined == program),
        });
    }

    fn worker(&self, connection: Connection) -> Option<&Worker> {
        self.workers.get(self.joined.get(&connection)?)
    }

    fn worker_mut(&mut self, connection: Connection) -> Option<&mut Worker> {
        self.workers.get_mut(self.joined.get(&connection)?)
    }

    /// The default of the program on `connection`; `None` for a connection of no program.
    pub(crate) fn at(&self, connection: Connection) -> Option<WorkingProject> {
        self.worker(connection).map(|worker| worker.at)
    }

    /// The default of `program`.
    pub(crate) fn of(&self, program: Program) -> Option<WorkingProject> {
        self.workers.get(&program).map(|worker| worker.at)
    }

    /// Whether the person let the program on `connection` change what all projects share.
    pub(crate) fn may_share(&self, connection: Connection) -> bool {
        self.worker(connection).is_some_and(|worker| worker.may_share)
    }

    /// Notes that the person did.
    pub(crate) fn allow_shared(&mut self, connection: Connection) {
        if let Some(worker) = self.worker_mut(connection) {
            worker.may_share = true;
        }
    }

    /// The open projects whose camera frames the person let the program on `connection` see.
    pub(crate) fn frames_of(&self, connection: Connection) -> &[ProjectKey] {
        self.worker(connection).map_or(&[], |worker| &worker.frames)
    }

    /// Notes that the person let it see those of `project`.
    pub(crate) fn allow_frames(&mut self, connection: Connection, project: ProjectKey) {
        if let Some(worker) = self.worker_mut(connection)
            && !worker.frames.contains(&project)
        {
            worker.frames.push(project);
        }
    }

    /// The program on `connection` makes `to` its default; `None` for a connection of none.
    pub(crate) fn go(&mut self, connection: Connection, to: ProjectKey) -> Option<()> {
        self.worker_mut(connection)?.at = WorkingProject::Chosen(to);
        Some(())
    }

    /// Notes a call for `project` of the program on `connection`.
    pub(crate) fn note(&mut self, connection: Connection, project: ProjectKey) {
        if let Some(worker) = self.worker_mut(connection)
            && !worker.worked.contains(&project)
        {
            worker.worked.push(project);
        }
    }

    /// The open projects the calls of `program` were for.
    pub(crate) fn worked(&self, program: Program) -> Vec<ProjectKey> {
        self.workers.get(&program).map(|worker| worker.worked.clone()).unwrap_or_default()
    }

    /// `project` closes: it is nobody's default from here on.
    pub(crate) fn close(&mut self, project: ProjectKey) {
        for worker in self.workers.values_mut() {
            worker.worked.retain(|worked| *worked != project);
            worker.frames.retain(|allowed| *allowed != project);
            if worker.at.key() == Some(project) {
                worker.at = WorkingProject::NoneChosen;
            }
        }
    }

    /// Whether `project` is the default of the program of a tile.
    pub(crate) fn holds(&self, project: ProjectKey) -> bool {
        let in_tile = |(program, worker): (&Program, &Worker)| matches!(program, Program::Tile(_)) && worker.at.key() == Some(project);
        self.workers.iter().any(in_tile)
    }
}

/// The project a call is for, as it was fixed.
pub(crate) type Fixed = (ProjectKey, Arc<Session>);

/// The project of one call, fixed before the call is made: whatever closes or comes to the front meanwhile, the call runs there or
/// nowhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallProject {
    key: ProjectKey,
    name: String,
}

impl CallProject {
    /// Its session: the number a call names it by.
    pub const fn session(&self) -> SessionId {
        self.key.session
    }

    /// Its name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The context `cx` of a call for this project.
    pub fn fixed(&self, cx: &CallContext) -> CallContext {
        fixed_to(cx, Some(self.key))
    }
}

impl Process {
    /// The open project `key`; `None` once it closed.
    pub(crate) fn project(&self, key: ProjectKey) -> Option<Arc<Session>> {
        let session = self.with_sessions(|sessions| sessions.get(key.session).cloned())?;
        (session.key() == key).then_some(session)
    }

    /// The open project of session `id` that a call may go to: none that closes.
    pub(crate) fn open_project(&self, id: SessionId) -> Option<Fixed> {
        let session = self.with_sessions(|sessions| sessions.get(id).cloned())?;
        (!session.is_closing()).then(|| (session.key(), session))
    }

    /// The session the call of `cx` is for: the project fixed for it, else, for a call past no gate, its caller's default.
    ///
    /// # Errors
    ///
    /// That project closed, or there is no default.
    pub(crate) fn session(&self, cx: &CallContext) -> Result<Arc<Session>, Error> {
        self.fixed(cx).map(|(_, session)| session)
    }

    /// The project the call of `cx` is for: the one fixed for it before, else its caller's default, or the session a person's
    /// window shows.
    ///
    /// # Errors
    ///
    /// That project closed, or there is no default.
    pub(crate) fn fixed(&self, cx: &CallContext) -> Result<Fixed, Error> {
        match cx.principal.and_then(|principal| ProjectKey::from_bits(principal.0)) {
            Some(key) => self.project(key).map(|session| (key, session)).ok_or_else(|| denied(PROJECT_CLOSED)),
            None => self.working_at(connection(cx)),
        }
    }

    /// `items` of the project `of` for the caller on `connection`: they end with that project, for a person with its session.
    pub(crate) fn items_of<T: Send + 'static>(&self, connection: Connection, of: &Fixed, items: ItemStream<T>) -> ItemStream<T> {
        if self.is_person(connection) {
            return items;
        }
        let (key, session) = of;
        let (mut items, mut ended) = (items, Some(Box::pin(session.ended(*key))));
        item_stream(stream::poll_fn(move |cx| {
            if ended.as_mut().is_none_or(|ended| ended.as_mut().poll(cx).is_ready()) {
                ended = None;
                return Poll::Ready(None);
            }
            Pin::new(&mut items).poll_next(cx)
        }))
    }

    /// Where a call on `connection` goes that names no project.
    fn working_at(&self, connection: Connection) -> Result<Fixed, Error> {
        let at = locked(&self.works).at(connection);
        // Only a window shows a project. A caller that is neither a person nor a program that runs has none.
        if at.is_none() && self.is_person(connection) {
            let session = self.window_session(connection);
            return Ok((session.key(), session));
        }
        let open = at.and_then(WorkingProject::key).and_then(|key| Some((key, self.project(key)?)));
        open.ok_or_else(|| {
            let open = self.open_told();
            denied(&format!(
                "this call names no project, and the one your calls went to closed. Name one as `project` in the call: {open}. \
                 session.attach makes one your default, session.new makes a new one"
            ))
        })
    }

    /// The open projects by number and name, and which is in front, for an agent.
    fn open_told(&self) -> String {
        let (sessions, front) = (self.sessions(), self.focused().id);
        let told = |session: &Arc<Session>| {
            let mark = if session.id == front { " (in front)" } else { "" };
            format!("{} {:?}{mark}", session.id.0, session.info().name.as_str())
        };
        let named: Vec<String> = sessions.iter().take(NAMED_MAX).map(told).collect();
        let others = sessions.len().saturating_sub(NAMED_MAX);
        let others = if others == 0 {
            String::new()
        } else {
            format!(", and {others} that session.list names")
        };
        format!("{}{others}", named.join(", "))
    }

    /// `session` as the caller of `cx` is told of it.
    pub(crate) fn told_of(&self, session: &Session) -> SessionInfoOwned {
        let mut info = session.info();
        info.in_front = self.focused().id == session.id;
        info
    }

    /// The project of `actor`'s calls that name none, for a grant the person of `cx` gives it; a person's is the one they look
    /// at. `None` for one that is not connected or has no default.
    pub(crate) fn project_of(&self, actor: ActorId, cx: &CallContext) -> Option<Arc<Session>> {
        let on = |connection: &Connection| self.actors.me(*connection).is_ok_and(|me| me.id == actor);
        let mut on: Vec<Connection> = self.actors.connections().into_iter().filter(on).collect();
        if on.iter().any(|connection| self.is_person(*connection)) {
            return self.session(cx).ok();
        }
        // a tile's agent first; a tab of it is on a connection of no tile
        on.sort_by_key(|connection| self.tile_of(*connection).is_none());
        self.working_at(*on.first()?).ok().map(|(_, session)| session)
    }

    /// Notes each connection that is no person's and of no program yet: the default of an agent in no tile is the project in
    /// front as it arrived. A tile's agent and a script are given theirs right after ([Works::join]).
    pub(crate) fn follow_works(&self) {
        let tiles: Vec<TileId> = self.agents.seats().iter().map(|seat| seat.tile).collect();
        let front = self.focused();
        let at = WorkingProject::from((!front.is_closing()).then(|| front.key()));
        let new = {
            let mut works = locked(&self.works);
            let connected = self.actors.connections();
            works.follow(&connected, &tiles);
            connected.into_iter().filter(|connection| !works.has(*connection)).collect::<Vec<_>>()
        };
        for connection in new {
            let Ok(me) = self.actors.me(connection) else { continue };
            if me.kind != ActorKind::Person {
                let mut works = locked(&self.works);
                if !works.has(connection) {
                    works.join(connection, Program::Actor(me.id), at);
                }
            }
        }
    }

    /// The project of `session` closes: it is nobody's default from here on, its waiting calls are withdrawn, the running ones
    /// stop, what was allowed there ends, and its links are forgotten. A call that still has its key runs nowhere.
    pub(crate) fn end_project(&self, session: &Session) {
        let key = session.end_project();
        locked(&self.works).close(key);
        self.actors.project_closed(key);
        locked(&self.links).forget(key.session);
        locked(&self.tiling).forget(key.session);
        locked(&self.areas).forget(key.session);
        self.looks.forget(key.session);
        self.splits.forget(key.session);
        self.lane_filters.forget(key.session);
        sw_pictures::end_project(self, session, key);
    }
}

impl Commands {
    /// Gives `seat` to a program about to start with `token`, as [sw_agent::Agents::sit] does; the default of its calls is the project
    /// of the seat's session, or none when that closed meanwhile.
    ///
    /// # Errors
    ///
    /// [SitError] as there.
    pub fn start_agent(&self, seat: Seat, token: Token) -> Result<Shown, SitError> {
        let (tile, session) = (seat.tile, seat.session);
        let shown = self.process.agents.sit(seat, token)?;
        let at = self.process.open_project(session).map(|(key, _)| key);
        locked(&self.process.works).start(Program::Tile(tile), at.into());
        Ok(shown)
    }

    /// The default project of the program in `tile`; none for a tile without a program.
    pub fn working_project(&self, tile: TileId) -> WorkingProject {
        locked(&self.process.works).of(Program::Tile(tile)).unwrap_or(WorkingProject::NoneChosen)
    }

    /// The names of the open projects the program in `tile` has worked in, in the order it came to them.
    pub fn worked_in(&self, tile: TileId) -> Vec<String> {
        let worked = locked(&self.process.works).worked(Program::Tile(tile));
        let open = worked.into_iter().filter_map(|key| self.process.project(key));
        open.map(|session| session.info().name.into_inner()).collect()
    }

    /// The project of a call on `connection` that names `project`, or none: then its caller's default, `None` when that closed. A
    /// call for no project is refused at the gate unless it needs none.
    ///
    /// # Errors
    ///
    /// No such project is open: the text names those that are.
    pub fn call_project(&self, connection: ConnectionId, project: Option<SessionId>) -> Result<Option<CallProject>, Error> {
        let named = |(key, session): Fixed| CallProject { key, name: session.info().name.into_inner() };
        let Some(id) = project else {
            return Ok(self.process.working_at(Connection(connection.0)).ok().map(named));
        };
        let open = self.process.open_project(id);
        let open = open.ok_or_else(|| denied(&format!("project {} is not open. Open: {}", id.0, self.process.open_told())))?;
        Ok(Some(named(open)))
    }

    /// The open project a program names by its name or, where none has that name, by its number; `None` when none is meant or several
    /// have the name.
    pub fn project_named(&self, named: &str) -> Option<CallProject> {
        let open = self.process.sessions().into_iter().filter(|session| !session.is_closing());
        let mut same = open.filter(|session| session.info().name.as_str() == named);
        let (key, session) = match (same.next(), same.next()) {
            (Some(only), None) => (only.key(), only),
            (Some(_), Some(_)) => return None,
            (None, _) => self.process.open_project(SessionId(named.parse().ok()?))?,
        };
        let name = session.info().name.into_inner();
        Some(CallProject { key, name })
    }

    /// Which project is in front and how many are open, in one short line for an agent that starts.
    pub fn front_told(&self) -> String {
        let (front, open) = (self.process.focused(), self.process.sessions().len());
        let name: String = front.info().name.chars().take(FRONT_NAME_MAX).collect();
        format!("In front as you started: project {} {name:?}, of {open} open.", front.id.0)
    }

    /// The open projects by number and name, and which is in front, in words for an agent.
    pub fn projects_told(&self) -> String {
        self.process.open_told()
    }
}

/// What `work` for the project `of` answers. Once that project closes `work` goes no further, and the answer says so: a session
/// may hold another project by then.
pub(crate) async fn within<T, E>(of: &Fixed, work: impl Future<Output = Result<T, CallError<E>>>) -> Result<T, CallError<E>> {
    let (key, session) = of;
    let ended = async {
        session.ended(*key).await;
        Err(denied(PROJECT_CLOSED).into())
    };
    // the end is looked at first
    future::or(ended, work).await
}

/// A refusal that says `why`.
pub(crate) fn denied(why: &str) -> Error {
    Error::new(ErrorKind::Denied, why.to_owned())
}

/// The context of a call the gate fixed to `project`: every helper that reads the project from it then sees that one.
pub(crate) fn fixed_to(cx: &CallContext, project: Option<ProjectKey>) -> CallContext {
    match project {
        Some(key) => cx.with_principal(Principal(key.to_bits())),
        None => {
            let mut cx = *cx;
            cx.principal = None;
            cx
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Program, WorkingProject, Works};
    use sw_actors::{Connection, Nth, ProjectKey};
    use sw_agent::TileId;
    use sw_api_types::{ActorId, SessionId};

    const TILE: Program = Program::Tile(TileId(5));
    const ONE: Connection = Connection(1);
    const TWO: Connection = Connection(2);
    const SCRIPT: Connection = Connection(3);

    const fn project(session: u32) -> ProjectKey {
        ProjectKey { session: SessionId(session), nth: Nth(0) }
    }

    fn two() -> Works {
        let mut works = Works::default();
        works.start(TILE, WorkingProject::Chosen(project(1)));
        for connection in [ONE, TWO] {
            works.join(connection, TILE, WorkingProject::NoneChosen);
        }
        works
    }

    #[test]
    fn all_connections_of_a_program_have_one_default() {
        let mut works = two();
        assert_eq!(works.at(TWO), Some(WorkingProject::Chosen(project(1))), "where it started, not where it joined");
        works.go(ONE, project(2)).expect("a program");
        assert_eq!(works.at(TWO), Some(WorkingProject::Chosen(project(2))));
        assert_eq!(works.go(SCRIPT, project(2)), None, "a connection of no program");
    }

    #[test]
    fn a_closed_project_is_no_default_and_no_next_one_takes_its_place() {
        let mut works = two();
        works.allow_shared(ONE);
        works.note(ONE, project(1));
        works.note(TWO, project(2));
        works.note(ONE, project(1));
        assert_eq!(works.worked(TILE), [project(1), project(2)]);
        assert!(works.holds(project(1)));
        works.close(project(1));
        assert_eq!(works.at(ONE), Some(WorkingProject::NoneChosen));
        assert!(!works.holds(project(1)) && !works.holds(ProjectKey { nth: Nth(1), ..project(1) }));
        assert_eq!(works.worked(TILE), [project(2)]);
        assert!(works.may_share(TWO), "that was asked for the program, not for a project");
        works.start(TILE, WorkingProject::Chosen(project(2)));
        assert!(!works.may_share(ONE), "the next program in the tile asks anew");
    }

    #[test]
    fn the_leave_to_see_frames_is_for_one_project_and_ends_with_it() {
        let mut works = two();
        works.allow_frames(ONE, project(1));
        works.allow_frames(TWO, project(1));
        assert_eq!(works.frames_of(TWO), [project(1)], "all connections of a program have it, once");
        works.join_script((SCRIPT, Program::Actor(ActorId(9))), ONE, project(1));
        assert_eq!(works.frames_of(SCRIPT), [project(1)], "a script may see what its starter may");
        works.close(project(1));
        assert!(works.frames_of(ONE).is_empty() && works.frames_of(SCRIPT).is_empty());
        works.allow_frames(ONE, project(2));
        works.start(TILE, WorkingProject::Chosen(project(2)));
        assert!(works.frames_of(ONE).is_empty(), "the next program in the tile asks anew");
    }

    #[test]
    fn a_script_stays_where_it_started_and_may_do_what_its_starter_may() {
        let mut works = two();
        works.allow_shared(ONE);
        let script = Program::Actor(ActorId(9));
        works.join_script((SCRIPT, script), ONE, project(1));
        works.go(ONE, project(3)).expect("a program");
        assert_eq!(works.at(SCRIPT), Some(WorkingProject::Chosen(project(1))));
        assert!(works.may_share(SCRIPT));
        works.follow(&[SCRIPT], &[]);
        assert_eq!((works.of(TILE), works.of(script)), (None, Some(WorkingProject::Chosen(project(1)))));
        works.follow(&[], &[]);
        assert_eq!(works.of(script), None);
    }
}

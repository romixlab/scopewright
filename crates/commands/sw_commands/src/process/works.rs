//! The default project of each program, an agent in a tile or a script: see [crate::working].

use std::collections::BTreeMap;
use sw_actors::{Connection, ProjectKey};
use sw_agent::TileId;
use sw_api_types::{ActorId, SessionId};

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

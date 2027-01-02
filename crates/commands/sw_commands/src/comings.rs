//! What the process does as connections and sessions come and go (PLAT-8): a connection that arrives gets its project, one that
//! leaves takes along what it alone held, and a session nobody needs closes.

use crate::process::Process;
use crate::state::{Common, Session};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_actors::{Connection, Moved};
use sw_api_types::SessionId;
use sw_session_api::ChangeKind;
use sw_session_host::lock::locked;
use sw_session_host::sessions::Sessions;

impl Process {
    /// The process over `actors`, its changes told on `clock` and numbered by `record`, with `first` as session 1.
    pub(crate) fn new(common: &Common, record: [u8; 16], first: Session) -> Arc<Self> {
        let process = Arc::new(Self::fresh(common, record, first));
        process.follow_actors();
        process
    }

    /// Notes from now on what changes of the actors, and gives each connection that arrives its project.
    fn follow_actors(self: &Arc<Self>) {
        let process = Arc::downgrade(self);
        self.actors.follow(Arc::new(move |moved| {
            let Some(process) = process.upgrade() else { return };
            if matches!(moved, Moved::Actors) {
                process.follow_connections();
            }
            process.note(match moved {
                Moved::Actors => ChangeKind::Actors,
                Moved::Grants => ChangeKind::Grants,
                Moved::Approval(approval) => ChangeKind::Approval(approval),
            });
        }));
        self.follow_connections();
    }

    /// Gives the connections the actors are on that have no project yet one, and forgets those that left.
    ///
    /// Each list is read under the lock it is used in: an older one would forget a connection that arrived meanwhile.
    /// The actors never call back while they hold their own lock.
    fn follow_connections(&self) {
        self.with_sessions(|sessions| sessions.follow(&self.actors.connections()));
        let mut seats = locked(&self.seats);
        seats.follow(&self.actors.connections());
        drop(seats);
        self.follow_works();
        locked(&self.tabs).follow(&self.actors.connections());
        self.end_scripts();
        self.desk.tries.end_those(|actor| !self.actors.goes_on(actor));
        sw_recording::can_timers::forget_ended(self);
        self.follow_presence();
        sw_pictures::follow_connections(self);
    }

    /// Ends the scripts that may do no more, since they or their agent were stopped or the agent left: each switches
    /// off what it switched on before it ends.
    pub(crate) fn end_scripts(&self) {
        self.scripts.runs.stop_those_of(&self.actors.scripts_to_end());
    }

    /// Takes the actors that left out of every session's view, tells the callers that follow the presence there, and
    /// ends the runs of tracks those actors made (SCR-1).
    fn follow_presence(&self) {
        for session in self.sessions() {
            let connected: Vec<_> = self.actors.list().iter().map(|actor| actor.id).collect();
            let (moved, is_left) = {
                let mut view = session.view();
                let before = view.following();
                (view.keep_present(&connected), before != view.following())
            };
            if is_left {
                sw_layout_commands::tour::follow_changed(&*session);
            } else if moved {
                session.publish_presence();
            }
            crate::made::end_left(&session);
            sw_data_commands::tables::end_left(self, &*session);
        }
    }

    /// Shows session `id` in the person's window on `connection`, which moves the focus there. The session it leaves
    /// closes when it holds nothing and is not one of the person's tabs. `None` for a session not open.
    pub(crate) fn attach(&self, connection: Connection, id: SessionId) -> Option<()> {
        let (left, focus_moved) = {
            let mut sessions = locked(&self.sessions);
            let (left, focused) = (sessions.id_of(connection), sessions.focused_id());
            sessions.bind(connection, id, true)?;
            (left, sessions.focused_id() != focused)
        };
        if focus_moved || left != id {
            self.counts.shown.fetch_add(1, Ordering::Release);
        }
        if left != id {
            if let Some(session) = self.with_sessions(|sessions| sessions.get(left).cloned()) {
                session.feed.wake();
            }
            self.close_if_unused(left);
        }
        Some(())
    }

    /// Whether `connection` keeps the session it is bound to open while that holds nothing: a tab or a window of the
    /// person does, a panel that asks its own questions (`asking`) does not, as it shows no session.
    fn keeps_open(&self, connection: Connection) -> bool {
        self.is_person(connection) && !self.actors.asks_on(connection)
    }

    /// Closes session `id` when it holds nothing, is not focused, no tab or window of the person is bound to it, it has
    /// no script and it is no default of an agent in a tile.
    pub(crate) fn close_if_unused(&self, id: SessionId) {
        let held = || self.open_project(id).is_some_and(|(key, _)| locked(&self.works).holds(key));
        if self.scripts.holds(id) || held() {
            return;
        }
        // Read before the lock: the actors take their own.
        let keeping: Vec<Connection> = self.actors.connections().into_iter().filter(|connection| self.keeps_open(*connection)).collect();
        let keeps = |connection| keeping.contains(&connection);
        let unused = |sessions: &Sessions<Session>| sessions.unused(id, keeps);
        let Some(session) = self.with_sessions(|sessions| unused(sessions).then(|| sessions.get(id).cloned()).flatten()) else {
            return;
        };
        if !session.pristine() {
            return;
        }
        let removed = self.with_sessions(|sessions| if unused(sessions) { sessions.remove(id) } else { None });
        // The session drops here, outside the lock, and removes its scratch folder.
        if removed.is_some() {
            self.end_project(&session);
        }
        drop((session, removed));
    }

    /// Takes session `id` out, whose project ended ([Self::end_project]), unless it is the only one; the person's windows
    /// on it go to the focused one.
    pub(crate) fn remove(&self, id: SessionId) -> Option<Arc<Session>> {
        if self.with_sessions(|sessions| sessions.get(id).is_some() && !sessions.alone(id)) {
            self.scripts.forget(id);
            self.script_track.forget(id);
        }
        let (removed, focus_moved) = self.with_sessions(|sessions| {
            let focused = sessions.focused_id();
            let removed = sessions.remove(id);
            (removed, sessions.focused_id() != focused)
        });
        // The connections bound to it moved to the focused session.
        if focus_moved || removed.is_some() {
            self.counts.shown.fetch_add(1, Ordering::Release);
        }
        if let Some(session) = &removed {
            locked(&self.settings).use_project(id, Vec::new());
            crate::tabs::end(self, id);
            crate::page_files::forget(self, session);
            self.unshare(id);
            session.feed.wake();
            self.note(ChangeKind::Sessions);
        }
        removed
    }
}

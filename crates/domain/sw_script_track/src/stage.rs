//! Play over the entries of an open project of the app: what the task that follows it reads there, and how it starts a
//! script.

use crate::agreed::part;
use crate::area::EntriesArea;
use crate::checks::{Analysed, ComputedPart};
use crate::engine::{Entry, Left, Met};
use crate::follow::{Stage, follow};
use crate::list::{Held, held};
use crate::stretch;
use crate::track::{By, NotStarted, Track, Tracks};
use std::sync::{Arc, Mutex, Weak};
use sw_actors::{Connection, ProjectKey};
use sw_api_types::{ActorId, ActorKind, EntryRef, SessionTime, TrackRef};
use sw_script_api::{ENTRIES_MAX, EntriesError, EntrySkipped, ScriptRunId, ScriptsError};
use sw_scripts::{Entering, Look, Prepared, ScriptHost, ScriptedSession as _};
use sw_session::{Editor, ItemError, Tapes};
use sw_session_api::ChangeKind;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use sw_view_api::PlayTold;
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, CallError, Error};

/// The name of the task that follows play.
const FOLLOW_TASK: &str = "sw-script-track";
/// The name of the work that starts one script.
const START_TASK: &str = "sw-script-entry";
/// The name of the work that makes one script ready.
const PREPARE_TASK: &str = "sw-script-ahead";
/// The name of the work that ends a stretch play left.
const LEAVE_TASK: &str = "sw-script-leave";

/// What the entries need of the app that serves them.
pub trait TrackHost: ScriptHost {
    /// The entries' state of every open project.
    fn tracks(&self) -> &Tracks;

    /// The context of a call of `caller` for `project`, whichever project it shows or works in.
    fn context(self: &Arc<Self>, caller: Connection, project: ProjectKey) -> CallContext;

    /// Lets `actor` move the view of `session` as long as it is connected.
    fn let_move(&self, session: &Self::Session, actor: ActorId);

    /// Where the playhead of the view of `session` stands; `None` for a view without one.
    fn cursor(&self, session: &Self::Session) -> Option<SessionTime>;

    /// When the newest item of `track` starts; `None` for a track without one, or one that does not read.
    fn newest(&self, session: &Self::Session, track: TrackRef) -> Option<SessionTime>;

    /// Runs `edit` as the caller of `cx`, and notes the entry it made. `refused` gives the answer to an error the commands
    /// have a variant for.
    ///
    /// # Errors
    ///
    /// What `edit` was refused for, and a caller who is no actor.
    fn edit_entries(
        &self,
        cx: &CallContext,
        session: &Self::Session,
        edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<EntryRef, ItemError>,
        refused: impl FnOnce(&ItemError) -> Option<EntriesError>,
    ) -> Result<EntryRef, CallError<EntriesError>>;

    /// The lanes the analysis scripts of `session` made, and its jobs.
    fn analysed(&self, session: &Self::Session) -> Analysed;

    /// Every part of the lanes that analyses of `session` compute from its recordings.
    fn computed(&self, session: &Self::Session) -> Vec<ComputedPart>;

    /// The commands as the caller of `cx`, through the gate.
    fn caller(self: &Arc<Self>, cx: &CallContext) -> sw_api::Caller;

    /// Takes that the run of `actor` entered the stretch `entry`: what it changes of the tiles is put back at its end.
    fn tour_began(&self, session: &Self::Session, entry: EntryRef, actor: ActorId);

    /// Takes that play left the stretch `entry`, and puts back what its run changed of the tiles.
    fn tour_ended(&self, session: &Self::Session, entry: EntryRef);
}

/// Takes how the timeline of the project the call of `cx` is for plays, as the person's window tells it, and starts what
/// play meets from now on.
///
/// # Errors
///
/// The project closed, a caller who is no person, or a task that did not start.
pub fn play_told<H: TrackHost>(host: &Arc<H>, cx: &CallContext, told: PlayTold) -> Result<(), Error> {
    let session = host.session_of(cx)?;
    let me = host.actors().me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    if me.kind != ActorKind::Person {
        return Err(Error::denied("the window with the timeline alone tells how it plays"));
    }
    let by = match told {
        PlayTold::Playing(course) | PlayTold::Corrected(course) => by(&**host, connection(cx), course.asked_by),
        PlayTold::Paused | PlayTold::Unknown(_) => None,
    };
    let project = session.key();
    host.tracks().told_from(connection(cx), project);
    let track = host.tracks().of(project);
    if matches!(told, PlayTold::Paused | PlayTold::Unknown(_)) {
        track.rests(host.clock().now(), host.cursor(&session));
    }
    if track.told(told, by) {
        let stage = Playing { host: Arc::downgrade(host), project, read: Mutex::new(None) };
        let work = follow(stage, track.clone());
        host.tasks().spawn(FOLLOW_TASK, Box::pin(work)).map_err(|error| {
            track.unfollowed();
            Error::unavailable(format!("no script of the timeline starts: {error}"))
        })?;
    }
    Ok(())
}

/// Whose play it is that `asked_by` asked for, told by the window on `window`: a script plays for who started it. `None` once
/// that one left.
fn by<H: ScriptHost>(host: &H, window: Connection, asked_by: Option<ActorId>) -> Option<By> {
    let Some(mut actor) = asked_by else {
        return Some(By { connection: window, is_agents: false });
    };
    if let Some(started_by) = host.scripting().runs.starter_of(actor) {
        actor = started_by;
    }
    let of = |connection: &Connection| host.actors().me(*connection).is_ok_and(|me| me.id == actor);
    let is_person = host.actors().get(actor)?.kind == ActorKind::Person;
    if is_person {
        return Some(By { connection: window, is_agents: false });
    }
    let connection = host.actors().connections().into_iter().find(of)?;
    Some(By { connection, is_agents: true })
}

/// The entries read last, with the state of the project they were read in.
type Read = Option<((u64, u64, usize), Arc<[Entry]>)>;

/// An open project of the app that plays.
struct Playing<H: TrackHost> {
    host: Weak<H>,
    project: ProjectKey,
    read: Mutex<Read>,
}

impl<H: TrackHost> Playing<H> {
    fn open(&self) -> Option<(Arc<H>, Arc<H::Session>)> {
        let host = self.host.upgrade()?;
        // a window that is gone tells no pause
        let window = host.tracks().of(self.project).window()?;
        host.actors().me(window).ok()?;
        let session = host.session(self.project.session).filter(|session| session.key() == self.project)?;
        Some((host, session))
    }
}

impl<H: TrackHost> Stage for Playing<H> {
    fn now(&self) -> SessionTime {
        self.host.upgrade().map_or_else(SessionTime::default, |host| host.clock().now())
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        match self.host.upgrade() {
            Some(host) => host.clock().sleep_until(at),
            None => Box::pin(core::future::ready(())),
        }
    }

    fn entries(&self) -> Option<Arc<[Entry]>> {
        let (_, session) = self.open()?;
        let state = {
            let tapes = session.tapes();
            let placement = Arc::as_ptr(&tapes.captures().placement()).addr();
            (session.stores(), tapes.project_version(), placement)
        };
        let mut read = locked(&self.read);
        if let Some((of, entries)) = read.as_ref()
            && *of == state
        {
            return Some(entries.clone());
        }
        let entry = |held: Held| {
            held.shown.entry.is_on.then_some(Entry {
                entry: held.shown.id,
                script: held.script(),
                place: held.place?,
                when: held.when,
            })
        };
        let entries: Arc<[Entry]> = held::<H>(&session).into_iter().take(ENTRIES_MAX).filter_map(entry).collect();
        *read = Some((state, entries.clone()));
        Some(entries)
    }

    fn begin(&self, track: &Arc<Track>, met: Met) {
        let Some((host, session)) = self.open() else { return };
        let ready = track.by().and_then(|by| Some((by, track.ahead.take(&met, by)?)));
        if let Some(how) = ready.and_then(|(by, ready)| let_go(&host, &session, track, (by, &met), ready)) {
            track.began(&met, how);
            session.note(ChangeKind::Scripts);
            return;
        }
        let (tasks, started) = (host.tasks().clone(), track.clone());
        let work = async move {
            let how = start(&host, &session, &started, &met).await;
            started.began(&met, how);
            session.note(ChangeKind::Scripts);
        };
        if let Err(error) = tasks.spawn(START_TASK, Box::pin(work)) {
            track.began(&met, Err(NotStarted::Refused(error.to_string())));
        }
    }

    fn leave(&self, track: &Arc<Track>, left: Left) {
        let Some((host, session)) = self.open() else { return };
        let (tasks, of) = (host.tasks().clone(), track.clone());
        let work = async move { stretch::leave(&host, &session, &of, left).await };
        // without a task the run goes on until its own end: play goes on too, and nobody waits for it
        if tasks.spawn(LEAVE_TASK, Box::pin(work)).is_err() {
            track.stretches.end(left.entry);
        }
    }

    fn prepare(&self, track: &Arc<Track>, met: Met) {
        // a page has no processes for scripts
        if cfg!(target_arch = "wasm32") {
            return;
        }
        let (Some(by), Some((host, session))) = (track.by(), self.open()) else {
            return;
        };
        let Some(turn) = track.ahead.begins(&met, by) else { return };
        let (tasks, asked) = (host.tasks().clone(), track.clone());
        let work = async move { asked.ahead.made(turn, make_ready(&host, &session, (by, &met)).await) };
        if tasks.spawn(PREPARE_TASK, Box::pin(work)).is_err() {
            track.ahead.made(turn, None);
        }
    }

    fn changed(&self) {
        if let Some((_, session)) = self.open() {
            session.note(ChangeKind::Scripts);
        }
    }
}

/// Starts the script of `met` for whoever plays.
async fn start<H: TrackHost>(host: &Arc<H>, session: &Arc<H::Session>, track: &Arc<Track>, met: &Met) -> Result<ScriptRunId, NotStarted> {
    let Some(by) = track.by() else {
        return Err(NotStarted::Refused("who asked to play is gone".to_owned()));
    };
    start_for(host, session, track, met, by).await
}

/// Starts the script of `met` for `by`.
pub(crate) async fn start_for<H: TrackHost>(
    host: &Arc<H>,
    session: &Arc<H::Session>,
    track: &Arc<Track>,
    met: &Met,
    by: By,
) -> Result<ScriptRunId, NotStarted> {
    let area = EntriesArea::new(host);
    let entry = entry_of::<H>(session, met).ok_or(NotStarted::Skipped(EntrySkipped::Changed))?;
    let why = Mutex::new(None);
    let is_there = || track.is_there(met).then_some(()).ok_or(NotStarted::Left);
    let may = |look: &Look| match is_there().and_then(|()| allowed(&area, session, (by, met), (&entry, look))) {
        Ok(()) => true,
        Err(refused) => {
            *locked(&why) = Some(refused);
            false
        }
    };
    let joined = |actor| joins(host, session, track, (by, met), actor);
    let entering = Entering { may: Some(Box::new(may)), seen: None, joined: Box::new(joined) };
    let cx = host.context(by.connection, session.key());
    let run = area.scripts().enter(&cx, met.entry.script, entering).await;
    run.map_err(|error| match error {
        CallError::Api(ScriptsError::Unseen) => locked(&why).take().unwrap_or(NotStarted::Skipped(EntrySkipped::Changed)),
        CallError::Api(ScriptsError::Runs) => NotStarted::Full,
        CallError::Api(ScriptsError::UnknownScript) => NotStarted::Skipped(EntrySkipped::ScriptGone),
        other => NotStarted::Refused(other.to_string()),
    })
}

/// The entry play met, as the project holds it now.
fn entry_of<H: TrackHost>(session: &H::Session, met: &Met) -> Option<Held> {
    held::<H>(session).into_iter().find(|held| held.shown.id == met.entry.entry)
}

/// Notes that the run of `actor` begins for `met`, before its script does anything.
fn joins<H: TrackHost>(host: &Arc<H>, session: &H::Session, track: &Track, (by, met): (By, &Met), actor: ActorId) {
    track.joined(met, actor, host.clock().now());
    if !by.is_agents {
        host.let_move(session, actor);
    }
    if stretch::is_stretch(&met.entry) {
        host.tour_began(session, met.entry.entry, actor);
    }
}

/// Makes the script of `met` ready for `by`. `None` when it may not start as it is now, and when no process is free: what is
/// to be said of that is said at its time.
async fn make_ready<H: TrackHost>(host: &Arc<H>, session: &Arc<H::Session>, (by, met): (By, &Met)) -> Option<Prepared> {
    let area = EntriesArea::new(host);
    let entry = entry_of::<H>(session, met)?;
    let cx = host.context(by.connection, session.key());
    let look = area.scripts().look(&cx, met.entry.script).await.ok()?;
    allowed(&area, session, (by, met), (&entry, &look)).ok()?;
    area.scripts().prepare(&cx, met.entry.script).await.ok()
}

/// Lets the run `ready` go for `met`, when the entry may start its script as both are now. `None` when it ended while it stood
/// ready, so that the script is to start anew.
fn let_go<H: TrackHost>(
    host: &Arc<H>,
    session: &Arc<H::Session>,
    track: &Track,
    (by, met): (By, &Met),
    ready: Prepared,
) -> Option<Result<ScriptRunId, NotStarted>> {
    let Some(entry) = entry_of::<H>(session, met) else {
        return Some(Err(NotStarted::Skipped(EntrySkipped::Changed)));
    };
    if let Err(why) = allowed(&EntriesArea::new(host), session, (by, met), (&entry, ready.look())) {
        return Some(Err(why));
    }
    joins(host, session, track, (by, met), ready.actor());
    match ready.go() {
        Ok(run) => Some(Ok(run)),
        Err(CallError::Api(ScriptsError::UnknownScript)) => Some(Err(NotStarted::Skipped(EntrySkipped::ScriptGone))),
        Err(CallError::Api(ScriptsError::Changed { .. })) => Some(Err(NotStarted::Skipped(EntrySkipped::Changed))),
        Err(_) => None,
    }
}

/// Whether the entry play met may start its script, which is as `look` says.
pub(crate) fn allowed<H: TrackHost>(
    area: &EntriesArea<'_, H>,
    session: &H::Session,
    (by, met): (By, &Met),
    (entry, look): (&Held, &Look),
) -> Result<(), NotStarted> {
    if !by.is_agents && !look.is_known {
        return Err(NotStarted::Foreign);
    }
    if met.speed != 1 && look.drives_a_device() {
        return Err(NotStarted::Skipped(EntrySkipped::DrivesADevice));
    }
    let is_free = by.is_agents || look.is_shipped || area.scripts().never_confirms();
    let is_agreed = is_free || area.scripts().has_agreed(session, &part(entry, look));
    is_agreed.then_some(()).ok_or(NotStarted::Skipped(EntrySkipped::Changed))
}

//! The demo's data written by its script (SCR-13): the tracks of each scene, made and filled by `tour/data.rhai` of
//! `sw_script`, which a person can read and change.
//!
//! The script runs once, before anyone is in the demo, without a click. So the gate at each of its calls ([Filling]) passes only
//! the commands that make tracks and fill them ([COMMANDS]), up to [BYTES_MAX] and [TRACKS_MAX], and it is stopped after
//! [TIME_MAX]. While it runs it is a job of the session its caller is on, where it shows how far it is and can be cancelled.

use crate::process::Process;
use crate::script_demo::DemoTime;
use crate::state::Session;
use crate::{Commands, Served};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use sw_actors::Connection;
use sw_api::ScopewrightByPath;
use sw_api_types::{ActorId, RunId, SessionSpan, SessionTime};
use sw_demo::{Take, Written};
use sw_jobs::{Ended, Stop};
use sw_script::shipped::DEMO_DATA;
use sw_script::{Api, AtEnd, Follow, Language, Limits, NewRun, RunOf, Started, unasked};
use sw_script_api::{RunProgress, ScriptId, ScriptRevision, ScriptRunId, ScriptRunOn, ScriptRunOwned, ScriptRunStateOwned, ScriptUse};
use sw_scripts::Told;
use sw_session::MadeTrack;
use sw_session_api::{ChangeKind, JobId};
use sw_session_host::calls::connection;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error};
use ww_self::ApiBundleOwned;
use ww_si::Permille;

/// Longest time the script has to write the data.
const TIME_MAX: SessionSpan = SessionSpan::new(60_000_000_000);
/// Most bytes its calls carry in all.
const BYTES_MAX: u64 = 64_000_000;
/// Most tracks it makes.
const TRACKS_MAX: usize = 64;
/// How often the job looks how far the script is, and whether it is to stop.
const TICK: SessionSpan = SessionSpan::new(200_000_000);

/// The commands the script may call: each is one a script may call without a click ([unasked::UNASKED]).
const COMMANDS: [&str; 6] = [
    "capture.append",
    "capture.append_frames",
    "capture.append_levels",
    "capture.append_samples",
    "capture.create_block_tracks",
    "capture.create_tracks",
];

/// The command the job is of.
const JOB: &str = "session.demo";
/// What the job does.
const PHASE: &str = "making the demo's data";

/// The scenes as they were written: when the first of them begins, and each with its run.
pub(crate) type Scenes = (SessionTime, Vec<(RunId, Written)>);

/// Runs the demo's data script on `session` for the caller of `cx`, as the project's script `id`: the scenes it wrote.
///
/// # Errors
///
/// Why the data is not there: the script failed, was stopped, took too long, or wrote other tracks than the demo shows.
pub(crate) async fn fill(
    process: &Arc<Process>,
    cx: &CallContext,
    (session, id): (&Arc<Session>, ScriptId),
    language: Arc<dyn Language>,
) -> Result<Scenes, Error> {
    let me = process.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    let (held, actor) = sw_scripts::join_shipped(process, cx, (session.key(), DEMO_DATA.name))?;
    let api = Api::new(Arc::new(filling(process, held.connection())), commands(process, held.connection()).caller());
    let table = Arc::new(api.table().await?);
    let new = NewRun {
        of: RunOf {
            session: session.id,
            script: id,
            revision: ScriptRevision(1),
            used_as: ScriptUse::Program,
            actor,
            started_by: me.id,
            on: ScriptRunOn::Session,
        },
        text: DEMO_DATA.text.to_owned(),
        language,
        api,
        table,
        time: Arc::new(DemoTime(process.clock.clone())),
        limits: Limits::default().of_a_start_page(),
        // it switches nothing on
        at_end: AtEnd::Nothing,
        safe: Vec::new(),
        cleans_up: None,
        guards: None,
        pace: None,
        output_folder: None,
        // dropped in this order: the end is told once the run's connection left
        keep: Box::new((held, Told::new(process, session.id))),
    };
    let Started(run) = process.scripts.runs.start(new).map_err(|error| Error::unavailable(error.to_string()))?;
    let running = Running { process, run };
    let ended = running.ended(Job::start(process, cx, me.id)).await;
    // the script's connection leaves only after its end is told: its tracks end here, whichever comes first
    end_tracks(session, actor);
    ended?;
    written(session).ok_or_else(|| Error::internal("the demo's script did not make the tracks of every scene"))
}

/// The commands as the script on `caller` calls them.
fn commands(process: &Arc<Process>, caller: Connection) -> Commands {
    Commands { process: process.clone(), caller, project: None }
}

/// The commands by path as the script on `caller` reaches them.
fn filling(process: &Arc<Process>, caller: Connection) -> Filling<ScopewrightByPath<Served>> {
    let root = ScopewrightByPath::<Served>::new(commands(process, caller).served()).with_api(crate::api());
    Filling { root, bytes: AtomicU64::new(0), tracks: AtomicUsize::new(0) }
}

/// Ends the tracks `actor` made in `session`.
fn end_tracks(session: &Session, actor: ActorId) {
    let now = session.clock.now();
    session.change_tapes(|tapes| {
        // listed under the lock of the tapes, as [crate::made::end_left] does
        let others: Vec<ActorId> = session.actors.list().iter().map(|other| other.id).filter(|id| *id != actor).collect();
        tapes.finish_made_of_left(&others, now);
    });
}

/// The scenes in `session`, each on the tape of its name; `None` when one is missing a track.
fn written(session: &Session) -> Option<Scenes> {
    let tapes = session.tapes();
    let mut from = None;
    let mut scenes = Vec::with_capacity(Take::ALL.len());
    for take in Take::ALL {
        let tape = tapes.list().iter().find(|tape| tape.name().as_str() == take.name())?;
        let run = tape.runs().iter().rfind(|run| run.made().is_some())?;
        let tracks: Vec<_> = run.made()?.tracks().iter().map(MadeTrack::id).collect();
        let tracks = match (take, tracks.as_slice()) {
            (Take::Bits, &[track]) => Written::Bits(track),
            (Take::Sound, &[track]) => Written::Sound(track),
            (Take::Pwm, &[x, x_out, y, y_out]) => Written::Pwm([x, x_out, y, y_out]),
            (Take::Can, &[track]) => Written::Frames(track),
            _ => return None,
        };
        from.get_or_insert(run.start());
        scenes.push((run.id(), tracks));
    }
    Some((from?, scenes))
}

/// The commands that make tracks and fill them, within the limits; every other one is refused.
struct Filling<B> {
    root: B,
    /// The bytes its calls carried.
    bytes: AtomicU64,
    /// The tracks it asked for.
    tracks: AtomicUsize,
}

impl<B> Filling<B> {
    /// Counts the call `op` of the command `ids` lead to in `api`, or says why it is refused.
    fn allow(&self, api: &ApiBundleOwned, ids: &[u32], op: &PathOp) -> Result<(), String> {
        let name = unasked::name_of(api, ids);
        let PathOp::Call(args) = op else {
            return Err("the demo's data script only calls commands".to_owned());
        };
        if !COMMANDS.contains(&name.as_str()) {
            return Err(format!("`{name}` is refused: the demo's data script makes tracks and fills them, nothing else"));
        }
        unasked::check(api, ids, op)?;
        let size = u64::try_from(args.len()).unwrap_or(u64::MAX);
        if self.bytes.fetch_add(size, Ordering::AcqRel).saturating_add(size) > BYTES_MAX {
            return Err(format!("the demo's data takes at most {BYTES_MAX} bytes"));
        }
        if name.starts_with("capture.create") {
            let args = unasked::args_of(api, ids, op)?;
            let more = args.pointer("/tracks/tracks").and_then(serde_json::Value::as_array).map_or(1, Vec::len);
            if self.tracks.fetch_add(more, Ordering::AcqRel).saturating_add(more) > TRACKS_MAX {
                return Err(format!("the demo's data has at most {TRACKS_MAX} tracks"));
            }
        }
        Ok(())
    }
}

impl<B: ByPath> ByPath for Filling<B> {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.root.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        let allowed = match self.root.api() {
            Some(api) => self.allow(&api, path, &op),
            None => Err("the command API has no model".to_owned()),
        };
        match allowed {
            Ok(()) => self.root.request(cx, path, op),
            Err(why) => Box::pin(core::future::ready(Err(Error::denied(why)))),
        }
    }
}

/// The run of the script; it is stopped when nobody waits for it any more.
struct Running<'a> {
    process: &'a Arc<Process>,
    run: ScriptRunId,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        // one that ended stays as it ended
        let _ = self.process.scripts.runs.stop(self.run);
    }
}

impl Running<'_> {
    /// Waits for its end, which `job` tells of; stops it when that is cancelled, or after [TIME_MAX].
    async fn ended(&self, mut job: Option<Job>) -> Result<(), Error> {
        let (clock, runs) = (&self.process.clock, &self.process.scripts.runs);
        let until = clock.now() + TIME_MAX;
        let mut follow = runs.follow(self.run);
        let mut stopped = None;
        loop {
            let info = runs.status(self.run).ok_or_else(|| Error::internal("the run of the demo's script is gone"))?;
            if info.ended.is_some() {
                // a cancel holds, also where the script got to its end before it was stopped
                let is_cancelled = job.as_ref().is_some_and(|job| job.stop.asked());
                let stopped = if is_cancelled { Some(Why::Cancelled) } else { stopped };
                let outcome = outcome(&info, stopped);
                if let Some(job) = &mut job {
                    job.end(&outcome, stopped);
                }
                return outcome.map_err(Error::unavailable);
            }
            if let (Some(job), Some(progress)) = (&mut job, info.progress) {
                job.tell(part_done(progress));
            }
            let now = clock.now();
            if stopped.is_none() {
                stopped = if job.as_ref().is_some_and(|job| job.stop.asked()) {
                    Some(Why::Cancelled)
                } else {
                    (now >= until).then_some(Why::TooLong)
                };
                if stopped.is_some() {
                    let _ = runs.stop(self.run);
                }
            }
            futures_lite::future::or(clock.sleep_until(now + TICK), moved(follow.as_mut())).await;
        }
    }
}

/// Why the script was stopped.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Why {
    /// The person or an agent cancelled the job.
    Cancelled,
    /// [TIME_MAX] passed.
    TooLong,
}

/// How the run `info`, which ended, went; `stopped` when it was stopped here.
fn outcome(info: &ScriptRunOwned, stopped: Option<Why>) -> Result<(), String> {
    match (&info.state, stopped) {
        (ScriptRunStateOwned::Done, None | Some(Why::TooLong)) => Ok(()),
        (ScriptRunStateOwned::Failed { error }, None) => {
            let line = error.at.map(|at| format!(" at line {}", at.line)).unwrap_or_default();
            Err(format!("the demo's script failed{line}: {}", error.message.as_str()))
        }
        (_, Some(Why::TooLong)) => Err(format!("the demo's script took more than {} s", TIME_MAX.get() / 1_000_000_000)),
        _ => Err("the demo's script was stopped".to_owned()),
    }
}

/// How much of the work `progress` says is done.
fn part_done(progress: RunProgress) -> Permille<u16> {
    let done = progress.done.get().saturating_mul(1000).checked_div(progress.of.get()).unwrap_or(0);
    Permille::new(u16::try_from(done.min(1000)).expect("at most 1000"))
}

/// Waits until the run `follow` is of moved on; for ever without one.
async fn moved(follow: Option<&mut Follow>) {
    match follow {
        // after its last event the status says that the run ended
        Some(follow) => {
            let _event = follow.next().await;
        }
        None => core::future::pending().await,
    }
}

/// The script's work as a job of the session its caller is on.
struct Job {
    session: Arc<Session>,
    id: JobId,
    stop: Stop,
    /// What it told last.
    done: Permille<u16>,
}

impl Job {
    /// Lists it for `actor`; `None` for a caller on no session, and where the session has no room for another job: the data is
    /// written all the same.
    fn start(process: &Arc<Process>, cx: &CallContext, actor: ActorId) -> Option<Self> {
        let session = process.session(cx).ok()?;
        let started = session.work.jobs().start(JOB, actor, PHASE);
        let (id, stop) = started.ok()?;
        session.note(ChangeKind::Jobs);
        Some(Self { session, id, stop, done: Permille::new(0) })
    }

    fn tell(&mut self, done: Permille<u16>) {
        if self.done != done {
            self.done = done;
            self.session.work.jobs().progress(self.id, done, PHASE);
            self.session.note(ChangeKind::Jobs);
        }
    }

    fn end(&mut self, outcome: &Result<(), String>, stopped: Option<Why>) {
        let end = match outcome {
            Ok(()) => Ended::Done,
            Err(_) if stopped == Some(Why::Cancelled) => Ended::Cancelled,
            Err(why) => Ended::Failed(why),
        };
        self.session.work.jobs().end(self.id, end);
        self.session.note(ChangeKind::Jobs);
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // one that ended stays as it ended; one nobody waits for any more ends here
        self.session.work.jobs().end(self.id, Ended::Cancelled);
    }
}

#[cfg(test)]
mod tests {
    use super::{BYTES_MAX, COMMANDS, TRACKS_MAX, filling, part_done};
    use crate::Commands;
    use futures_lite::future::block_on;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use sw_actors::{Actors, Connection, Settings};
    use sw_script::{CommandKind, Table, unasked};
    use sw_script_api::RunProgress;
    use sw_session_host::{SystemClock, Threads};
    use wire_weaver::CallContext;
    use wire_weaver::by_path::{ByPath as _, PathOp};
    use ww_si::Count;

    fn commands() -> Commands {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Settings::default(), sw_session_host::Clock::now(&*clock)).expect("the person joins");
        Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16])
    }

    fn table(commands: &Commands) -> Table {
        let mut table = Table::default();
        table.add("", &[], &filling(&commands.process, Connection::LOCAL).api().expect("the commands have a model"));
        table
    }

    #[test]
    fn only_the_commands_that_make_and_fill_tracks_pass() {
        let commands = commands();
        let gate = filling(&commands.process, Connection::LOCAL);
        let table = table(&commands);
        assert!(COMMANDS.iter().all(|path| unasked::UNASKED.contains(path) && table.find(path).is_some()));
        let methods = table.iter().filter(|command| command.kind == CommandKind::Method);
        let others: Vec<&str> = methods.map(|command| command.path.as_str()).filter(|path| !COMMANDS.contains(path)).collect();
        for named in ["session.open", "view.show", "capture.record", "scripts.run"] {
            assert!(others.contains(&named), "{named}");
        }
        for path in others {
            let ids = table.find(path).expect("a command").ids;
            let answer = block_on(gate.request(&CallContext::local(), &ids, PathOp::Call(Vec::new())));
            let error = answer.err().map(|error| error.to_string()).unwrap_or_default();
            assert!(error.contains("is refused"), "`{path}`: {error}");
        }
    }

    #[test]
    fn a_call_past_the_limits_is_refused() {
        let commands = commands();
        let gate = filling(&commands.process, Connection::LOCAL);
        let api = gate.api().expect("the commands have a model");
        let table = table(&commands);
        let ids = table.find("capture.append_levels").expect("a command").ids;
        assert_eq!(gate.allow(&api, &ids, &PathOp::Call(vec![0; 8])), Ok(()));
        gate.bytes.store(BYTES_MAX, Ordering::Release);
        let refused = gate.allow(&api, &ids, &PathOp::Call(vec![0])).expect_err("past the size");
        assert!(refused.contains(&BYTES_MAX.to_string()), "{refused}");
        const { assert!(TRACKS_MAX >= 7, "the demo has 7 tracks") };
    }

    #[test]
    fn the_part_done_is_of_the_whole_and_never_past_it() {
        let part = |done, of| part_done(RunProgress { done: Count::new(done), of: Count::new(of) }).get();
        assert_eq!([part(0, 506), part(253, 506), part(506, 506), part(9, 3), part(1, 0)], [0, 500, 1000, 1000, 0]);
    }
}

//! The demo's data written by its script (SCR-13): the tracks of each scene, made and filled by `tour/data.rhai` of
//! `sw_script`, which a person can read and change.
//!
//! It runs before anyone is in the demo, without a click, once for each scene side by side ([crate::demo_parts]). So the
//! gate at each of its calls ([Filling]) passes only the commands that make tracks and fill them ([COMMANDS]), up to
//! [BYTES_MAX] and [TRACKS_MAX] in all, and it is stopped after a while. While it runs it is a job of the session its
//! caller is on, where it shows how far it is and can be cancelled.

use crate::commands::Commands;
use crate::demo_parts::{PARTS, Parts, StillTime, Turns, Watch, text_of};
use crate::process::Process;
use crate::served::Served;
use crate::state::Session;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use sw_actors::Connection;
use sw_api::ScopewrightByPath;
use sw_api_types::{ActorId, RunId, SessionTime, TapeRun};
use sw_demo::{Take, Written};
use sw_jobs::{Ended, Stop};
use sw_script::shipped::DEMO_DATA;
use sw_script::{Api, AtEnd, Language, Limits, NewRun, RunOf, unasked};
use sw_script_api::{ScriptId, ScriptRevision, ScriptRunOn, ScriptUse};
use sw_scripts::Told;
use sw_session::{MadeTrack, Run, Tape, Tapes};
use sw_session_api::{ChangeKind, JobId};
use sw_session_host::calls::connection;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error};
use ww_self::ApiBundleOwned;
use ww_si::Permille;

/// Most bytes its calls carry in all.
const BYTES_MAX: u64 = 64_000_000;
/// Most tracks it makes.
const TRACKS_MAX: usize = 64;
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

/// Runs the demo's data script on `session` for the caller of `cx`, as the project's script `id`, and starts the analyses
/// of each scene once it is there: the scenes it wrote.
///
/// # Errors
///
/// Why the data is not there: the script failed, was stopped, took too long, or wrote other tracks than the demo shows; or
/// an analysis that did not start.
pub(crate) async fn fill(
    process: &Arc<Process>,
    cx: &CallContext,
    (session, id): (&Arc<Session>, ScriptId),
    language: Arc<dyn Language>,
) -> Result<Scenes, Error> {
    let me = process.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    let (held, actor) = sw_scripts::join_shipped(process, cx, (session.key(), DEMO_DATA.name))?;
    let (caller, turns, counts) = (held.connection(), Arc::new(Turns::default()), Arc::new(Counts::default()));
    let api = |part| {
        let filling = filling(process, caller, (part, turns.clone(), counts.clone()));
        Api::new(Arc::new(filling), commands(process, caller).caller())
    };
    let table = Arc::new(api(0).table().await?);
    let time = Arc::new(StillTime { now: session.clock.now(), clock: process.clock.clone() });
    let held = Arc::new(held);
    let new = |part: usize| NewRun {
        of: RunOf {
            session: session.id,
            script: id,
            revision: ScriptRevision(1),
            used_as: ScriptUse::Program,
            actor,
            started_by: me.id,
            on: ScriptRunOn::Session,
        },
        text: text_of(Take::ALL[part]),
        language: language.clone(),
        api: api(part),
        table: table.clone(),
        time: time.clone(),
        limits: Limits::default().of_a_start_page(),
        // it switches nothing on
        at_end: AtEnd::Nothing,
        safe: Vec::new(),
        cleans_up: None,
        guards: None,
        pace: None,
        output_folder: None,
        // dropped in this order: the end is told once the last run's connection left
        keep: Box::new((held.clone(), Told::new(process, session.id))),
    };
    let job = Job::start(process, cx, me.id);
    let mut ends = Ends {
        job,
        session,
        script: actor,
        opener: me.id,
        ended: [false; PARTS],
        analysed: 0,
    };
    let ended = Parts::new(process, turns.clone()).run(new, &mut ends).await;
    ends.job.end(&ended);
    // the script's connection leaves only after its end is told: its tracks end here, whichever comes first
    end_tracks(session, actor);
    ended?;
    written(session).ok_or_else(missing)
}

/// The commands as the script on `caller` calls them.
fn commands(process: &Arc<Process>, caller: Connection) -> Commands {
    Commands { process: process.clone(), caller, project: None }
}

/// The commands by path as the run of part `part` on `caller` reaches them.
fn filling(
    process: &Arc<Process>,
    caller: Connection,
    (part, turns, counts): (usize, Arc<Turns>, Arc<Counts>),
) -> Filling<ScopewrightByPath<Served>> {
    let root = ScopewrightByPath::<Served>::new(commands(process, caller).served()).with_api(crate::commands::api());
    Filling { root, part, turns, counts }
}

/// The run of made tracks on the tape named as `take`.
fn made_run(tapes: &Tapes, take: Take) -> Option<(&Tape, &Run)> {
    let tape = tapes.list().iter().find(|tape| tape.name().as_str() == take.name())?;
    let run = tape.runs().iter().rfind(|run| run.made().is_some())?;
    Some((tape, run))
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
    let (_, first) = made_run(&tapes, Take::ALL[0])?;
    let scenes = Take::ALL.iter().map(|take| scene(&tapes, *take)).collect::<Option<_>>()?;
    Some((first.start(), scenes))
}

/// The run of the scene `take` with its tracks; `None` when one is missing.
fn scene(tapes: &Tapes, take: Take) -> Option<(RunId, Written)> {
    let (_, run) = made_run(tapes, take)?;
    let tracks: Vec<_> = run.made()?.tracks().iter().map(MadeTrack::id).collect();
    let tracks = match (take, tracks.as_slice()) {
        (Take::Bits, &[track]) => Written::Bits(track),
        (Take::Sound, &[track]) => Written::Sound(track),
        (Take::Pwm, &[x, x_out, y, y_out]) => Written::Pwm([x, x_out, y, y_out]),
        (Take::Can, &[track]) => Written::Frames(track),
        _ => return None,
    };
    Some((run.id(), tracks))
}

/// What the runs of all parts asked for.
#[derive(Default)]
struct Counts {
    /// The bytes their calls carried.
    bytes: AtomicU64,
    /// The tracks.
    tracks: AtomicUsize,
}

/// The commands that make tracks and fill them, within the limits; every other one is refused.
struct Filling<B> {
    root: B,
    /// The part that calls, from 0.
    part: usize,
    turns: Arc<Turns>,
    counts: Arc<Counts>,
}

/// What a call that is let through does.
#[derive(Debug, PartialEq, Eq)]
enum Allowed {
    /// It makes tracks, in the order of the parts.
    Makes,
    /// It fills them.
    Fills,
}

impl<B> Filling<B> {
    /// Counts the call `op` of the command `ids` lead to in `api`, or says why it is refused.
    fn allow(&self, api: &ApiBundleOwned, ids: &[u32], op: &PathOp) -> Result<Allowed, String> {
        let name = unasked::name_of(api, ids);
        let PathOp::Call(args) = op else {
            return Err("the demo's data script only calls commands".to_owned());
        };
        if !COMMANDS.contains(&name.as_str()) {
            return Err(format!("`{name}` is refused: the demo's data script makes tracks and fills them, nothing else"));
        }
        unasked::check(api, ids, op)?;
        let size = u64::try_from(args.len()).unwrap_or(u64::MAX);
        if self.counts.bytes.fetch_add(size, Ordering::AcqRel).saturating_add(size) > BYTES_MAX {
            return Err(format!("the demo's data takes at most {BYTES_MAX} bytes"));
        }
        if !name.starts_with("capture.create") {
            return Ok(Allowed::Fills);
        }
        let args = unasked::args_of(api, ids, op)?;
        let more = args.pointer("/tracks/tracks").and_then(serde_json::Value::as_array).map_or(1, Vec::len);
        if self.counts.tracks.fetch_add(more, Ordering::AcqRel).saturating_add(more) > TRACKS_MAX {
            return Err(format!("the demo's data has at most {TRACKS_MAX} tracks"));
        }
        Ok(Allowed::Makes)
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
            Ok(Allowed::Fills) => self.root.request(cx, path, op),
            Ok(Allowed::Makes) => Box::pin(async move {
                self.turns.wait(self.part).await;
                let answer = self.root.request(cx, path, op).await;
                self.turns.pass(self.part);
                answer
            }),
            Err(why) => Box::pin(core::future::ready(Err(Error::denied(why)))),
        }
    }
}

/// The script's work as a job of the session its caller is on; without one for a caller on no session, and where the session
/// has no room for another job: the data is written all the same.
struct Job(Option<Listed>);

/// A job in the list.
struct Listed {
    session: Arc<Session>,
    id: JobId,
    stop: Stop,
    /// What it told last.
    done: Permille<u16>,
}

impl Job {
    /// Lists it for `actor`.
    fn start(process: &Arc<Process>, cx: &CallContext, actor: ActorId) -> Self {
        let listed = process.session(cx).ok().and_then(|session| {
            let (id, stop) = session.work.jobs().start(JOB, actor, PHASE).ok()?;
            session.note(ChangeKind::Jobs);
            Some(Listed { session, id, stop, done: Permille::new(0) })
        });
        Self(listed)
    }

    fn end(&self, outcome: &Result<(), Error>) {
        let Some(job) = &self.0 else { return };
        let why = outcome.as_ref().err().map(ToString::to_string);
        let end = match &why {
            None => Ended::Done,
            Some(_) if job.stop.asked() => Ended::Cancelled,
            Some(why) => Ended::Failed(why),
        };
        job.session.work.jobs().end(job.id, end);
        job.session.note(ChangeKind::Jobs);
    }
}

impl Job {
    fn tell(&mut self, done: Permille<u16>) {
        let Some(job) = self.0.as_mut().filter(|job| job.done != done) else {
            return;
        };
        job.done = done;
        job.session.work.jobs().progress(job.id, done, PHASE);
        job.session.note(ChangeKind::Jobs);
    }
}

/// The scenes as their runs end: the tracks of each end then, and its analyses start beside the runs still going.
struct Ends<'a> {
    job: Job,
    session: &'a Arc<Session>,
    /// The script, whose tracks they are.
    script: ActorId,
    /// Who opened the demo, whose analyses they are.
    opener: ActorId,
    /// Which parts ended.
    ended: [bool; PARTS],
    /// How many parts, from the first, have their analyses.
    analysed: usize,
}

impl Ends<'_> {
    /// Ends the tracks of `take`.
    fn seal(&self, take: Take) {
        let now = self.session.clock.now();
        self.session.change_tapes(|tapes| {
            let of_scene = made_run(tapes, take).map(|(tape, run)| TapeRun { tape: tape.id(), run: run.id() });
            if let Some(run) = of_scene {
                // one that ended already stays as it is
                let _ = tapes.finish_made(run, self.script, now);
            }
        });
    }
}

impl Watch for Ends<'_> {
    fn tell(&mut self, done: Permille<u16>) {
        self.job.tell(done);
    }

    fn is_cancelled(&self) -> bool {
        self.job.0.as_ref().is_some_and(|job| job.stop.asked())
    }

    fn ended(&mut self, part: usize) -> Result<(), Error> {
        self.seal(Take::ALL[part]);
        self.ended[part] = true;
        // in the order of the scenes, whichever ends first; no scene waits for one without analyses
        while let Some(take) = Take::ALL.get(self.analysed) {
            let is_analysed = matches!(take, Take::Sound | Take::Can);
            if is_analysed && !self.ended[self.analysed] {
                break;
            }
            self.analysed += 1;
            if is_analysed {
                let scene = scene(&self.session.tapes(), *take).ok_or_else(missing)?;
                let started = crate::demo_steps::analyse((self.session, self.opener), &[scene]);
                started.map_err(|error| Error::internal(format!("an analysis of the demo did not start: {error}")))?;
            }
        }
        Ok(())
    }
}

/// The error of a scene without its tracks.
fn missing() -> Error {
    Error::internal("the demo's script did not make the tracks of every scene")
}

impl Drop for Listed {
    fn drop(&mut self) {
        // one that ended stays as it ended; one nobody waits for any more ends here
        self.session.work.jobs().end(self.id, Ended::Cancelled);
    }
}

#[cfg(test)]
mod tests {
    use super::{Allowed, BYTES_MAX, COMMANDS, Counts, Filling, TRACKS_MAX, filling};
    use crate::commands::Commands;
    use crate::served::Served;
    use futures_lite::future::block_on;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use sw_actors::{Actors, Connection, Settings};
    use sw_api::ScopewrightByPath;
    use sw_script::{CommandKind, Table, unasked};
    use sw_session_host::{SystemClock, Threads};
    use wire_weaver::CallContext;
    use wire_weaver::by_path::{ByPath as _, PathOp};

    fn commands() -> Commands {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Settings::default(), sw_session_host::Clock::now(&*clock)).expect("the person joins");
        Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16])
    }

    /// The gate of the first part.
    fn gate(commands: &Commands) -> Filling<ScopewrightByPath<Served>> {
        filling(&commands.process, Connection::LOCAL, (0, Arc::default(), Arc::new(Counts::default())))
    }

    fn table(commands: &Commands) -> Table {
        let mut table = Table::default();
        table.add("", &[], &gate(commands).api().expect("the commands have a model"));
        table
    }

    #[test]
    fn only_the_commands_that_make_and_fill_tracks_pass() {
        let commands = commands();
        let gate = gate(&commands);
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
        let gate = gate(&commands);
        let api = gate.api().expect("the commands have a model");
        let table = table(&commands);
        let ids = table.find("capture.append_levels").expect("a command").ids;
        assert_eq!(gate.allow(&api, &ids, &PathOp::Call(vec![0; 8])), Ok(Allowed::Fills));
        gate.counts.bytes.store(BYTES_MAX, Ordering::Release);
        let refused = gate.allow(&api, &ids, &PathOp::Call(vec![0])).expect_err("past the size");
        assert!(refused.contains(&BYTES_MAX.to_string()), "{refused}");
        const { assert!(TRACKS_MAX >= 7, "the demo has 7 tracks") };
    }
}

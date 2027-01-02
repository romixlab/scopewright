//! A script tried on the demo (SCR-1): on a session of its own with a pretend dongle, apart from everything the caller
//! has open.
//!
//! The session is that of an app of its own: its actors, its tapes in RAM, no folder, no hub and no other device. So
//! nothing the script does reaches the caller's tapes, devices or files, and it needs no list to be seen. Only
//! the commands known to stay in the demo are passed on ([stays]). The run itself is one of the caller's session, which
//! lists, follows and stops it.

use crate::dongle;
use crate::host::DemoHost;
use core::num::NonZeroUsize;
use std::sync::Arc;
use sw_actors::{Actors, Connection, Settings, Trust};
use sw_api_types::{ActorId, ActorKind, SessionTime};
use sw_devices::DemoDevice;
use sw_jobs::Host as _;
use sw_recording::RecordHost;
use sw_script::{Api, AtEnd, Limits as RunLimits, NewRun, RunOf, StartError, Started, Time, check, stays};
use sw_script_api::{ScriptRunId, ScriptRunOn, ScriptRunSpec, ScriptTextOwned, ScriptUse, ScriptsError};
use sw_scripts::{Told, actor_name, checked};
use sw_session_api::ChangeKind;
use sw_session_host::calls::connection;
use sw_session_host::host::Clock;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, CallError, Error};
use ww_self::ApiBundleOwned;

/// The role of the pretend dongle, the first one a real dongle gets: a script written for `pw0` runs unchanged.
const ROLE: &str = "pw0";
/// The script's connection in the demo's own session, where nobody else is but the person at the local one.
pub const SCRIPT: Connection = Connection(1);
/// The name of the task that moves the dongle's time on.
const CLOCK_TASK: &str = "sw-script-demo";

/// Most sessions open in a demo: its first, and one the script makes. They share the memory of one of the caller's.
const SESSIONS_MAX: NonZeroUsize = NonZeroUsize::MIN.saturating_add(1);
/// The demo's `session.open_max`: those, and the one that every setting keeps for the person, who opens none here.
const OPEN_MAX: NonZeroUsize = SESSIONS_MAX.saturating_add(1);

/// The process's clock as the run waits on it.
pub(crate) struct DemoTime(pub(crate) Arc<dyn Clock>);

impl Time for DemoTime {
    fn now(&self) -> SessionTime {
        self.0.now()
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        self.0.sleep_until(at)
    }
}

/// Who tries the script: once the person stopped them, or they left, their script does nothing more on the demo either.
pub struct Starter {
    /// The actors of the caller's process; the demo has its own.
    pub actors: Arc<Actors>,
    /// Who they are there.
    pub id: ActorId,
}

impl Starter {
    fn is_here(&self) -> bool {
        let Some(who) = self.actors.get(self.id) else { return false };
        // a person's run goes on without them, as on the session
        !who.stopped && (who.kind == ActorKind::Person || self.actors.list().iter().any(|here| here.id == who.id))
    }
}

/// Of the commands by path those that stay in the demo, for as long as its starter is here.
pub struct Apart<B> {
    root: B,
    starter: Starter,
}

impl<B: ByPath> ByPath for Apart<B> {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.root.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        if !self.starter.is_here() {
            return Box::pin(core::future::ready(Err(Error::denied("whoever started the script was stopped or left"))));
        }
        let known = match self.root.api() {
            Some(api) => stays::check(&api, path),
            None => Err("the command API has no model".to_owned()),
        };
        match known {
            Ok(()) => self.root.request(cx, path, op),
            Err(why) => Box::pin(core::future::ready(Err(Error::denied(why)))),
        }
    }
}

/// The demo's session with the script on it; dropping it closes the session and ends the dongle.
pub struct Demo<H: DemoHost> {
    /// The app it is the first session of.
    pub process: Arc<H>,
    /// The dongle: its clock ends with it.
    _device: Arc<dyn DemoDevice>,
}

impl<H: DemoHost> Drop for Demo<H> {
    fn drop(&mut self) {
        RecordHost::actors(&*self.process).leave(SCRIPT);
        // what the script left recording holds its session, so the end is asked for
        self.process.quit();
    }
}

impl<H: DemoHost> Demo<H> {
    /// A new session with a dongle of its own, for the script `script` of the actor `caller`.
    ///
    /// # Errors
    ///
    /// When the app has no pretend dongle, and when the session does not open.
    pub async fn open(process: &H, caller: &str, script: &str) -> Result<Self, Error> {
        let port = locked(process.hub()).clone();
        let device = match port {
            Some(port) => port.demo_apart().await?,
            None => None,
        };
        let device = device.ok_or_else(|| Error::unavailable("this app has no demo dongle to try a script on"))?;
        let (clock, tasks) = (RecordHost::clock(process).clone(), RecordHost::tasks(process).clone());
        let now = clock.now();
        let not_open = |why: String| Error::unavailable(format!("the demo's session did not open: {why}"));
        let actors = Arc::new(Actors::new(caller, Settings::default(), now).map_err(|error| not_open(error.to_string()))?);
        let apart = process.apart(actors.clone(), (SESSIONS_MAX, OPEN_MAX)).map_err(not_open)?;
        // from here on a failure closes the session as it drops
        let demo = Self { process: apart, _device: device.clone() };
        demo.process.mount(ROLE, device.api()).map_err(not_open)?;
        actors
            .join_script(SCRIPT, Connection::LOCAL, (script, Trust::Every), now)
            .map_err(|error| not_open(error.to_string()))?;
        tasks
            .spawn(CLOCK_TASK, Box::pin(dongle::run(clock, Arc::downgrade(&device))))
            .map_err(|error| Error::unavailable(format!("the demo's dongle did not start: {error}")))?;
        Ok(demo)
    }

    /// The commands by path, as the script `starter` tries reaches them.
    pub fn api(&self, starter: Starter) -> Api {
        Api::new(Arc::new(self.apart(starter)), self.process.caller_on(SCRIPT))
    }

    /// Of the commands by path those that stay in the demo.
    pub fn apart(&self, starter: Starter) -> Apart<Arc<dyn ByPath>> {
        Apart { root: self.process.by_path(SCRIPT), starter }
    }
}

/// Runs the script `spec` names on the demo, for the caller of `cx`: in the list of the caller's session, on a session
/// of its own that closes once the run ended. It asks for no list to be seen, as it touches nothing real.
///
/// # Errors
///
/// When the script does not check or is none to run, and when the demo does not open.
pub async fn run<H: DemoHost>(process: &Arc<H>, cx: &CallContext, spec: ScriptRunSpec) -> Result<ScriptRunId, CallError<ScriptsError>> {
    let no_language = || Error::unavailable("this app runs no scripts: it has no language for them");
    let language = process.scripting().language().ok_or_else(no_language)?;
    let me = RecordHost::actors(&**process)
        .me(connection(cx))
        .map_err(|error| Error::denied(error.to_string()))?;
    if RecordHost::actors(&**process).acts_for(me.id).is_some() {
        return Err(Error::denied("a script starts no other script").into());
    }
    let session = process.session_id_of(connection(cx));
    let text = process
        .scripting()
        .script(session, spec.script)
        .ok_or(CallError::Api(ScriptsError::UnknownScript))?;
    runnable(&text, &spec).map_err(CallError::Api)?;

    let demo = Demo::open(&**process, &me.name, actor_name(&text.info.name)).await?;
    let api = demo.api(Starter { actors: RecordHost::actors(&**process).clone(), id: me.id });
    let (table, checked) = checked(&**process, &language, &text, api.table().await?).await?;
    if let Some(error) = check::first_error(&checked) {
        return Err(CallError::Api(ScriptsError::Faulty { at: error.at }));
    }
    let new = NewRun {
        of: RunOf {
            session,
            script: spec.script,
            revision: spec.revision,
            used_as: text.info.used_as,
            // the caller's session knows no actor of the demo's
            actor: me.id,
            started_by: me.id,
            on: ScriptRunOn::Demo,
        },
        text: text.text.to_string(),
        language,
        api,
        table: Arc::new(table),
        time: Arc::new(DemoTime(RecordHost::clock(&**process).clone())),
        limits: RunLimits::default(),
        // the dongle goes with the session: the list tells what the script would leave on at a real one
        at_end: AtEnd::ListLeftOn,
        safe: checked.safe,
        cleans_up: None,
        // the pretend device goes with the app
        guards: None,
        pace: None,
        output_folder: process.script_output(),
        keep: Box::new((demo, Told::new(process, session))),
    };
    start(&**process, cx, new)
}

/// Starts `new`, and tells the caller's session of it.
fn start(process: &impl DemoHost, cx: &CallContext, new: NewRun) -> Result<ScriptRunId, CallError<ScriptsError>> {
    match process.scripting().runs.start(new) {
        Ok(Started(run)) => {
            RecordHost::session_of(process, cx)?.note(ChangeKind::Scripts);
            Ok(run)
        }
        Err(StartError::Full) => Err(CallError::Api(ScriptsError::Runs)),
        Err(error @ (StartError::Closing | StartError::Thread(_))) => Err(Error::unavailable(error.to_string()).into()),
    }
}

/// Whether `text` is the program `spec` asks for, at the revision it names.
fn runnable(text: &ScriptTextOwned, spec: &ScriptRunSpec) -> Result<(), ScriptsError> {
    if text.info.is_old {
        return Err(ScriptsError::Old);
    }
    if text.info.used_as != ScriptUse::Program {
        return Err(ScriptsError::NotAProgram);
    }
    if text.info.revision != spec.revision {
        return Err(ScriptsError::Changed { now: text.info.revision });
    }
    Ok(())
}

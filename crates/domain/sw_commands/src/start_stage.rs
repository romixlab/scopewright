//! The stage of the start page: a script plays there without a click, on a session of its own that is never saved
//! (SCR-13).
//!
//! The session is a [Commands] of its own: its actors, its tapes in RAM, its tiles, no folder, no hub and no other
//! project. Of the commands only a closed list passes ([bounds]), each call held to it as it is made. The script has a share
//! of the processor ([Pace]), which its analyses' work counts towards too.
//!
//! A pass takes [PASS]; then the session closes and the script starts anew on another, so a page left open for days holds
//! no more than one pass made.

mod bounds;
mod desk;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;

use crate::limits;
pub use bounds::{COMMANDS_MAX, STAGE_TILES_MAX, STAGE_TRACKS_MAX};
pub use desk::StageDesk;

use crate::commands::Commands;
use crate::limits::Limits;
use crate::memory;
use crate::process::Process;
use crate::script_demo::DemoTime;
use crate::served::Served;
use crate::state::{Common, Session};
use bounds::{Bounded, Bounds};
use core::convert::Infallible;
use core::pin::Pin;
use core::task::{Context, Poll};
use futures_channel::oneshot;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use sw_actors::{Actors, Connection, Settings, Trust};
use sw_api::ScopewrightByPath;
use sw_api_types::{SessionId, SessionSpan, SessionTime};
use sw_script::pace::Turn;
use sw_script::{Allowance, Api, AtEnd, Limits as RunLimits, NewRun, Pace, RunOf, Share, Started, Table, check};
use sw_script_api::{ScriptId, ScriptRevision, ScriptRunId, ScriptRunOn, ScriptRunStateOwned, ScriptUse, TextPlace};
use sw_script_track::{StartKeeper, Tried, checked_page};
use sw_scripts::NO_LANGUAGE;
use sw_session::Tapes;
use sw_session_clock::SessionClock;
use sw_session_host::host::{Clock, Tasks};
use sw_session_host::lock::locked;
use sw_settings::MemoryFull;
use wire_weaver::call::{BoxFuture, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos, Secs};

/// How long one pass takes.
pub const PASS: SessionSpan = SessionSpan::new(300_000_000_000);
/// How often a pass is looked at.
const TICK: SessionSpan = SessionSpan::new(1_000_000_000);
/// How long after the page was last drawn its script is held.
const UNSEEN_MAX: SessionSpan = SessionSpan::new(3_000_000_000);

/// Most bytes the script and its analyses put into the session, and the session holds.
const DATA_MAX: u64 = 64_000_000;

/// How much of the processor the script and its analyses may take: 10 % of one core over 10 s, the first 3 s free. A stretch
/// without a command or a wait ends by the steps of the run's limits; the longest one here is for a slow machine.
const ALLOWED: Allowance = Allowance {
    free: Nanos::new(3_000_000_000),
    share: Share::bounded(10),
    over: Nanos::new(10_000_000_000),
    above_max: Nanos::new(30_000_000_000),
    stretch_max: Nanos::new(10_000_000_000),
};

/// The script's connection on its session, where nobody else is but the page at the local one.
const SCRIPT: Connection = Connection(1);
/// The name the script has on its session.
const NAME: &str = "start page";
/// The name of the task that plays the page.
const PLAY_TASK: &str = "sw-start-page";

/// What the stage does.
#[derive(Clone)]
pub enum StageState {
    /// The text is checked; nothing plays yet.
    Checks,
    /// The script plays, or it ended by itself and its picture stays until the pass ends.
    Plays(StageShown),
    /// It stopped, and does not start again by itself.
    Stopped(StageStop),
}

/// The session a pass plays on, for the window that draws it.
#[derive(Clone)]
pub struct StageShown {
    /// Which pass it is, from 1: each has another session.
    pub pass: u32,
    /// The session.
    pub commands: Commands,
    /// Its tiles.
    pub desk: Arc<StageDesk>,
}

/// Why the page stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageStop {
    /// Where in the text; `None` when it is of no line.
    pub at: Option<TextPlace>,
    /// The reason, in words.
    pub message: String,
}

impl StageStop {
    fn of(error: &Error) -> Self {
        Self { at: None, message: error.to_string() }
    }
}

/// Plays a start page until it drops: then its script, its analyses and its session end.
pub struct StartStage {
    shared: Arc<Shared>,
    /// Dropped with the stage, which the task hears.
    _here: oneshot::Sender<()>,
}

struct Shared {
    process: Arc<Process>,
    text: String,
    state: Mutex<StageState>,
    pass: AtomicU32,
    /// When the page was last drawn.
    drawn: AtomicI64,
    is_held: AtomicBool,
    /// The person paused it.
    is_paused: AtomicBool,
    /// Tells the window that there is something new to draw.
    wake: Box<dyn Fn() + Send + Sync>,
}

impl StartStage {
    /// What it does now.
    #[must_use]
    pub fn state(&self) -> StageState {
        locked(&self.shared.state).clone()
    }

    /// The page is on screen. The window says so with each frame it draws, at least once a second while the page plays; without it
    /// the script is held, so a page nobody sees costs nothing.
    pub fn drawn(&self) {
        let shared = &self.shared;
        shared.drawn.store(shared.process.clock.now().raw(), Ordering::Release);
        if shared.is_held.load(Ordering::Acquire) && !shared.is_paused.load(Ordering::Acquire) {
            shared.hold(false);
        }
    }

    /// Whether the person paused it.
    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.shared.is_paused.load(Ordering::Acquire)
    }

    /// Pauses the script where it is, or lets it go on.
    pub fn pause(&self, is_paused: bool) {
        self.shared.is_paused.store(is_paused, Ordering::Release);
        self.shared.hold(is_paused);
    }
}

impl Drop for StartStage {
    fn drop(&mut self) {
        // the task ends the session; what is shown of it goes at once
        *locked(&self.shared.state) = StageState::Checks;
    }
}

impl Shared {
    fn set(&self, state: StageState) {
        *locked(&self.state) = state;
        (self.wake)();
    }

    /// Holds the script, or lets it go on.
    fn hold(&self, is_held: bool) {
        self.is_held.store(is_held, Ordering::Release);
        let shown = match &*locked(&self.state) {
            StageState::Plays(shown) => Some(shown.commands.clone()),
            StageState::Checks | StageState::Stopped(_) => None,
        };
        let Some(commands) = shown else { return };
        let runs = &commands.process.scripts.runs;
        for run in runs.list(commands.focused()).iter().filter(|run| run.ended.is_none()) {
            // one that ended since is not there any more
            let _ = runs.pause(run.run, is_held);
        }
    }

    /// Whether nobody watches it play: it is off the screen, or paused.
    fn rests(&self, now: SessionTime) -> bool {
        self.is_paused.load(Ordering::Acquire) || now.raw().saturating_sub(self.drawn.load(Ordering::Acquire)) > UNSEEN_MAX.get()
    }

    /// Checks the text on the first scene; that scene with what each pass starts.
    async fn ready(&self) -> Result<(Scene, Starts), StageStop> {
        let of = |error: Error| StageStop::of(&error);
        let language = self.process.scripts.language().ok_or_else(|| of(Error::unavailable(NO_LANGUAGE)))?;
        let scene = Scene::open(&self.process).map_err(of)?;
        // the commands as the script has them: without a device
        let table = scene.api().table().await.map_err(of)?;
        let (table, checked) = checked_page(&*self.process, &language, self.text.clone(), table).await.map_err(of)?;
        match check::first_error(&checked) {
            Some(error) => Err(StageStop { at: error.at, message: error.message.clone() }),
            None => Ok((scene, (self.text.clone(), language, Arc::new(table)))),
        }
    }

    /// Plays pass after pass until one stops; why it did.
    async fn play(&self) -> StageStop {
        match self.passes().await {
            Err(stop) => stop,
        }
    }

    async fn passes(&self) -> Result<Infallible, StageStop> {
        let of = |error: Error| StageStop::of(&error);
        let (mut scene, starts) = self.ready().await?;
        loop {
            let run = scene.start(starts.clone()).map_err(of)?;
            let pass = self.pass.fetch_add(1, Ordering::AcqRel) + 1;
            self.is_held.store(false, Ordering::Release);
            // paused while the text was checked, or while one pass followed another: the first look at the pass holds it
            self.set(StageState::Plays(StageShown {
                pass,
                commands: scene.commands.of_page(),
                desk: scene.desk.clone(),
            }));
            self.passed(&scene, run).await?;
            scene = Scene::open(&self.process).map_err(of)?;
        }
    }

    /// Waits for the end of the pass in which `run` plays on `scene`.
    async fn passed(&self, scene: &Scene, run: ScriptRunId) -> Result<(), StageStop> {
        let (clock, runs) = (&self.process.clock, &scene.commands.process.scripts.runs);
        let end = clock.now() + PASS;
        let mut follow = runs.follow(run);
        loop {
            let info = runs.status(run);
            let is_over = info.as_ref().is_none_or(|info| info.ended.is_some());
            if let Some(ScriptRunStateOwned::Failed { error }) = info.map(|info| info.state) {
                return Err(StageStop { at: error.at, message: error.message.to_string() });
            }
            let now = clock.now();
            // the script is done, but an analysis it started may work on
            if is_over {
                scene.goes_on(now)?;
            }
            let rests = self.rests(now);
            if !is_over && rests && !self.is_held.load(Ordering::Acquire) {
                self.hold(true);
            }
            if now >= end && !rests {
                return Ok(());
            }
            let ended = to_the_end(follow.as_mut().filter(|_| !is_over));
            futures_lite::future::or(clock.sleep_until(next_look(now, end)), ended).await;
        }
    }
}

/// What a pass starts: the text, its language and the commands it was checked against.
type Starts = (String, Arc<dyn sw_script::Language>, Arc<Table>);

/// When a pass that ends at `end` is looked at after `now`; one that rests past its end goes on by [TICK].
fn next_look(now: SessionTime, end: SessionTime) -> SessionTime {
    let tick = now + TICK;
    if now < end { tick.min(end) } else { tick }
}

/// Waits for the end of the run `follow` is of; for ever without one.
async fn to_the_end(follow: Option<&mut sw_script::Follow>) {
    match follow {
        Some(follow) => while follow.next().await.is_some() {},
        None => core::future::pending().await,
    }
}

/// The session of one pass. Dropping it ends the script on it, then the session.
struct Scene {
    /// The commands as the script calls them.
    commands: Commands,
    desk: Arc<StageDesk>,
    bounds: Arc<Bounds>,
    pace: Arc<Pace>,
}

impl Drop for Scene {
    fn drop(&mut self) {
        // the script first, while it is still somebody: a quit waits for its end
        self.commands.quit();
        self.commands.process.actors.leave(SCRIPT);
    }
}

impl Scene {
    /// A new session for a script that runs without a click.
    fn open(process: &Process) -> Result<Self, Error> {
        let not_open = |why: String| Error::unavailable(format!("the start page's session did not open: {why}"));
        let clock = process.clock.clone();
        let now = clock.now();
        let pace = Arc::new(Pace::new(ALLOWED));
        let tasks = Arc::new(Metered {
            rest: process.tasks.clone(),
            meter: Meter { pace: pace.clone(), clock: clock.clone() },
        });
        let actors = Actors::new(NAME, Settings::default(), now).map_err(|error| not_open(error.to_string()))?;
        let limits = limits(&locked(&process.limits));
        let common = Common::new(Arc::new(actors), clock.clone(), tasks, limits);
        let mut commands = Commands::of_stage(&common, process, &limits).map_err(|error| not_open(error.to_string()))?;
        commands.caller = SCRIPT;
        let desk = StageDesk::new(&commands.process);
        // from here on a failure closes the session as it drops
        let scene = Self {
            bounds: Arc::new(Bounds::new(&commands.process, desk.clone())),
            commands,
            desk,
            pace,
        };
        scene.commands.set_widget_kinds(sw_script::unasked::WIDGETS.iter().map(|kind| (*kind).to_owned()));
        scene.commands.use_tiler(scene.desk.clone());
        scene.desk.follow();
        // a filter of CAN frames reads their identifiers with them
        let snapshots = *locked(&process.snapshots);
        *locked(&scene.commands.process.snapshots) = snapshots;
        let actors = &scene.commands.process.actors;
        let script = actors
            .join_script(SCRIPT, Connection::LOCAL, (NAME, Trust::Every), now)
            .map_err(|error| not_open(error.to_string()))?;
        // the view of its own stage is the script's to move, also after the person scrolled in it
        let session = scene.commands.process.focused();
        session.view().follow_lasting(script).map_err(|error| not_open(error.to_string()))?;
        Ok(scene)
    }

    /// Fails when the analyses the script left behind took more than they may.
    fn goes_on(&self, now: SessionTime) -> Result<(), StageStop> {
        if self.pace.turn(now) != Turn::End {
            return Ok(());
        }
        let why = self.pace.why().unwrap_or_default();
        Err(StageStop {
            at: None,
            message: format!("an analysis went on after the script: {why}"),
        })
    }

    /// The commands by path, as the script reaches them.
    fn api(&self) -> Api {
        Api::new(Arc::new(self.bounded()), self.commands.caller())
    }

    fn bounded(&self) -> Bounded<ScopewrightByPath<Served>> {
        let root = ScopewrightByPath::<Served>::new(self.commands.clone().served()).with_api(crate::commands::api());
        Bounded { root, bounds: self.bounds.clone() }
    }

    /// Starts the script `text` on it, among the runs of this session alone: it takes none of the places of the person's.
    fn start(&self, (text, language, table): Starts) -> Result<ScriptRunId, Error> {
        let process = &self.commands.process;
        let actor = process.actors.me(SCRIPT).map_err(|error| Error::denied(error.to_string()))?.id;
        let new = NewRun {
            of: RunOf {
                session: self.commands.focused(),
                script: ScriptId(0),
                revision: ScriptRevision(0),
                used_as: ScriptUse::Program,
                actor,
                started_by: actor,
                on: ScriptRunOn::Demo,
            },
            text,
            language,
            api: self.api(),
            table,
            time: Arc::new(DemoTime(process.clock.clone())),
            limits: RunLimits::default().of_a_start_page(),
            // the session goes with it
            at_end: AtEnd::Nothing,
            safe: Vec::new(),
            cleans_up: None,
            guards: None,
            pace: Some(self.pace.clone()),
            output_folder: None,
            keep: Box::new(()),
        };
        let Started(run) = process.scripts.runs.start(new).map_err(|error| Error::unavailable(error.to_string()))?;
        Ok(run)
    }
}

/// The limits of the stage's session: nothing of it reaches a disk.
fn limits(own: &Limits) -> Limits {
    Limits {
        spill_bytes: None,
        spill_idle: None,
        memory_max: Count::new(DATA_MAX),
        memory_full: MemoryFull::Stop,
        memory_warn: Secs::new(0),
        added_max: Count::new(DATA_MAX),
        untitled_keep: own.untitled_keep,
    }
}

/// Adds the time of a piece of work to a pace.
#[derive(Clone)]
struct Meter {
    pace: Arc<Pace>,
    clock: Arc<dyn Clock>,
}

impl Meter {
    fn measured<T>(&self, work: impl FnOnce() -> T) -> T {
        let from = self.clock.now();
        let done = work();
        let now = self.clock.now();
        self.pace.adds(Nanos::new(now.raw().saturating_sub(from.raw())), now);
        done
    }
}

/// The background work of the stage's session, its analyses above all: each piece counts as work of the script.
struct Metered {
    rest: Arc<dyn Tasks>,
    meter: Meter,
}

impl Tasks for Metered {
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        self.rest.spawn(name, Box::pin(Measured { work, meter: self.meter.clone() }))
    }

    fn blocking(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        let meter = self.meter.clone();
        self.rest.blocking(name, Box::new(move || meter.measured(work)))
    }

    fn spawn_computing(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        self.rest.spawn_computing(name, Box::pin(Measured { work, meter: self.meter.clone() }))
    }

    fn computing(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        let meter = self.meter.clone();
        self.rest.computing(name, Box::new(move || meter.measured(work)))
    }
}

/// Work whose steps are measured; its waits between them are not.
struct Measured {
    work: BoxFuture<'static, ()>,
    meter: Meter,
}

impl Future for Measured {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let Self { work, meter } = self.get_mut();
        meter.measured(|| work.as_mut().poll(cx))
    }
}

impl Commands {
    /// The commands of a stage over `process`. Its session has a number no session of the person's has: windows keep what
    /// they show by it.
    fn of_stage(common: &Common, process: &Process, limits: &Limits) -> Result<Self, sw_capture::CaptureError> {
        let (record, clock) = (process.record, &process.clock);
        let id: SessionId = process.start_desk.next_stage();
        let captures = limits::store(limits, record, SessionClock::new(record, clock.wall_zero()))?;
        let name = MaxLen::new(NAME.to_owned()).expect("the name is short");
        let first = Session::new(common.clone(), (id, name), Tapes::new(captures, record), record, None);
        first.ensure_colour(&[]);
        let process = Process::new(common, record, first);
        memory::keep(&process.focused());
        Ok(Self { process, caller: Connection::LOCAL, project: None })
    }

    /// The same session as the window that shows it calls it.
    fn of_page(&self) -> Self {
        Self { caller: Connection::LOCAL, ..self.clone() }
    }

    /// Keeps the start page of this PC in `keeper` (SCR-13).
    pub fn use_start_keeper(&self, keeper: Arc<dyn StartKeeper>) {
        self.process.start_desk.use_keeper(keeper);
    }

    /// The start page that was last asked to be tried out.
    #[must_use]
    pub fn start_tried(&self) -> Option<Tried> {
        self.process.start_desk.tried()
    }

    /// Plays the script `text` as a start page until the answer drops; `wake` is called when its [StartStage::state] changed.
    pub fn play_start_page(&self, text: String, wake: impl Fn() + Send + Sync + 'static) -> StartStage {
        let (here, gone) = oneshot::channel::<()>();
        let shared = Arc::new(Shared {
            process: self.process.clone(),
            text,
            state: Mutex::new(StageState::Checks),
            pass: AtomicU32::new(0),
            drawn: AtomicI64::new(self.process.clock.now().raw()),
            is_held: AtomicBool::new(false),
            is_paused: AtomicBool::new(false),
            wake: Box::new(wake),
        });
        let play = {
            let shared = shared.clone();
            async move {
                let gone = async {
                    // nothing is ever sent: it is ready once the stage dropped
                    let _dropped = gone.await;
                    None
                };
                let stopped = futures_lite::future::or(gone, async { Some(shared.play().await) }).await;
                if let Some(stop) = stopped {
                    shared.set(StageState::Stopped(stop));
                }
            }
        };
        if let Err(error) = self.process.tasks.spawn(PLAY_TASK, Box::pin(play)) {
            let message = format!("the start page did not start: {error}");
            shared.set(StageState::Stopped(StageStop { at: None, message }));
        }
        StartStage { shared, _here: here }
    }
}

//! The stage of the start page: a script plays there without a click, on a session of its own that is never saved
//! (SCR-13).
//!
//! The session is that of an app of its own: its actors, its tapes in RAM, its tiles, no folder, no hub and no other
//! project. Of the commands only a closed list passes ([bounds]), each call held to it as it is made. The script has a share
//! of the processor ([Pace]), which its analyses' work counts towards too.
//!
//! A pass takes [PASS]; then the session closes and the script starts anew on another, so a page left open for days holds
//! no more than one pass made.

mod bounds;
mod desk;

pub use bounds::{COMMANDS_MAX, STAGE_TILES_MAX, STAGE_TRACKS_MAX};
pub use desk::StageDesk;

use crate::host::DemoHost;
use crate::tried::DemoTime;
use bounds::{Bounded, Bounds};
use core::convert::Infallible;
use core::pin::Pin;
use core::task::{Context, Poll};
use futures_channel::oneshot;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use sw_actors::{Actors, Connection, Settings, Trust};
use sw_api_types::{SessionSpan, SessionTime};
use sw_layout_commands::LayoutSession as _;
use sw_recording::RecordHost;
use sw_script::pace::Turn;
use sw_script::{Allowance, Api, AtEnd, Limits as RunLimits, NewRun, Pace, RunOf, Share, Started, Table, check};
use sw_script_api::{ScriptId, ScriptRevision, ScriptRunId, ScriptRunOn, ScriptRunStateOwned, ScriptUse, TextPlace};
use sw_script_track::checked_page;
use sw_scripts::NO_LANGUAGE;
use sw_session_host::host::{Clock, Tasks};
use sw_session_host::lock::locked;
use wire_weaver::by_path::ByPath;
use wire_weaver::call::{BoxFuture, Error};
use ww_si::Nanos;

/// How long one pass takes.
pub const PASS: SessionSpan = SessionSpan::new(300_000_000_000);
/// How often a pass is looked at.
const TICK: SessionSpan = SessionSpan::new(1_000_000_000);
/// How long after the page was last drawn its script is held.
const UNSEEN_MAX: SessionSpan = SessionSpan::new(3_000_000_000);

/// Most bytes the script and its analyses put into the session, and the session holds.
pub const STAGE_DATA_MAX: u64 = 64_000_000;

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
pub enum StageState<H: DemoHost> {
    /// The text is checked; nothing plays yet.
    Checks,
    /// The script plays, or it ended by itself and its picture stays until the pass ends.
    Plays(StageShown<H>),
    /// It stopped, and does not start again by itself.
    Stopped(StageStop),
}

/// The session a pass plays on, for the window that draws it.
pub struct StageShown<H: DemoHost> {
    /// Which pass it is, from 1: each has another session.
    pub pass: u32,
    /// The commands of its session.
    pub commands: H::Commands,
    /// Its tiles.
    pub desk: Arc<StageDesk<H>>,
}

impl<H: DemoHost> Clone for StageState<H> {
    fn clone(&self) -> Self {
        match self {
            Self::Checks => Self::Checks,
            Self::Plays(shown) => Self::Plays(shown.clone()),
            Self::Stopped(stop) => Self::Stopped(stop.clone()),
        }
    }
}

impl<H: DemoHost> Clone for StageShown<H> {
    fn clone(&self) -> Self {
        Self {
            pass: self.pass,
            commands: self.commands.clone(),
            desk: Arc::clone(&self.desk),
        }
    }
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
pub struct StartStage<H: DemoHost> {
    shared: Arc<Shared<H>>,
    /// Dropped with the stage, which the task hears.
    _here: oneshot::Sender<()>,
}

struct Shared<H: DemoHost> {
    process: Arc<H>,
    text: String,
    state: Mutex<StageState<H>>,
    pass: AtomicU32,
    /// When the page was last drawn.
    drawn: AtomicI64,
    is_held: AtomicBool,
    /// The person paused it.
    is_paused: AtomicBool,
    /// Tells the window that there is something new to draw.
    wake: Box<dyn Fn() + Send + Sync>,
}

impl<H: DemoHost> StartStage<H> {
    /// What it does now.
    #[must_use]
    pub fn state(&self) -> StageState<H> {
        locked(&self.shared.state).clone()
    }

    /// The page is on screen. The window says so with each frame it draws, at least once a second while the page plays; without it
    /// the script is held, so a page nobody sees costs nothing.
    pub fn drawn(&self) {
        let shared = &self.shared;
        shared.drawn.store(RecordHost::clock(&*shared.process).now().raw(), Ordering::Release);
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

impl<H: DemoHost> Drop for StartStage<H> {
    fn drop(&mut self) {
        // the task ends the session; what is shown of it goes at once
        *locked(&self.shared.state) = StageState::Checks;
    }
}

impl<H: DemoHost> Shared<H> {
    fn set(&self, state: StageState<H>) {
        *locked(&self.state) = state;
        (self.wake)();
    }

    /// Holds the script, or lets it go on.
    fn hold(&self, is_held: bool) {
        self.is_held.store(is_held, Ordering::Release);
        let shown = match &*locked(&self.state) {
            StageState::Plays(shown) => shown.desk.process(),
            StageState::Checks | StageState::Stopped(_) => None,
        };
        let Some(process) = shown else { return };
        let runs = &process.scripting().runs;
        for run in runs.list(process.session_id_of(Connection::LOCAL)).iter().filter(|run| run.ended.is_none()) {
            // one that ended since is not there any more
            let _ = runs.pause(run.run, is_held);
        }
    }

    /// Whether nobody watches it play: it is off the screen, or paused.
    fn rests(&self, now: SessionTime) -> bool {
        self.is_paused.load(Ordering::Acquire) || now.raw().saturating_sub(self.drawn.load(Ordering::Acquire)) > UNSEEN_MAX.get()
    }

    /// Checks the text on the first scene; that scene with what each pass starts.
    async fn ready(&self) -> Result<(Scene<H>, Starts), StageStop> {
        let of = |error: Error| StageStop::of(&error);
        let language = self.process.scripting().language().ok_or_else(|| of(Error::unavailable(NO_LANGUAGE)))?;
        let scene = Scene::open(&*self.process).map_err(of)?;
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
                commands: scene.process.commands(Connection::LOCAL),
                desk: scene.desk.clone(),
            }));
            self.passed(&scene, run).await?;
            scene = Scene::open(&*self.process).map_err(of)?;
        }
    }

    /// Waits for the end of the pass in which `run` plays on `scene`.
    async fn passed(&self, scene: &Scene<H>, run: ScriptRunId) -> Result<(), StageStop> {
        let (clock, runs) = (RecordHost::clock(&*self.process), &scene.process.scripting().runs);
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
pub struct Scene<H: DemoHost> {
    /// The app it is the only session of.
    pub process: Arc<H>,
    desk: Arc<StageDesk<H>>,
    bounds: Arc<Bounds<H>>,
    pace: Arc<Pace>,
}

impl<H: DemoHost> Drop for Scene<H> {
    fn drop(&mut self) {
        // the script first, while it is still somebody: a quit waits for its end
        self.process.quit();
        RecordHost::actors(&*self.process).leave(SCRIPT);
    }
}

impl<H: DemoHost> Scene<H> {
    /// A new session for a script that runs without a click.
    ///
    /// # Errors
    ///
    /// When the session does not open.
    pub fn open(process: &H) -> Result<Self, Error> {
        let not_open = |why: String| Error::unavailable(format!("the start page's session did not open: {why}"));
        let clock = RecordHost::clock(process).clone();
        let now = clock.now();
        let pace = Arc::new(Pace::new(ALLOWED));
        let tasks = Arc::new(Metered {
            rest: RecordHost::tasks(process).clone(),
            meter: Meter { pace: pace.clone(), clock: clock.clone() },
        });
        let actors = Actors::new(NAME, Settings::default(), now).map_err(|error| not_open(error.to_string()))?;
        let stage = process.stage(Arc::new(actors), tasks, NAME).map_err(not_open)?;
        let desk = StageDesk::new(&stage);
        // from here on a failure closes the session as it drops
        let scene = Self {
            bounds: Arc::new(Bounds::new(&stage, desk.clone())),
            process: stage,
            desk,
            pace,
        };
        locked(scene.process.layout()).set_kinds(sw_script::unasked::WIDGETS.iter().map(|kind| (*kind).to_owned()));
        locked(scene.process.tiling()).tiler = Some(scene.desk.clone());
        scene.desk.follow();
        let script = RecordHost::actors(&*scene.process)
            .join_script(SCRIPT, Connection::LOCAL, (NAME, Trust::Every), now)
            .map_err(|error| not_open(error.to_string()))?;
        // the view of its own stage is the script's to move, also after the person scrolled in it
        let session = scene.process.shown_on(Connection::LOCAL, None);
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
    pub fn api(&self) -> Api {
        Api::new(Arc::new(self.bounded()), self.process.caller_on(SCRIPT))
    }

    /// The commands by path, each call held to the closed list and the limits.
    pub fn bounded(&self) -> Bounded<Arc<dyn ByPath>, H> {
        Bounded { root: self.process.by_path(SCRIPT), bounds: self.bounds.clone() }
    }

    /// Starts the script `text` on it, among the runs of this session alone: it takes none of the places of the person's.
    fn start(&self, (text, language, table): Starts) -> Result<ScriptRunId, Error> {
        let process = &self.process;
        let actor = RecordHost::actors(&**process).me(SCRIPT).map_err(|error| Error::denied(error.to_string()))?.id;
        let new = NewRun {
            of: RunOf {
                session: process.session_id_of(SCRIPT),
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
            time: Arc::new(DemoTime(RecordHost::clock(&**process).clone())),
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
        let Started(run) = process.scripting().runs.start(new).map_err(|error| Error::unavailable(error.to_string()))?;
        Ok(run)
    }
}

/// Adds the time of a piece of work to a pace.
#[derive(Clone)]
pub struct Meter {
    /// The pace.
    pub pace: Arc<Pace>,
    /// What tells the time the work took.
    pub clock: Arc<dyn Clock>,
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
pub struct Metered {
    /// What runs the work.
    pub rest: Arc<dyn Tasks>,
    /// What measures it.
    pub meter: Meter,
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

impl<H: DemoHost> StartStage<H> {
    /// Plays the script `text` as a start page on a stage of `process` until the answer drops; `wake` is called when its [Self::state]
    /// changed.
    pub fn play(process: &Arc<H>, text: String, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (here, gone) = oneshot::channel::<()>();
        let shared = Arc::new(Shared {
            process: Arc::clone(process),
            text,
            state: Mutex::new(StageState::Checks),
            pass: AtomicU32::new(0),
            drawn: AtomicI64::new(RecordHost::clock(&**process).now().raw()),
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
        if let Err(error) = RecordHost::tasks(&**process).spawn(PLAY_TASK, Box::pin(play)) {
            let message = format!("the start page did not start: {error}");
            shared.set(StageState::Stopped(StageStop { at: None, message }));
        }
        Self { shared, _here: here }
    }
}

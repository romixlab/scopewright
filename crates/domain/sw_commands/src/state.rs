//! The state of one session (PLAT-8): an open project, its tapes and their runs, its view and presence, its jobs, and
//! what changed in it.

pub(crate) mod standing;

use crate::limits::Limits;
use crate::marks;
use crate::project::Project;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once, OnceLock};
use sw_actors::Actors;
use sw_api_types::{ActViewOwned, ActorId, ActorKind, SessionId, SessionTime, TrackRef};
use sw_capture::Captures;
use sw_describe::Describers;
use sw_jobs::scripted::NoScript;
use sw_jobs::{Host, Work};
use sw_session::{Doer, TapeError, Tapes, View};
use sw_session_api::{ChangeKind, PROJECT_PATH_MAX, ProjectPathOwned, SESSION_NAME_MAX, SessionInfoOwned};
use sw_session_host::feed::Feed;
use sw_session_host::latest::Watchers;
use sw_session_host::lock::locked;
use sw_session_host::nudge::Nudge;
use sw_session_host::{Clock, Tasks};
use sw_settings::{AnalysisSettings, Bytes};
use sw_track_reads::TrackHost;
use sw_view_api::PresenceOwned;
use ww_api::prelude::MaxLen;
use ww_si::units::Entry;
use ww_si::{Index, Nanos};

/// Most callers that follow the presence at once; one more replaces the oldest.
pub const PRESENCE_WATCHERS_MAX: usize = 16;

/// The name of a session that has no project yet.
pub const UNTITLED: &str = "untitled";

/// What stays in the process for as long as a session holds it, and goes as the last one lets go of it.
pub(crate) type Stays = dyn core::any::Any + Send + Sync;

/// What the process counts across its sessions.
#[derive(Default)]
pub(crate) struct Counts {
    /// Acts that could not be written because the tapes were full.
    pub(crate) unrecorded: AtomicU64,
    /// How many times the tapes the window shows moved: to another store, or to another session as the focus moved.
    pub(crate) shown: AtomicU64,
}

/// What a session shares with its process.
#[derive(Clone)]
pub(crate) struct Common {
    pub(crate) actors: Arc<Actors>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) tasks: Arc<dyn Tasks>,
    pub(crate) counts: Arc<Counts>,
    /// How much a session keeps in RAM, and when it moves to disk; the settings may change them while it runs.
    pub(crate) limits: Arc<Mutex<Limits>>,
    /// How the items of each type the app knows are told as text (AI-20).
    pub(crate) describers: Arc<Describers>,
    /// What a save keeps of the analyses' results (TL-230); the settings may change it while it runs.
    pub(crate) analysis: Arc<Mutex<AnalysisSettings>>,
    /// The app's settings, with a project's on top in its own session (DATA-11).
    pub(crate) settings: Arc<Mutex<sw_session_host::ProjectSettings>>,
    /// Finds the API snapshots a rate's filter needs (TL-17), once the app gave it.
    pub(crate) snapshots: Arc<Mutex<Option<&'static ww_snapshots::Resolver>>>,
    /// The scripts of the sessions, what runs them, and their runs (SCR-1).
    pub(crate) scripts: Arc<sw_scripts::Scripting>,
    /// The modules in use, the programs of this PC among them (FILE-15, DEC-7).
    pub(crate) export_modules: Arc<sw_export_programs::ExportModules>,
    /// What tells the space left on the disk of a project (REC-1).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) free_space: Arc<crate::disk::FreeSpace>,
}

impl Common {
    /// What the sessions of a process over `actors`, on `clock`, with `tasks` and within `limits` share.
    pub(crate) fn new(actors: Arc<Actors>, clock: Arc<dyn Clock>, tasks: Arc<dyn Tasks>, limits: Limits) -> Self {
        Self {
            actors,
            clock,
            tasks,
            counts: Arc::default(),
            limits: Arc::new(Mutex::new(limits)),
            describers: Arc::new(sw_describers::describers()),
            analysis: Arc::default(),
            settings: Arc::default(),
            snapshots: Arc::default(),
            scripts: Arc::default(),
            export_modules: sw_export_programs::ExportModules::new(),
            #[cfg(not(target_arch = "wasm32"))]
            free_space: Arc::default(),
        }
    }
}

/// The record of session `id` of the process with `record`: session 1 has the process's, each later one its first
/// bytes mixed with its id. It numbers the runs of the session's tapes, names its scratch folders and its feed.
pub(crate) fn record_of(record: [u8; 16], id: SessionId) -> [u8; 16] {
    let mut first = [0; 4];
    first.copy_from_slice(&record[..4]);
    let mixed = u32::from_le_bytes(first) ^ id.0.wrapping_sub(1);
    let mut own = record;
    own[..4].copy_from_slice(&mixed.to_le_bytes());
    own
}

/// One session of the process.
pub struct Session {
    pub(crate) id: SessionId,
    pub(crate) actors: Arc<Actors>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) tasks: Arc<dyn Tasks>,
    counts: Arc<Counts>,
    /// How much the session keeps in RAM, and when it moves to disk ([crate::memory]).
    pub(crate) limits: Arc<Mutex<Limits>>,
    /// How the items of each type the app knows are told as text (AI-20).
    pub(crate) describers: Arc<Describers>,
    /// What a save keeps of the analyses' results (TL-230).
    pub(crate) analysis: Arc<Mutex<AnalysisSettings>>,
    pub(crate) settings: Arc<Mutex<sw_session_host::ProjectSettings>>,
    /// Finds the API snapshots a rate's filter needs (TL-17), once the app gave it.
    pub(crate) snapshots: Arc<Mutex<Option<&'static ww_snapshots::Resolver>>>,
    /// The scripts of the process's sessions and what runs them: an analysis may be one (SCR-4).
    scripts: Arc<sw_scripts::Scripting>,
    /// The modules in use: an analysis may be a program of them (DEC-7).
    export_modules: Arc<sw_export_programs::ExportModules>,
    /// What its decoder scripts came to when they were compiled last (DEC-6).
    pub(crate) decoders: sw_library::Details,
    /// The questions over its project being answered (AI-36).
    pub(crate) questions: sw_session_host::at_once::AtOnce,
    /// The long looks into the poses of its robots that run.
    pub(crate) pose_searches: PoseSearches,
    /// The tables of its project that callers fill (DATA-4).
    pub(crate) filled: sw_data_commands::Filled,
    /// What is known of the entries of its project (DATA-1).
    pub(crate) entries: sw_entries::Entries,
    /// The files put into the project and read from it, part by part.
    pub(crate) moving: sw_data::files::Moving,
    /// The copies of its project's files that other programs read, until it closes.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) outside: sw_data::outside::Copies,
    /// Wakes the session's keeper ([crate::memory]).
    pub(crate) nudge: Arc<Nudge>,
    /// Whether a spill or a save of it runs, one of each at a time ([crate::spilling]).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) moves: crate::moves::Moves,
    /// The sound cards' takes of the recording running (DEV-19).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) takes: sw_recording::sound_take::Takes,
    /// The space left on the disk of its data (REC-1).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) disk: crate::disk::Disk,
    /// The next so many opens of its project in place fail, for a test of what follows then ([crate::joining]).
    #[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
    pub(crate) opens_fail: std::sync::atomic::AtomicU32,
    /// Whether the store closes as soon as files are deleted from it, for a test of what fails then ([crate::freeing]).
    #[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
    pub(crate) closes_after_freeing: AtomicBool,
    /// The room that its disk lacked as it last refused what ended runs hold in RAM ([crate::finishing]).
    pub(crate) missing: Mutex<Option<sw_settings::Bytes>>,
    /// The record of the session: see [record_of].
    pub(crate) record: [u8; 16],
    /// The name `session.new` gave it, shown while its project is untitled.
    name: Mutex<MaxLen<String, SESSION_NAME_MAX>>,
    /// Which project it has open ([crate::state::standing]).
    pub(crate) standing: crate::state::standing::Standing,
    /// Who made its project with a command in this run: see [`Self::is_own_of`].
    maker: Mutex<Option<sw_actors::Arrival>>,
    /// The person gave it a name ([Self::rename_to]), which then also names its file once saved.
    named: AtomicBool,
    pub(crate) tapes: Mutex<Tapes>,
    /// The demo's pretend dongle, while this session is the demo (PLAT-10).
    pub(crate) demo: Mutex<Option<Arc<Stays>>>,
    /// The session shows the demo project (PLAT-60), until that one closes.
    pub(crate) is_demo: AtomicBool,
    /// Where the tour of the demo begins on the timeline, for a demo that came with one (SCR-13).
    pub(crate) tour_from: OnceLock<SessionTime>,
    /// Whether a recording runs on the tapes, read without their lock.
    recording: Arc<AtomicBool>,
    /// The name of the file a browser page writes the project back to, once the page has one ([crate::page_files]).
    pub(crate) page_file: Mutex<Option<MaxLen<String, PROJECT_PATH_MAX>>>,
    /// Whether a save to the page's files runs, one at a time.
    pub(crate) page_saving: AtomicBool,
    /// Where the project lies on disk; none for a session in memory.
    pub(crate) project: Mutex<Option<Project>>,
    /// How many times the tapes moved to another store: an open, a save under a new name, a close.
    pub(crate) stores: AtomicU64,
    /// The session ended with its process: its runs and its store closed ([crate::quitting]).
    pub(crate) left: AtomicBool,
    /// Runs the session's end with its process, so a second quit waits for the first.
    pub(crate) ended: Once,
    pub(crate) view: Mutex<View>,
    /// The callers that follow the presence of actors in the view.
    pub(crate) presence: Mutex<Watchers<PresenceOwned, PRESENCE_WATCHERS_MAX>>,
    /// What changed, for `session.history.changes`.
    pub(crate) feed: Feed,
    /// The long commands running in the background, those that ended last, and the results of its analyses.
    pub(crate) work: Work,
    /// Whether the person gave its project a colour, over the default one.
    pub(crate) coloured: AtomicBool,
    /// The session is a comparison of other projects (PLAT-32).
    pub(crate) compares: AtomicBool,
    /// A comparison attaches the session's project (PLAT-32).
    pub(crate) compared: AtomicBool,
    /// Its project is being opened: the empty session it takes the place of is still there ([crate::opening]).
    pub(crate) opening: AtomicBool,
    /// What its keeper last found of its store.
    pub(crate) fill: crate::keep_told::Fill,
    /// The live values of its open panels, once one asked ([crate::live]).
    pub(crate) live: Mutex<Option<sw_live::Live>>,
}

/// The view a session starts with: the person at this PC and the sounds that `tapes` chose.
fn first_view(actors: &Actors, tapes: &Tapes) -> View {
    let mut view = View::default();
    if let Ok(person) = actors.me(sw_actors::Connection::LOCAL) {
        view.set_person(person.id);
    }
    view.set_sounds(tapes.sounds_chosen());
    view
}

/// How many long looks into the poses of a session's robots run at once, by their kind.
#[derive(Default)]
pub(crate) struct PoseSearches {
    /// Searches of the worst difference to a ghost.
    pub(crate) worst: sw_session_host::at_once::AtOnce,
    /// Paths of a point.
    pub(crate) traces: sw_session_host::at_once::AtOnce,
}

impl Session {
    /// Session `id` named `name`, with `tapes` numbered by `record`, its project on disk in `project`.
    pub(crate) fn new(
        common: Common,
        (id, name): (SessionId, MaxLen<String, SESSION_NAME_MAX>),
        tapes: Tapes,
        record: [u8; 16],
        project: Option<Project>,
    ) -> Self {
        let Common {
            actors,
            clock,
            tasks,
            counts,
            limits,
            describers,
            analysis,
            settings,
            snapshots,
            scripts,
            export_modules,
            #[cfg(not(target_arch = "wasm32"))]
            free_space,
        } = common;
        Self {
            view: Mutex::new(first_view(&actors, &tapes)),
            id,
            feed: Feed::new(id, clock.clone(), record),
            actors,
            clock,
            tasks,
            counts,
            limits,
            describers,
            analysis,
            settings,
            snapshots,
            scripts,
            export_modules,
            decoders: sw_library::Details::default(),
            questions: sw_session_host::at_once::AtOnce::default(),
            pose_searches: PoseSearches::default(),
            filled: sw_data_commands::Filled::default(),
            entries: sw_entries::Entries::default(),
            moving: sw_data::files::Moving::default(),
            #[cfg(not(target_arch = "wasm32"))]
            outside: sw_data::outside::Copies::default(),
            nudge: Arc::default(),
            #[cfg(not(target_arch = "wasm32"))]
            moves: crate::moves::Moves::default(),
            #[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
            closes_after_freeing: AtomicBool::new(false),
            #[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
            opens_fail: std::sync::atomic::AtomicU32::new(0),
            missing: Mutex::default(),
            #[cfg(not(target_arch = "wasm32"))]
            takes: sw_recording::sound_take::Takes::default(),
            #[cfg(not(target_arch = "wasm32"))]
            disk: crate::disk::Disk::new(free_space),
            record,
            name: Mutex::new(name),
            standing: crate::state::standing::Standing::default(),
            maker: Mutex::default(),
            named: AtomicBool::new(false),
            tapes: Mutex::new(tapes),
            demo: Mutex::default(),
            is_demo: AtomicBool::new(false),
            tour_from: OnceLock::new(),
            recording: Arc::default(),
            page_file: Mutex::default(),
            page_saving: AtomicBool::new(false),
            project: Mutex::new(project),
            stores: AtomicU64::new(0),
            left: AtomicBool::new(false),
            ended: Once::new(),
            presence: Mutex::default(),
            work: Work::default(),
            coloured: AtomicBool::new(false),
            compares: AtomicBool::new(false),
            compared: AtomicBool::new(false),
            opening: AtomicBool::new(false),
            fill: crate::keep_told::Fill::default(),
            live: Mutex::default(),
        }
    }

    pub(crate) fn tapes(&self) -> MutexGuard<'_, Tapes> {
        locked(&self.tapes)
    }

    pub(crate) fn view(&self) -> MutexGuard<'_, View> {
        locked(&self.view)
    }

    /// The flag that tells, without a lock, whether a recording runs.
    pub(crate) fn recording(&self) -> &Arc<AtomicBool> {
        &self.recording
    }

    /// Notes who made the project, new and empty; `None` once it is not that caller's own any more.
    pub(crate) fn set_maker(&self, maker: Option<sw_actors::Arrival>) {
        *locked(&self.maker) = maker;
    }

    /// Whether the project is the `caller`'s own: it made it in this run, and nobody else called a command there that
    /// does more than read. One that was opened is nobody's own, nor is the project at start or the one that takes a
    /// closed one's place.
    pub(crate) fn is_own_of(&self, caller: Option<sw_actors::Arrival>) -> bool {
        caller.is_some() && *locked(&self.maker) == caller
    }

    /// Gives the untitled session `name`, which its tab shows and its first save takes for the file.
    pub(crate) fn rename_to(&self, name: MaxLen<String, SESSION_NAME_MAX>) {
        *locked(&self.name) = name;
        self.named.store(true, Ordering::Release);
    }

    /// Names the session [UNTITLED] again, as no name was given: the untitled project that takes a
    /// closed one's place keeps no name of the one before, and none of its colour counts as given.
    pub(crate) fn forget_name(&self) {
        self.coloured.store(false, Ordering::Release);
        *locked(&self.name) = MaxLen::new(UNTITLED.to_owned()).expect("the name is short");
        self.named.store(false, Ordering::Release);
    }

    /// The name the person gave the session, if they did.
    pub(crate) fn given_name(&self) -> Option<String> {
        self.named.load(Ordering::Acquire).then(|| locked(&self.name).as_str().to_owned())
    }

    /// The session as `session.list` shows it, but for `in_front`: the process alone knows that ([`crate::working`]).
    pub(crate) fn info(&self) -> SessionInfoOwned {
        // One lock of `tapes`: two live in the same struct literal would deadlock on each other. The project's lock
        // comes first, as in a close.
        let (saved, unsaved, colour, zero) = {
            let project = locked(&self.project);
            let tapes = self.tapes();
            let unsaved = project.as_ref().map_or_else(|| tapes.unstored(), |project| project.unsaved(&tapes));
            let saved = project.as_ref().and_then(|project| project.saved().cloned());
            let unsaved = unsaved || self.has_typed();
            (saved, unsaved, tapes.colour(), tapes.captures().session().wall_zero())
        };
        SessionInfoOwned {
            id: self.id,
            name: saved.as_ref().map_or_else(|| locked(&self.name).clone(), |saved| saved.name.clone()),
            path: saved.map(|saved| saved.path).or_else(|| locked(&self.page_file).clone()).map(ProjectPathOwned),
            unsaved,
            read_only: self.read_only(),
            compares: self.compares(),
            colour,
            zero: Nanos::new(zero.0),
            in_front: false,
        }
    }

    /// Whether the person typed into a script of it and did not save that.
    pub(crate) fn has_typed(&self) -> bool {
        self.scripts.drafts.has_unsaved(self.id)
    }

    /// This session's own colour, an index into the host's palette; `None` for one not coloured yet (PLAT-8).
    pub(crate) fn colour(&self) -> Option<Index<Entry, u8>> {
        self.tapes().colour()
    }

    /// Gives this session a colour from the host's palette among those `used` holds the fewest, unless it already
    /// has one or follows another process's file (PLAT-8).
    pub(crate) fn ensure_colour(&self, used: &[Index<Entry, u8>]) {
        if self.read_only() || self.colour().is_some() {
            return;
        }
        let colour = crate::default_colour::default_colour(used);
        if let Err(error) = self.change_tapes(|tapes| tapes.set_colour(colour)) {
            self.unrecorded(&error);
        }
    }

    /// Whether the session is a comparison of other projects (PLAT-32).
    pub(crate) fn compares(&self) -> bool {
        self.compares.load(Ordering::Acquire)
    }

    /// Whether the session follows a project another process writes, refusing every change.
    pub(crate) fn read_only(&self) -> bool {
        locked(&self.project).as_ref().is_some_and(Project::read_only)
    }

    /// Whether the session holds nothing to keep: an untitled project without tapes, comments, markers and entries, which the
    /// person gave no name and no colour, and no comparison.
    pub(crate) fn pristine(&self) -> bool {
        if self.named.load(Ordering::Acquire) || self.coloured.load(Ordering::Acquire) || self.compares() {
            return false;
        }
        let untitled = locked(&self.project).as_ref().is_none_or(Project::untitled_now);
        let tapes = self.tapes();
        untitled && !tapes.holds_something() && !tapes.unstored()
    }

    /// Runs `change` on the tapes, and notes what it changed of them.
    pub(crate) fn change_tapes<T>(&self, change: impl FnOnce(&mut Tapes) -> T) -> T {
        let (done, moved) = {
            let mut tapes = self.tapes();
            let done = change(&mut tapes);
            self.recording.store(tapes.recording().is_some(), Ordering::Release);
            (done, tapes.take_moved())
        };
        if moved.tapes {
            self.note(ChangeKind::Tapes);
        }
        if moved.recording {
            self.note(ChangeKind::Capture);
            self.work.jobs().look_again();
        }
        done
    }

    /// Takes whether a recording runs from `tapes`, changed without [Self::change_tapes].
    pub(crate) fn settled(&self, tapes: &Tapes) {
        self.recording.store(tapes.recording().is_some(), Ordering::Release);
    }

    /// Counts a move of the tapes to another store, made while `tapes` held them.
    pub(crate) fn swapped(&self, tapes: &Tapes) {
        self.settled(tapes);
        self.stores.fetch_add(1, Ordering::Release);
        self.counts.shown.fetch_add(1, Ordering::Release);
    }

    /// Lets go of `captures`, whose store the session's project lay in before [Self::swapped]: the jobs that still write
    /// to it are asked to stop, and it closes. So its file opens again at once, whoever still holds the store: a job on
    /// its way out, a frame being drawn.
    pub(crate) fn leave(&self, captures: &Captures) {
        sw_jobs::leave(self, captures);
        crate::project::close(captures);
    }

    /// Runs `change` on the view, and notes it when the view is another one then.
    pub(crate) fn change_view<T>(&self, change: impl FnOnce(&mut View) -> T) -> T {
        let (done, moved) = {
            let mut view = self.view();
            let before = view.get().clone();
            (change(&mut view), *view.get() != before)
        };
        if moved {
            self.note(ChangeKind::View);
        }
        done
    }

    /// Notes that `what` changed, for the callers that follow the session's changes.
    pub(crate) fn note(&self, what: ChangeKind) {
        self.feed.note(what);
        self.nudge.nudge();
    }

    /// Gives the presence in the view to every caller that follows it.
    pub(crate) fn publish_presence(&self) {
        let now = self.view().presence();
        locked(&self.presence).publish(&now);
    }

    /// The name the project keeps of `actor`; one gone before its act is written is named by its id.
    pub(crate) fn kept_name(&self, actor: ActorId) -> String {
        self.actors.kept_name(actor).unwrap_or_else(|| format!("actor {:016x}", actor.0))
    }

    /// Writes `act` on the Who track of the current run, opening a bench run outside a recording.
    pub(crate) fn record(&self, act: ActViewOwned) {
        let kind = self.actors.get(act.actor).map_or(ActorKind::Tool, |info| info.kind);
        let name = self.kept_name(act.actor);
        let doer = Doer { name: &name, kind };
        // A full set of tapes keeps the act off the track; the session shows the tape limit, not each act.
        match self.change_tapes(|tapes| tapes.record_act(&act, doer)) {
            Ok(lane) => {
                let track = TrackRef { run: lane.at.run, track: lane.track };
                self.note(ChangeKind::Items { track, range: act.span, added: ww_si::Count::new(1) });
            }
            Err(error) => self.unrecorded(&error),
        }
    }

    pub(crate) fn unrecorded(&self, error: &TapeError) {
        self.counts.unrecorded.fetch_add(1, Ordering::Relaxed);
        marks::unrecorded(error);
    }
}

impl TrackHost for Session {
    fn tapes(&self) -> MutexGuard<'_, Tapes> {
        Self::tapes(self)
    }

    fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    fn tasks(&self) -> &Arc<dyn Tasks> {
        &self.tasks
    }

    fn describers(&self) -> &Describers {
        &self.describers
    }
}

impl sw_attach::SessionHost for Session {
    fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    fn tasks(&self) -> &Arc<dyn Tasks> {
        &self.tasks
    }

    fn describers(&self) -> &Arc<Describers> {
        &self.describers
    }

    fn has_left(&self) -> bool {
        self.left.load(Ordering::Acquire)
    }
}

impl sw_data_jobs::JobSession for Session {
    fn work(&self) -> &Work {
        &self.work
    }

    fn tasks(&self) -> &Arc<dyn Tasks> {
        &self.tasks
    }

    fn note(&self, what: ChangeKind) {
        Self::note(self, what);
    }
}

impl Host for Session {
    fn work(&self) -> &Work {
        &self.work
    }

    fn tapes(&self) -> MutexGuard<'_, Tapes> {
        Self::tapes(self)
    }

    fn store(&self) -> u64 {
        self.stores.load(Ordering::Acquire)
    }

    fn spawn(&self, name: &str, work: wire_weaver::call::BoxFuture<'static, ()>) -> std::io::Result<()> {
        self.tasks.spawn_computing(name, work)
    }

    fn note(&self, what: ChangeKind) {
        Self::note(self, what);
    }

    fn analysis(&self) -> AnalysisSettings {
        let own = locked(&self.settings).own(self.id, "analysis");
        own.map_or_else(|| *locked(&self.analysis), |settings| settings.analysis)
    }

    fn memory_max(&self) -> Bytes {
        locked(&self.limits).memory_max
    }

    fn added_max(&self) -> Bytes {
        locked(&self.limits).added_max
    }

    fn is_counted(&self, actor: ActorId) -> bool {
        self.actors.get(actor).is_none_or(|actor| actor.kind != sw_api_types::ActorKind::Person)
    }

    fn snapshots(&self) -> Option<&'static ww_snapshots::Resolver> {
        *locked(&self.snapshots)
    }

    fn script(&self, script: sw_script_api::ScriptId) -> Result<sw_jobs::scripted::Source, NoScript> {
        let language = self.scripts.language().ok_or(NoScript::NoLanguage(sw_scripts::NO_LANGUAGE))?;
        let found = self.scripts.script(self.id, script).ok_or(NoScript::Unknown)?;
        // a decoder or a program has no `analyse`
        let is_analysis = found.info.used_as == sw_script_api::ScriptUse::Analysis;
        is_analysis.then_some(()).ok_or(NoScript::Unknown)?;
        (!found.info.is_old).then_some(()).ok_or(NoScript::Old)?;
        Ok(sw_jobs::scripted::Source {
            name: found.info.name.as_str().to_owned(),
            text: found.text.into_inner(),
            revision: found.info.revision,
            waits: found.info.waits,
            language,
        })
    }

    fn programs(&self) -> Vec<sw_jobs::program::ProgramSource> {
        sw_pipelines::sources(self.export_modules.programs().in_use())
    }

    fn pause(&self, long: Nanos<i64>) -> wire_weaver::call::BoxFuture<'static, ()> {
        let until = self.clock.now().raw().saturating_add(long.get());
        self.clock.sleep_until(sw_api_types::SessionTime::new(Nanos::new(until)))
    }

    fn job_ended(session: &Arc<Self>, actor: ActorId) {
        sw_jobs::fill(session, actor);
    }
}

/// Tells the callers that follow the session that its tapes, capture state, storage and data are others now.
pub(crate) fn moved(session: &Session) {
    session.note(ChangeKind::Tapes);
    session.note(ChangeKind::Capture);
    session.note(ChangeKind::Storage);
    session.note(ChangeKind::Data);
}

#[cfg(test)]
mod tests {
    use super::record_of;
    use sw_api_types::SessionId;

    #[test]
    fn the_first_session_has_the_process_record_and_each_later_one_its_own() {
        let record = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        assert_eq!(record_of(record, SessionId(1)), record);
        let second = record_of(record, SessionId(2));
        assert_ne!(second[..4], record[..4], "the feed's wire differs");
        assert_eq!(second[4..], record[4..]);
        assert_ne!(record_of(record, SessionId(3)), second);
    }
}

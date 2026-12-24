//! The programs found, what the person allowed of them, and the start of one for an export.

use super::places::{Places, make_private, read_list, write_list};
use super::{ExportModules, told};
use crate::Commands;
use crate::lock::locked;
use core::time::Duration;
use eventfull_export_client::ExportProgram;
use eventfull_module_host::{
    AllowList, Ended, Found, Grant, Grants, KeptList, ModuleFile, PersonsAct, Place, Relay, Standing, StartError, Starter, clear_work,
    find, path_text,
};
use futures_lite::future::{block_on, or};
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use sw_export::api::ExportModuleDyn;
use sw_export::{ExportError, Installed, Program, StartFailed, Starts, Stopping};
use sw_session_api::ChangeKind;
use tokio::runtime::{Builder, Handle, Runtime};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use wire_weaver::call::BoxFuture;
use ww_si::{Bytes, Millis, Secs};

/// The name of the work that looks for programs or changes the list.
const TASK: &str = "sw-export-programs";
/// The programs that may run at once, each for one export or preview.
const RUNNING_MAX: usize = 8;
/// The memory a program gets without asking.
const MEMORY_DEFAULT: Bytes<u64> = Bytes::new(1 << 30);
/// The most memory a program gets.
const MEMORY_MAX: Bytes<u64> = Bytes::new(8 << 30);
/// Time between two looks at whether an export is to stop.
const STOP_EVERY: Millis<u64> = Millis::new(50);
/// The changes of the person that may wait for a look to end.
const CHANGES_MAX: usize = 64;
/// The threads that serve the links to the programs.
const THREADS: usize = 2;

/// The programs found and what the person allowed, as the Settings window shows them.
#[derive(Clone, Default)]
pub struct ExportPrograms {
    /// Each program found, those beside the app first.
    pub programs: Arc<[ExportProgramRow]>,
    /// What the person has to know of the list itself.
    pub notice: Option<String>,
    /// Whether a look for programs or a change runs: the programs may be others in a moment.
    pub is_looking: bool,
}

/// A program found in a module folder.
#[derive(Clone, Debug)]
pub struct ExportProgramRow {
    /// Its file name, as it can be shown.
    pub program: String,
    /// Its whole path, as it can be shown.
    pub path: String,
    /// Whose folder it is in.
    pub place: Place,
    /// What its files say and how it stands with the person, or why its files do not read.
    pub module: Result<(ModuleFile, Standing), String>,
    /// Why it cannot be used, whatever the person allows.
    pub refusal: Option<String>,
}

/// What is kept of the programs of this PC.
#[derive(Default)]
pub(super) struct Kept {
    /// Where and how programs start, once the app said so.
    host: OnceLock<Arc<Host>>,
    /// The programs last found.
    found: Mutex<Arc<[One]>>,
    /// What the window shows of them.
    shown: Mutex<ExportPrograms>,
    /// Whether a look or a change runs. One at a time: each reads every program whole.
    busy: AtomicBool,
    /// What the person changed while a look ran, done by who has the turn. A look an agent asks for delays a change and
    /// never loses it.
    waiting: Mutex<VecDeque<Change>>,
    /// How long a program may take to answer a call; the settings' own until the app gives them.
    answer_max: Mutex<Option<Secs<u32>>>,
}

impl Kept {
    /// Lets `change` wait for the turn; `false` where too many do.
    fn wait(&self, change: Change) -> bool {
        let mut waiting = locked(&self.waiting);
        let has_room = waiting.len() < CHANGES_MAX;
        if has_room {
            waiting.push_back(change);
        }
        has_room
    }
}

/// A change of what the person allowed.
type Change = Box<dyn FnOnce(&mut AllowList) -> Result<(), String> + Send>;

/// A program found, without what the person allowed.
struct One {
    program: String,
    path: String,
    place: Place,
    file: Result<ModuleFile, String>,
}

impl From<Found> for One {
    fn from(found: Found) -> Self {
        Self {
            program: path_text(Path::new(found.program.file_name().unwrap_or(OsStr::new("")))),
            path: path_text(&found.program),
            place: found.place,
            file: found.module.map_err(|error| with_causes(&error)),
        }
    }
}

/// Starts programs, for exports of any session.
struct Host {
    places: Places,
    relay: Relay,
    /// What the answers of the programs are bound by; shared with [Kept] through the settings.
    answer_max: Mutex<Duration>,
    /// The runtime the links run on, made for the first program.
    runtime: Mutex<Option<Runtime>>,
    /// One permit for each program that runs.
    room: Arc<Semaphore>,
}

impl Host {
    fn handle(&self) -> io::Result<Handle> {
        let mut runtime = locked(&self.runtime);
        if runtime.is_none() {
            *runtime = Some(Builder::new_multi_thread().worker_threads(THREADS).thread_name(TASK).enable_all().build()?);
        }
        Ok(runtime.as_ref().expect("made above").handle().clone())
    }

    fn starter(&self) -> Starter {
        Starter {
            relay: self.relay.clone(),
            work: self.places.work(),
            memory_default: MEMORY_DEFAULT,
            memory_max: MEMORY_MAX,
            start_max: Starter::START_MAX,
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // dropped as usual a runtime waits for its threads, which a thread that serves calls must not
        if let Some(runtime) = locked(&self.runtime).take() {
            runtime.shutdown_background();
        }
    }
}

/// Starting failed because of `cause`.
fn failed(cause: impl core::error::Error + Send + Sync + 'static) -> StartFailed {
    StartFailed::Failed(Box::new(cause))
}

impl Starts for Host {
    fn start(&self, file: &ModuleFile, stopping: Stopping) -> Result<Arc<dyn Program>, StartFailed> {
        let room = Arc::clone(&self.room).try_acquire_owned();
        let room = room.map_err(|_full| failed(io::Error::other("too many export programs run already: wait for one to end")))?;
        // asked again, as the person may have taken it back since the format was chosen
        let list = read_list(&self.places).map_err(|why| failed(io::Error::other(why)))?.list;
        make_private(&self.places.work()).map_err(failed)?;
        let handle = self.handle().map_err(failed)?;
        let (tell, stopped) = watch::channel(false);
        handle.spawn(watch_for_stop(stopping, tell));
        let (starter, file, answer_max) = (self.starter(), file.clone(), *locked(&self.answer_max));
        let asked = stopped.clone();
        let work = async move {
            let stop = async {
                until_stopped(asked).await;
                Err(StartFailed::Stopped)
            };
            let start = async { ExportProgram::start(&list, &file, &starter).await.map_err(failed) };
            // dropped by the stop, the start ends what it began
            or(stop, start).await.map(|program| program.with_answer_max(answer_max))
        };
        let program = block_on(handle.spawn(work)).map_err(failed)??;
        Ok(Arc::new(Started { program, stopped, _room: room }))
    }
}

/// Tells `tell` once `stopping` says to stop, as long as anybody listens.
async fn watch_for_stop(stopping: Stopping, tell: watch::Sender<bool>) {
    while !tell.is_closed() {
        if stopping() {
            tell.send_replace(true);
            return;
        }
        tokio::time::sleep(Duration::from(STOP_EVERY)).await;
    }
}

/// Ready once `stopped` says so, or nobody can say it any more.
async fn until_stopped(mut stopped: watch::Receiver<bool>) {
    drop(stopped.wait_for(|is_asked| *is_asked).await);
}

/// A program that serves one export. Dropped, it is killed.
struct Started {
    program: ExportProgram,
    stopped: watch::Receiver<bool>,
    _room: OwnedSemaphorePermit,
}

impl Program for Started {
    fn module(&self) -> &dyn ExportModuleDyn {
        &self.program
    }

    fn stopped(&self) -> BoxFuture<'_, ()> {
        Box::pin(until_stopped(self.stopped.clone()))
    }

    fn said(&self) -> String {
        self.program.said()
    }
}

/// Why the program called `label` did not start.
pub(super) fn not_started(label: &str, cause: &(dyn core::error::Error + Send + Sync + 'static)) -> String {
    let said = match cause.downcast_ref::<StartError>() {
        Some(StartError::Ended(ended) | StartError::Connect { ended, .. }) => ended.said.as_str(),
        _ => "",
    };
    told(label, &format!("not started: {}", with_causes(cause)), said)
}

/// Why the program called `label` ended, where `error` is of a call to a program that did.
pub(super) fn ended(label: &str, error: &ExportError) -> Option<String> {
    let ExportError::Call(call) = error else { return None };
    let ended = call.cause()?.downcast_ref::<Ended>()?;
    Some(told(label, &ended.to_string(), &ended.said))
}

/// `error` with its causes, each after a colon.
fn with_causes(error: &(dyn core::error::Error + 'static)) -> String {
    let causes = core::iter::successors(Some(error), |error| error.source());
    causes.map(ToString::to_string).collect::<Vec<_>>().join(": ")
}

/// The one look or change that runs; the next may start once it is dropped.
struct Busy(Arc<ExportModules>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.programs.busy.store(false, Ordering::Release);
    }
}

impl ExportModules {
    /// Bounds each answer of a program by `answer_max`, from the next start on.
    pub(crate) fn use_answer_max(&self, answer_max: Secs<u32>) {
        *locked(&self.programs.answer_max) = Some(answer_max);
        if let Some(host) = self.programs.host.get() {
            *locked(&host.answer_max) = Duration::from_secs(answer_max.get().into());
        }
    }

    /// The right to look or to change, while nobody else does.
    fn begin(self: &Arc<Self>) -> Option<Busy> {
        let was_busy = self.programs.busy.swap(true, Ordering::AcqRel);
        (!was_busy).then(|| Busy(Arc::clone(self)))
    }

    /// Reads what lies in the module folders and what the person allowed. Whether that changed what is listed. It takes
    /// seconds. Without a host, or while another look runs, nothing is read.
    pub(crate) fn look(self: &Arc<Self>) -> bool {
        self.begin().is_some_and(|busy| {
            let is_changed = busy.look();
            busy.finish() || is_changed
        })
    }

    /// Takes what was `found` with the `list` as the modules in use and as what the window shows, `notice` before what
    /// the list itself says. Whether what is listed changed.
    fn take(&self, host: &Arc<Host>, list: Result<KeptList, String>, notice: Option<String>) -> bool {
        let found = Arc::clone(&locked(&self.programs.found));
        let (list, of_list) = match list {
            Ok(KeptList { list, void }) => (list, void_notice(void.iter().map(|entry| entry.module.as_str()))),
            Err(why) => (AllowList::default(), Some(why)),
        };
        let standing = |one: &One| -> Result<(ModuleFile, Standing), String> {
            let file = one.file.clone()?;
            let standing = list.standing(&file);
            Ok((file, standing))
        };
        let installed = found.iter().map(|one| Installed { program: one.program.clone(), module: standing(one) }).collect();
        let starts: Arc<dyn Starts> = Arc::clone(host) as _;
        let before = self.modules();
        let modules = before.with_programs(installed, &starts);
        let row = |(at, one): (usize, &One)| ExportProgramRow {
            program: one.program.clone(),
            path: one.path.clone(),
            place: one.place,
            module: standing(one),
            refusal: modules.refusal(at).map(str::to_owned),
        };
        let programs = found.iter().enumerate().map(row).collect();
        let notice = notice.or(of_list);
        *locked(&self.programs.shown) = ExportPrograms { programs, notice, is_looking: false };
        let is_changed = modules.list() != before.list();
        *locked(&self.in_use) = modules;
        is_changed
    }
}

/// What the person has to know of `void`, the modules whose entries allow nothing.
fn void_notice<'a>(void: impl Iterator<Item = &'a str>) -> Option<String> {
    let modules = void.collect::<Vec<_>>().join(", ");
    (!modules.is_empty()).then(|| format!("What you allowed of these programs no longer reads, allow them again: {modules}"))
}

impl Busy {
    /// [ExportModules::look], by the one who may.
    fn look(&self) -> bool {
        let Some(host) = self.0.programs.host.get() else {
            return false;
        };
        let found = find(&host.places.modules()).into_iter().map(One::from).collect();
        *locked(&self.0.programs.found) = found;
        self.0.take(host, read_list(&host.places), None)
    }

    /// Makes the changes that wait, then ends the turn. Whether what is listed changed.
    fn finish(self) -> bool {
        let modules = Arc::clone(&self.0);
        let mut is_changed = false;
        let mut turn = Some(self);
        while let Some(busy) = turn {
            loop {
                let next = locked(&modules.programs.waiting).pop_front();
                let Some(change) = next else { break };
                is_changed |= busy.change(change);
            }
            drop(busy);
            // one that came between the last look at them and the end of the turn has nobody else
            let is_left = !locked(&modules.programs.waiting).is_empty();
            turn = if is_left { modules.begin() } else { None };
        }
        is_changed
    }

    /// Changes the list by `change`, and what is in use with it. Whether what is listed changed.
    fn change(&self, change: Change) -> bool {
        let Some(host) = self.0.programs.host.get() else {
            return false;
        };
        // the file as it is now: another Scopewright may have changed it
        let changed = read_list(&host.places).and_then(|KeptList { mut list, .. }| {
            change(&mut list)?;
            write_list(&host.places, &list).map_err(|e| format!("Nothing changed, the list of allowed programs is not written: {e}"))
        });
        self.0.take(host, read_list(&host.places), changed.err())
    }
}

/// What the app's window does with the programs. None of it is a command: an agent, a tool or a script reads
/// `session.exports.modules` and can't change what is in it.
impl Commands {
    /// Uses the export programs of this PC, each started through `relay`: first what an earlier run left of them is
    /// removed, then they are looked for, in the background. Called once, at the app's start.
    pub fn use_export_programs(&self, relay: Relay) {
        let modules = &self.process.export_modules;
        let Some(folders) = locked(&self.process.folders).clone() else {
            return;
        };
        let answer_max = locked(&modules.programs.answer_max).unwrap_or(sw_settings::ExportsSettings::default().answer_max);
        let host = Host {
            places: Places::of(&folders),
            relay,
            answer_max: Mutex::new(Duration::from_secs(answer_max.get().into())),
            runtime: Mutex::default(),
            room: Arc::new(Semaphore::new(RUNNING_MAX)),
        };
        let places = host.places.clone();
        if modules.programs.host.set(Arc::new(host)).is_err() {
            return;
        }
        self.in_background(move |busy| {
            let work = places.work();
            let cleared = make_private(&places.own).and_then(|()| make_private(&work)).and_then(|()| clear_work(&work));
            let is_changed = busy.look();
            if let Err(error) = cleared {
                let notice = format!("What earlier export programs left is not removed: {error}");
                locked(&busy.0.programs.shown).notice.get_or_insert(notice);
            }
            is_changed
        });
    }

    /// The export programs as the window shows them.
    pub fn export_programs(&self) -> ExportPrograms {
        let kept = &self.process.export_modules.programs;
        let is_looking = kept.busy.load(Ordering::Acquire);
        ExportPrograms { is_looking, ..locked(&kept.shown).clone() }
    }

    /// Looks for export programs again, in the background.
    pub fn look_for_export_programs(&self) {
        self.in_background(|busy| busy.look());
    }

    /// Allows the program of `file` what `grants` say, by the person's `act`. It holds for these very files.
    pub fn allow_export_program(&self, act: PersonsAct, file: ModuleFile, grants: Grants) {
        self.change_programs(Box::new(move |list| list.allow(act, &file, grants).map_err(|e| format!("Not allowed: {e}"))));
    }

    /// Takes `grant` back from the program of `module`, from its next start on.
    pub fn take_back_from_export_program(&self, module: String, grant: Grant) {
        self.change_programs(Box::new(move |list| {
            list.take_back(&module, grant);
            Ok(())
        }));
    }

    /// Forgets that the person allowed `module`: it is new again.
    pub fn forget_export_program(&self, module: String) {
        self.change_programs(Box::new(move |list| {
            list.forget(&module);
            Ok(())
        }));
    }

    /// Makes `change` off this thread, after the look that may run.
    fn change_programs(&self, change: Change) {
        let kept = &self.process.export_modules.programs;
        if !kept.wait(change) {
            locked(&kept.shown).notice = Some("Too many changes wait for the programs to be read. Try again in a moment.".to_owned());
        }
        self.in_background(|_busy| false);
    }

    /// Runs `work` and the changes that wait off this thread, unless a look or a change runs already: that one makes the
    /// changes then.
    fn in_background(&self, work: impl FnOnce(&Busy) -> bool + Send + 'static) {
        let modules = &self.process.export_modules;
        let Some(busy) = modules.begin() else { return };
        let process = Arc::downgrade(&self.process);
        let run = Box::new(move || {
            let is_worked = work(&busy);
            let is_changed = busy.finish() || is_worked;
            if let Some(process) = process.upgrade().filter(|_| is_changed) {
                process.note(ChangeKind::Sessions);
            }
        });
        if let Err(error) = self.process.tasks.blocking(TASK, run) {
            // told as not done, so they are not made later
            locked(&modules.programs.waiting).clear();
            locked(&modules.programs.shown).notice = Some(format!("The export programs are neither read nor changed: {error}"));
        }
    }
}

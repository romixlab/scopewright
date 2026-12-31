//! The programs found and what the person allowed of them: the looks, one at a time, and the changes of the person.

use crate::agreed::{Agreed, Signed, agree};
use crate::judge::{One, Own, ProgramRow, rows};
use crate::places::{Places, close, lock_list, put_aside, read_list, read_switched, write_list, write_switched};
use crate::seen::{Marks, Seen};
use crate::served::Usable;
use crate::signed::{BySignature, ModuleKeys, Seal, Signature, SignedFiles, Trust};
use crate::start::{Host, Launch, Process, with_causes};
use crate::switched::Turn;
use crate::work::Offers;
use crate::{Programs, Work};
use core::time::Duration;
use eventfull_module_host::{
    AllowList, Confinement, Found, Grant, Grants, KeptList, ModuleFile, OpenPart, PersonsAct, Relay, Standing, clear_work, closes_files,
    find, path_text, stays_open,
};
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use sw_modules::{InUse, WaitingReaders};
use sw_paths::Folders;
use sw_session_host::lock::locked;
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// The name of the work that looks for programs or changes the list.
const TASK: &str = "sw-programs";
/// The changes of the person that may wait for a look to end.
const CHANGES_MAX: usize = 64;
/// How long a change waits for its turn while another Scopewright changes the list.
pub(crate) const TURN_MAX: Duration = Duration::from_secs(2);
/// What the person has to know where the list was put aside at the start.
const FOREIGN: &str = "Other users of this PC could change the list of what you allowed, so nothing of it counts. \
    It is kept beside the new one as allowed.txt.broken; allow the programs again, and turn on those signed by Scopewright.";

/// Why a program is not allowed where the list says something else of it than the person saw.
const NOT_AS_SHOWN: &str =
    "Nothing changed: what you allowed of this program is no longer what it was when you were asked. Look again, then answer anew.";

/// The programs found and what the person allowed, as the Settings window shows them.
#[derive(Clone, Default)]
pub struct ProgramList {
    /// Each program found, those beside the app first.
    pub programs: Arc<[ProgramRow]>,
    /// What the person has to know of the list itself.
    pub notice: Option<String>,
    /// Whether a look for programs or a change runs: the programs may be others in a moment.
    pub is_looking: bool,
}

/// A program as the exports' side takes it.
#[derive(Clone, Debug)]
pub struct Candidate {
    /// Its file name, as a person may see it.
    pub program: String,
    /// What its files say and how it stands with the person, or why it is not used.
    pub module: Result<(ModuleFile, Standing), String>,
}

/// The exports' side of the programs: it reads the formats and keeps those in use.
pub trait ExportSide: Send + Sync {
    /// Why each of `found`, in their order, can't be used for exports, whatever the person allows. Changes nothing.
    fn refusals(&self, found: &[Candidate], launch: &Launch) -> Vec<Option<String>>;

    /// Takes `found` as the programs there are, each started by `launch`. Whether that changed what is listed.
    fn take(&self, found: Vec<Candidate>, launch: &Launch) -> bool;
}

/// What is kept of the programs of this PC.
#[derive(Default)]
pub(crate) struct Kept {
    /// Where and how programs start, once the app said so.
    host: OnceLock<Arc<Host>>,
    exports: OnceLock<Weak<dyn ExportSide>>,
    /// Whose signatures allow a program, where the build has the keys.
    pub(crate) keys: OnceLock<ModuleKeys>,
    /// The signed programs that came into use and that no window told the person of yet.
    pub(crate) news: Mutex<Vec<String>>,
    /// The programs last found.
    found: Mutex<Arc<[One]>>,
    /// What the last look saw of the folders; `None` before the first one, or where it was too much to mark.
    seen: Mutex<Option<Seen>>,
    /// What the window shows of them.
    pub(crate) shown: Mutex<ProgramList>,
    /// Why the last change of the person was not made, or not whole, until they do something else.
    failed: Mutex<Option<String>>,
    /// Those in use for steps, readers or pipelines.
    usable: Mutex<Vec<Usable>>,
    /// Whether a look or a change runs. One at a time: each reads every program whole.
    busy: AtomicBool,
    /// What the person changed while a look ran, done by who has the turn. A look an agent asks for delays a change and
    /// never loses it.
    waiting: Mutex<VecDeque<Change>>,
}

impl Kept {
    /// Keeps `why` a change was not made, for the person: a look that ends soon after must not take it away unread.
    fn fail(&self, why: String) {
        *locked(&self.failed) = Some(why);
    }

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
pub(crate) struct Change {
    pub(crate) way: Way,
    pub(crate) make: Make,
    /// The module whose signatures the person turns on or off with it.
    pub(crate) turned: Option<(String, Turn)>,
}

/// Makes a change in the list, or says why not.
pub(crate) type Make = Box<dyn FnOnce(&mut AllowList) -> Result<(), String> + Send>;

/// Which way a change goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    /// It lets a program do more: only in its turn.
    Gives,
    /// It lets a program do less: also where the turn does not come.
    Takes,
}

impl Change {
    /// Changes the list in `places`; what the person has to know where that is not all.
    fn write(self, places: &Places) -> Result<(), String> {
        let turn = lock_list(places, TURN_MAX);
        let (turn, notice) = match (turn, self.way) {
            (Ok(turn), _) => (Some(turn), None),
            (Err(error), Way::Gives) => return Err(not_written(&error)),
            (Err(error), Way::Takes) => (None, Some(format!("Taken back, but look again whether it stays so: {error}"))),
        };
        if turn.is_some() {
            put_aside(places).map_err(|e| not_written(&e))?;
        }
        self.write_files(places)?;
        drop(turn);
        notice.map_or(Ok(()), Err)
    }

    /// Changes the files in `places`: first what the person turned, then the list.
    fn write_files(self, places: &Places) -> Result<(), String> {
        // the file as it is now: another Scopewright may have changed it
        let KeptList { mut list, .. } = read_list(places)?;
        (self.make)(&mut list)?;
        if let Some((module, turn)) = &self.turned {
            let mut switched = read_switched(places)?;
            switched.turn(module, *turn);
            write_switched(places, &switched).map_err(|e| not_written(&e))?;
        }
        let is_turned = self.turned.is_some();
        write_list(places, &list).map_err(|e| {
            if is_turned {
                format!("It is turned, but what you answered about it before is still in the list: {e}")
            } else {
                not_written(&e)
            }
        })
    }
}

/// What the person reads where a change is not made because of `error`.
fn not_written(error: &io::Error) -> String {
    format!("Nothing changed, the list of allowed programs is not written: {error}")
}

impl From<Found> for One {
    fn from(found: Found) -> Self {
        let file = found.module.map_err(|error| with_causes(&error));
        let offers = file.as_ref().map(|file| {
            let read = |work| (work, Offers::read(work, &file.shape));
            Work::of(&file.shape).into_iter().map(read).collect()
        });
        Self {
            program: path_text(Path::new(found.program.file_name().unwrap_or(OsStr::new("")))),
            path: path_text(&found.program),
            place: found.place,
            offers: offers.unwrap_or_default(),
            file,
            seal: Seal::None,
        }
    }
}

/// Whether the program of `file` can open connections with `grants`. A system that does not keep a program from it leaves
/// that to every one.
fn connects(file: &ModuleFile, grants: &Grants) -> bool {
    // the memory it has says nothing of its connections
    let confinement = Confinement::of(file, grants, PathBuf::new(), Bytes::new(0));
    let is_network = |part: &OpenPart| matches!(part, OpenPart::Tcp | OpenPart::Udp | OpenPart::OtherNetwork);
    stays_open(&confinement).iter().any(is_network)
}

/// What is in use of the program of `one` for steps, readers or pipelines, which stands as `row` says.
fn usable(one: &One, row: &ProgramRow) -> Vec<Usable> {
    let Ok((file, Standing::Allowed(grants))) = &row.module else {
        return Vec::new();
    };
    let offers = one.offers.iter().filter(|(work, _)| *work != Work::Export && row.is_in_use(*work));
    let usable = |offers: &Offers| Usable {
        file: file.clone(),
        grants: *grants,
        has_network: connects(file, grants),
        offers: offers.clone(),
    };
    offers.filter_map(|(_, offers)| offers.as_ref().ok()).map(usable).collect()
}

/// The readers of the program of `one`, where it waits for the person with them, as `row` says. A signed one that the person
/// turned off waits for nobody.
pub(crate) fn waiting_readers(one: &One, row: &ProgramRow) -> Option<WaitingReaders> {
    let is_off = matches!(row.signature, Signature::Fits(BySignature::Off));
    if is_off || !row.usable().contains(&Work::Read) || row.is_in_use(Work::Read) {
        return None;
    }
    let shape = &one.file.as_ref().ok()?.shape;
    let offers = one.offers.iter().find_map(|(_, offers)| match offers {
        Ok(Offers::Readers(readers)) => Some(readers.clone()),
        _ => None,
    })?;
    Some(WaitingReaders {
        id: shape.module.clone(),
        label: shape.label.clone(),
        version: shape.version.clone(),
        offers,
    })
}

/// Takes those of `candidates` out of the exports that their side does not refuse and `judged` does, each its row with why
/// their side refuses it, and marks them in `is_left_out`. Whether there was one.
fn leave_out<'a>(
    candidates: &mut [Candidate],
    is_left_out: &mut [bool],
    judged: impl Iterator<Item = (&'a ProgramRow, &'a Option<String>)>,
) -> bool {
    let mut is_any = false;
    for ((candidate, is_left_out), (row, refused)) in candidates.iter_mut().zip(is_left_out).zip(judged) {
        if let (Ok(_), None, Some(why)) = (&candidate.module, refused, &row.refusal) {
            candidate.module = Err(why.clone());
            *is_left_out = true;
            is_any = true;
        }
    }
    is_any
}

/// The one look or change that runs; the next may start once it is dropped.
struct Busy(Arc<Programs>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.kept.busy.store(false, Ordering::Release);
    }
}

impl Busy {
    /// Whether the last look still tells what lies in the folders.
    fn holds(&self) -> bool {
        let kept = &self.0.kept;
        let Some(seen) = locked(&kept.seen).clone() else {
            return false;
        };
        let Some(host) = kept.host.get() else {
            return false;
        };
        Marks::of(&host.places).is_some_and(|marks| seen.holds(&marks, host.process.clock.now()))
    }

    /// Reads every program and the list, by the one who may.
    fn look(&self) -> bool {
        let Some(host) = self.0.kept.host.get() else {
            return false;
        };
        // marked before it is read, so that a change in between makes the next look read again
        let marks = Marks::of(&host.places);
        let mut found: Vec<One> = find(&host.places.modules()).into_iter().map(One::from).collect();
        host.trust.look(&mut found);
        *locked(&self.0.kept.found) = found.into();
        let is_changed = self.0.take(host, read_list(&host.places));
        let is_told = self.0.tell_signed(&host.places);
        *locked(&self.0.kept.seen) = marks.map(|marks| Seen { marks, at: host.process.clock.now() });
        is_changed || is_told
    }

    /// Makes the changes that wait, then ends the turn. Whether what is listed changed.
    fn finish(self) -> bool {
        let programs = Arc::clone(&self.0);
        let mut is_changed = false;
        let mut turn = Some(self);
        while let Some(busy) = turn {
            loop {
                let next = locked(&programs.kept.waiting).pop_front();
                let Some(change) = next else { break };
                is_changed |= busy.change(change);
            }
            drop(busy);
            // one that came between the last look at them and the end of the turn has nobody else
            let is_left = !locked(&programs.kept.waiting).is_empty();
            turn = if is_left { programs.begin() } else { None };
        }
        is_changed
    }

    /// Changes the list by `change`, and what is in use with it. Whether what is listed changed.
    fn change(&self, change: Change) -> bool {
        let Some(host) = self.0.kept.host.get() else {
            return false;
        };
        if let Err(why) = change.write(&host.places) {
            self.0.kept.fail(why);
        }
        self.0.take(host, read_list(&host.places))
    }
}

/// How many of `rows` are as `which` says.
fn count(rows: &[ProgramRow], which: impl Fn(&ProgramRow) -> bool) -> Count<Item, u32> {
    Count::new(u32::try_from(rows.iter().filter(|row| which(row)).count()).unwrap_or(u32::MAX))
}

/// What the person has to know of `void`, the modules whose entries allow nothing.
fn void_notice<'a>(void: impl Iterator<Item = &'a str>) -> Option<String> {
    let modules = void.collect::<Vec<_>>().join(", ");
    (!modules.is_empty()).then(|| format!("What you allowed of these programs no longer reads, allow them again: {modules}"))
}

/// What `list` and the signatures say of `found`, and what the person has to know of that.
fn agreed(places: &Places, found: &[One], list: Result<KeptList, String>) -> (Agreed, Option<String>) {
    let KeptList { list, void } = match list {
        Ok(kept) => kept,
        Err(why) => return (Agreed::default(), Some(why)),
    };
    let void = void_notice(void.iter().map(|entry| entry.module.as_str()));
    let files = SignedFiles::among(found);
    if files.is_empty() {
        return (Agreed::of(list), void);
    }
    let (switched, unread) = match read_switched(places) {
        Ok(switched) => (Some(switched), None),
        Err(why) => (None, Some(why)),
    };
    let notices: Vec<String> = void.into_iter().chain(unread).collect();
    let agreed = Agreed::of(list).with(Signed { files, switched, is_closed: closes_files() });
    (agreed, (!notices.is_empty()).then(|| notices.join("\n")))
}

impl Programs {
    /// The right to look or to change, while nobody else does.
    fn begin(self: &Arc<Self>) -> Option<Busy> {
        let was_busy = self.kept.busy.swap(true, Ordering::AcqRel);
        (!was_busy).then(|| Busy(Arc::clone(self)))
    }

    /// Reads what lies in the module folders and what the person allowed. Whether that changed what is listed. It takes
    /// seconds. Without a host, while another look runs, or where the last one still holds, no program is read.
    pub fn look(self: &Arc<Self>) -> bool {
        self.begin().is_some_and(|busy| {
            let is_changed = !busy.holds() && busy.look();
            busy.finish() || is_changed
        })
    }

    /// Takes what was found with the `list` as the modules in use and as what the window shows. Whether what is listed
    /// changed.
    fn take(&self, host: &Arc<Host>, list: Result<KeptList, String>) -> bool {
        let found = Arc::clone(&locked(&self.kept.found));
        let (agreed, notice) = agreed(&host.places, &found, list);
        let (rows, is_export_changed) = self.take_exports(host, &found, &agreed);
        let now: Vec<Usable> = found.iter().zip(&rows).flat_map(|(one, row)| usable(one, row)).collect();
        let mut in_use = self.own.clone();
        for program in &now {
            program.add_to(&mut in_use, host);
        }
        in_use.waiting = count(&rows, ProgramRow::waits);
        in_use.waiting_pipelines = count(&rows, ProgramRow::waits_with_pipelines);
        in_use.waiting_readers = found.iter().zip(&rows).filter_map(|(one, row)| waiting_readers(one, row)).collect();
        let waiting = |modules: &InUse| (modules.waiting, modules.waiting_pipelines, modules.waiting_readers.clone());
        let was_waiting = waiting(&core::mem::replace(&mut *locked(&self.in_use), in_use.clone()));
        let before = core::mem::replace(&mut *locked(&self.kept.usable), now.clone());
        *locked(&self.kept.shown) = ProgramList { programs: rows.into(), notice, is_looking: false };
        let is_changed = before != now || was_waiting != waiting(&in_use);
        if is_changed {
            self.note_replaced();
        }
        is_export_changed || is_changed
    }

    /// The rows of `found` as `agreed` says, and whether what is listed of exports changed: their side has taken its part.
    fn take_exports(&self, host: &Arc<Host>, found: &[One], agreed: &Agreed) -> (Vec<ProgramRow>, bool) {
        let own = Own::of(&self.own);
        let Some(side) = self.kept.exports.get().and_then(Weak::upgrade) else {
            return (rows(found, agreed, &own, &[]), false);
        };
        let launch = Launch(Arc::clone(host));
        // a program whose files do not read may be one of exports
        let is_theirs = |one: &One| one.file.is_err() || one.offers.iter().any(|(work, _)| *work == Work::Export);
        let theirs: Vec<bool> = found.iter().map(is_theirs).collect();
        let candidate = |one: &One| Candidate {
            program: one.program.clone(),
            module: one.file.clone().map(|file| {
                let standing = agreed.stands(&file);
                (file, standing)
            }),
        };
        let taken = found.iter().zip(&theirs).filter(|(_, is_theirs)| **is_theirs);
        let mut candidates: Vec<Candidate> = taken.map(|(one, _)| candidate(one)).collect();
        // those that a program of another contract stands in the way of, which their side can't know
        let mut is_left_out = vec![false; candidates.len()];
        let rows = loop {
            let refusals = side.refusals(&candidates, &launch);
            let mut refusals = refusals.into_iter().zip(&is_left_out).map(|(why, is_left_out)| why.filter(|_| !is_left_out));
            let refused: Vec<Option<String>> =
                theirs.iter().map(|is_theirs| if *is_theirs { refusals.next().flatten() } else { None }).collect();
            let rows = rows(found, agreed, &own, &refused);
            let judged = rows
                .iter()
                .zip(&refused)
                .zip(&theirs)
                .filter(|(_, is_theirs)| **is_theirs)
                .map(|(judged, _)| judged);
            // one left out takes no id and no setting from the others: judged again, each time with one less at least
            if !leave_out(&mut candidates, &mut is_left_out, judged) {
                break rows;
            }
        };
        let is_changed = side.take(candidates, &launch);
        (rows, is_changed)
    }
}

/// What the app does with the programs. None of it is a command: an agent, a tool or a script can't change what is in the
/// list.
impl Programs {
    /// Has `side` take the programs of exports. Called once, before [Self::use_programs].
    pub fn serve_exports(&self, side: Weak<dyn ExportSide>) {
        // the first one stays: there is one side of exports
        self.kept.exports.set(side).ok();
    }

    /// Uses the programs in `folders`, each started through `relay`, for `process`: first what an earlier run left of them
    /// is removed, then they are looked for, in the background. Called once, at the app's start.
    pub fn use_programs(self: &Arc<Self>, folders: &Folders, relay: Relay, process: Process) {
        let programs = Arc::downgrade(self);
        let look_again = move || {
            if let Some(programs) = programs.upgrade() {
                programs.look_again();
            }
        };
        let places = Places::of(folders);
        let host = Host::new(process, places.clone(), (relay, Trust::new(self.kept.keys.get().cloned())), Box::new(look_again));
        if self.kept.host.set(Arc::new(host)).is_err() {
            return;
        }
        self.in_background(move |busy| {
            let closed = close(&places, TURN_MAX);
            if matches!(closed, Ok(true)) {
                busy.0.kept.fail(FOREIGN.to_owned());
            }
            let cleared = closed.and_then(|_aside| clear_work(&places.work()));
            let is_changed = busy.look();
            if let Err(error) = cleared {
                let notice = format!("What earlier programs left is not removed: {error}");
                locked(&busy.0.kept.shown).notice.get_or_insert(notice);
            }
            is_changed
        });
    }

    /// The programs as the window shows them.
    pub fn programs(&self) -> ProgramList {
        let is_looking = self.kept.busy.load(Ordering::Acquire);
        let shown = locked(&self.kept.shown).clone();
        let notice = match (locked(&self.kept.failed).clone(), shown.notice) {
            (Some(failed), Some(of_list)) if failed != of_list => Some(format!("{failed}\n{of_list}")),
            (failed, of_list) => failed.or(of_list),
        };
        ProgramList { is_looking, notice, ..shown }
    }

    /// Notes that the person did something with the programs: they have read why their last change was not made.
    pub fn acted(&self) {
        *locked(&self.kept.failed) = None;
    }

    /// Looks for programs again, in the background.
    pub fn look_again(self: &Arc<Self>) {
        self.in_background(Busy::look);
    }

    /// Allows the program of `asked`, the row as the person was asked about it, what `grants` say for all it serves, by their
    /// `act`. It holds for these very files. Nothing is allowed where the list says something else of the program by then: what
    /// another Scopewright took back does not come back with an answer to an older question.
    pub fn allow(self: &Arc<Self>, act: PersonsAct, asked: ProgramRow, grants: Grants) {
        self.change(
            Way::Gives,
            Box::new(move |list| {
                let file = match &asked.module {
                    Ok((file, _)) => file,
                    Err(why) => return Err(format!("Not allowed: {why}")),
                };
                if !asked.is_as_in(&Agreed::of(list.clone())) {
                    return Err(NOT_AS_SHOWN.to_owned());
                }
                list.allow(act, file, grants).map_err(|e| format!("Not allowed: {e}"))?;
                agree(list, file, &asked.serves()).map_err(|why| format!("Not allowed: {why}"))
            }),
        );
    }

    /// Takes `grant` back from the program of `module`, from its next start on.
    pub fn take_back(self: &Arc<Self>, module: String, grant: Grant) {
        self.change(
            Way::Takes,
            Box::new(move |list| {
                list.take_back(&module, grant);
                Ok(())
            }),
        );
    }

    /// Forgets that the person allowed `module`: it is new again.
    pub fn forget(self: &Arc<Self>, module: String) {
        self.change(
            Way::Takes,
            Box::new(move |list| {
                list.forget(&module);
                Ok(())
            }),
        );
    }

    /// Takes back that other versions of the program of `file` may run. What these files may stays.
    pub fn forget_others(self: &Arc<Self>, file: ModuleFile) {
        self.change(
            Way::Takes,
            Box::new(move |list| {
                list.forget_others(&file);
                Ok(())
            }),
        );
    }

    /// Makes the change `make`, which goes `way`, off this thread, after the look that may run.
    fn change(self: &Arc<Self>, way: Way, make: Make) {
        self.make(Change { way, make, turned: None });
    }

    /// Makes `change` off this thread, after the look that may run.
    pub(crate) fn make(self: &Arc<Self>, change: Change) {
        self.acted();
        if !self.kept.wait(change) {
            self.kept
                .fail("Too many changes wait for the programs to be read. Try again in a moment.".to_owned());
        }
        self.in_background(|_busy| false);
    }

    /// Runs `work` and the changes that wait off this thread, unless a look or a change runs already: that one makes the
    /// changes then. Nothing without programs in use.
    fn in_background(self: &Arc<Self>, work: impl FnOnce(&Busy) -> bool + Send + 'static) {
        let Some(host) = self.kept.host.get() else { return };
        let Some(busy) = self.begin() else { return };
        let changed = Arc::clone(&host.process.changed);
        let run = Box::new(move || {
            let is_worked = work(&busy);
            if busy.finish() || is_worked {
                changed();
            }
        });
        if let Err(error) = host.process.tasks.blocking(TASK, run) {
            // told as not done, so they are not made later
            locked(&self.kept.waiting).clear();
            self.kept.fail(format!("The programs are neither read nor changed: {error}"));
        }
    }
}

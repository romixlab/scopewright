//! Which of the programs found can be used, and for what: each contract's own checks, and those between programs of any
//! contract.

use crate::Work;
use crate::agreed::{Agreed, asks_for_device};
use crate::known::Withdrawn;
use crate::signed::{BySignature, Seal, Signature};
use crate::start::with_causes;
use crate::work::Offers;
use eventfull_module_api::{ShapeOwned, is_own_group};
use eventfull_module_host::{self as host, Found, ModuleFile, Standing, path_text};
use std::ffi::OsStr;
use std::path::Path;
use sw_modules::InUse;
use ww_si::Count;
use ww_si::units::Item;

/// The id of the app's own module of exports. What continues it is the app's too.
pub const APP: &str = "tech.vhrd.scopewright";
/// Why a program that takes the name of one of the app's own modules is not used.
const TAKES_OWN: &str = "Its id, or that of one of its settings, is one of Scopewright's own.";
/// Why the second program of an id is not used.
const TWICE: &str = "Another program with the same id is in use.";
/// Why a program that claims a setting of another module is not used.
const TAKES_OTHERS: &str = "One of its settings belongs to another program you allowed.";
/// Why a program of contracts this version does not know is not used.
const SERVES_NOTHING: &str = "It serves nothing this version of Scopewright uses.";

/// Why a program that asks for a device is not used.
const ASKS_FOR_DEVICE: &str = "It asks for a device of this PC. Scopewright gives none to a module program, so it can't be allowed.";

/// Where a program was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// In `modules` beside the app: it came with it.
    App,
    /// In `modules` of the person's own folder.
    Person,
    /// In a folder of PATH, by its name (DATA-24).
    Path,
}

impl From<host::Place> for Place {
    fn from(place: host::Place) -> Self {
        match place {
            host::Place::App => Self::App,
            host::Place::Person => Self::Person,
        }
    }
}

/// A program found, without what the person allowed.
#[derive(Clone)]
pub(crate) struct One {
    pub(crate) program: String,
    pub(crate) path: String,
    pub(crate) place: Place,
    pub(crate) file: Result<ModuleFile, String>,
    /// What it offers for each work it serves, or why it can't be used for that.
    pub(crate) offers: Vec<(Work, Result<Offers, String>)>,
    /// What the signature file beside it says.
    pub(crate) seal: Seal,
    /// Where the file itself lies, if its path is a link to it.
    pub(crate) real: Option<String>,
}

impl One {
    /// The `program` in `place`, with what its files say or why they do not read.
    pub(crate) fn new(program: &Path, place: Place, file: Result<ModuleFile, String>) -> Self {
        let offers = file.as_ref().map(|file| {
            let read = |work| (work, Offers::read(work, &file.shape));
            Work::of(&file.shape).into_iter().map(read).collect()
        });
        Self {
            program: path_text(Path::new(program.file_name().unwrap_or(OsStr::new("")))),
            path: path_text(program),
            place,
            offers: offers.unwrap_or_default(),
            file,
            seal: Seal::None,
            real: None,
        }
    }
}

impl From<Found> for One {
    fn from(found: Found) -> Self {
        Self::new(&found.program, found.place.into(), found.module.map_err(|error| with_causes(&error)))
    }
}

/// A program found in a module folder or on PATH.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgramRow {
    /// Its file name, as it can be shown.
    pub program: String,
    /// Its whole path, as it can be shown.
    pub path: String,
    /// Where the program itself lies, if [Self::path] is a link to it.
    pub real: Option<String>,
    /// Where it was found.
    pub place: Place,
    /// What its files say and how it stands with the person, or why its files do not read.
    pub module: Result<(ModuleFile, Standing), String>,
    /// How its files stand in the list itself, whose entries are agreements to exports in every version: they may be allowed
    /// there while [Self::module] is new, as the person was not asked about what it can be used for here. `None` where its
    /// files do not read.
    pub listed: Option<Standing>,
    /// How many other versions of it, older or newer, the person allowed beside these files: each may start if its files
    /// come back. Zero where these files are not allowed.
    pub others: Count<Item, u64>,
    /// What it does for Scopewright, each contract it serves that this version knows.
    pub works: Vec<WorkRow>,
    /// Why it cannot be used for anything, whatever the person allows.
    pub refusal: Option<String>,
    /// Whether its id continues one of the app's own, though it is no part of the app and not signed as one.
    pub is_like_own: bool,
    /// What the signature beside it does for it.
    pub signature: Signature,
    /// Why Scopewright withdrew these files, and whether the person allowed them since; `None` where it did not.
    pub withdrawn: Option<Withdrawn>,
}

/// One thing a program does for Scopewright.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRow {
    /// What it is.
    pub work: Work,
    /// Whether the person was asked about it when they allowed these files.
    pub is_asked: bool,
    /// Whether the person allowed this program or another version of it, and was never asked about this.
    pub is_new: bool,
    /// What each of its pipelines takes and gives, a sentence for each; empty for other work.
    pub takes: Vec<String>,
    /// Why the program cannot be used for it, whatever the person allows.
    pub refusal: Option<String>,
}

impl ProgramRow {
    /// The folder it lies in, as it can be shown.
    pub fn folder(&self) -> &str {
        Path::new(&self.path).parent().and_then(Path::to_str).unwrap_or_default()
    }

    /// All it does for Scopewright, also what something stands in the way of. The person is asked about all of it: an entry of
    /// the list is an agreement to exports, and what stands in the way of them now may go.
    pub fn serves(&self) -> Vec<Work> {
        self.works.iter().map(|row| row.work).collect()
    }

    /// What the program can be used for once the person allows it.
    pub fn usable(&self) -> Vec<Work> {
        let usable = self.works.iter().filter(|row| self.refusal.is_none() && row.refusal.is_none());
        usable.map(|row| row.work).collect()
    }

    /// Those of [Self::usable] the person was never asked about for these files.
    pub fn not_asked(&self) -> Vec<Work> {
        let is_new = |work: &Work| self.works.iter().any(|row| row.work == *work && !row.is_asked);
        self.usable().into_iter().filter(is_new).collect()
    }

    /// Whether the list still allows its exports, though it stands as new here.
    pub fn is_listed_for_exports(&self) -> bool {
        let is_new = matches!(self.module, Ok((_, Standing::New)));
        is_new && matches!(self.listed, Some(Standing::Allowed(_) | Standing::Lacking { .. }))
    }

    /// Whether its signature allows it, so the person was not asked.
    pub const fn is_by_signature(&self) -> bool {
        matches!(self.signature, Signature::Fits(BySignature::Used))
    }

    /// Whether Scopewright withdrew it and the person did not allow it by hand since: it does not start.
    pub fn is_barred(&self) -> bool {
        self.withdrawn.as_ref().is_some_and(|withdrawn| !withdrawn.is_allowed)
    }

    /// Whether the list has anything of its id that can be forgotten.
    pub const fn is_known(&self) -> bool {
        matches!(self.listed, Some(Standing::Allowed(_) | Standing::Lacking { .. } | Standing::Changed { .. }))
    }

    /// Whether `agreed` still says of these files what this row does. What the person answers about the row holds for nothing
    /// else.
    pub(crate) fn is_as_in(&self, agreed: &Agreed) -> bool {
        let Ok((file, _)) = &self.module else { return false };
        let is_same = |row: &WorkRow| row.is_asked == agreed.is_asked(file, row.work) && row.is_new == agreed.is_new(file, row.work);
        self.listed.as_ref() == Some(&agreed.list().standing(file)) && self.works.iter().all(is_same)
    }

    /// Whether it is in use for `work`.
    pub fn is_in_use(&self, work: Work) -> bool {
        let is_allowed = matches!(&self.module, Ok((_, Standing::Allowed(_))));
        is_allowed && self.usable().contains(&work) && !self.not_asked().contains(&work)
    }

    /// Whether it serves pipelines and waits for the person, as [Self::waits].
    pub(crate) fn waits_with_pipelines(&self) -> bool {
        self.usable().contains(&Work::Pipeline) && !self.is_in_use(Work::Pipeline)
    }

    /// Whether it has menu entries that call it and waits for the person, as [Self::waits].
    pub(crate) fn waits_with_calls(&self) -> bool {
        self.usable().contains(&Work::Call) && !self.is_in_use(Work::Call)
    }

    /// Whether it serves steps or readers and waits for the person: it is new, changed or lacks a permission.
    pub(crate) fn waits(&self) -> bool {
        let is_waiting = |work: &Work| matches!(work, Work::Read | Work::Step) && !self.is_in_use(*work);
        self.usable().iter().any(is_waiting)
    }
}

/// The ids of the app's own modules of steps and readers, which no program takes.
pub(crate) struct Own(Vec<String>);

impl Own {
    pub(crate) fn of(own: &InUse) -> Self {
        let steps = own.steps.iter().map(|module| module.id.clone());
        Self(steps.chain(own.readers.iter().map(|module| module.id.clone())).collect())
    }

    /// Whether the module of `shape` takes a name of the app's own. A setting that several modules share is nobody's.
    fn is_taken_by(&self, shape: &ShapeOwned) -> bool {
        let mut names = shape.groups.iter().map(|group| &group.id).chain([&shape.module]);
        names.any(|name| is_own_group(APP, name) || is_own_group(name, APP))
            || self.0.contains(&shape.module)
            || shape.groups.iter().any(|group| is_of_another(&shape.module, &group.id, &self.0))
    }

    /// Whether `module` continues the id of a module of the app.
    fn is_continued_by(&self, module: &str) -> bool {
        self.0.iter().any(|own| is_own_group(own, module))
    }
}

/// Whether `group`, a setting of `module`, belongs to one of `others`: the longest id a setting continues owns it.
fn is_of_another(module: &str, group: &str, others: &[String]) -> bool {
    let own = if is_own_group(module, group) { module.len() } else { 0 };
    others.iter().any(|other| *other != module && other.len() > own && is_own_group(other, group))
}

/// Why the program of `shape` can't be used beside the others: it takes a name of the `own` modules of the app or, once it
/// `is_allowed`, one of another program. `allowed` are the ids of all programs the person allowed, `used` those in use before it.
fn clash(shape: &ShapeOwned, is_allowed: bool, own: &Own, allowed: &[String], used: &[String]) -> Option<&'static str> {
    if own.is_taken_by(shape) {
        return Some(TAKES_OWN);
    }
    if !is_allowed {
        return None;
    }
    if used.contains(&shape.module) {
        return Some(TWICE);
    }
    let is_of_others = shape.groups.iter().any(|group| is_of_another(&shape.module, &group.id, allowed));
    is_of_others.then_some(TAKES_OTHERS)
}

/// The rows of `found`, as `agreed` says and with the refusals the exports' side gives, in the order of `found`.
pub(crate) fn rows(found: &[One], agreed: &Agreed, own: &Own, exports: &[Option<String>]) -> Vec<ProgramRow> {
    let mut rows: Vec<ProgramRow> = Vec::with_capacity(found.len());
    let mut allowed = Vec::new();
    for (at, one) in found.iter().enumerate() {
        let row = row(one, agreed, exports.get(at).and_then(Option::as_ref));
        if let Ok((file, Standing::Allowed(_))) = &row.module {
            allowed.push(file.shape.module.clone());
        }
        rows.push(row);
    }
    let mut used: Vec<String> = Vec::new();
    for row in &mut rows {
        let Ok((file, standing)) = &row.module else { continue };
        let shape = &file.shape;
        row.is_like_own = own.is_continued_by(&shape.module) && !matches!(row.signature, Signature::Fits(_));
        let is_allowed = matches!(standing, Standing::Allowed(_));
        if let Some(why) = clash(shape, is_allowed, own, &allowed, &used) {
            row.refusal = Some(why.to_owned());
        }
        let module = shape.module.clone();
        if is_allowed && Work::ALL.into_iter().any(|work| row.is_in_use(work)) {
            used.push(module);
        }
    }
    rows
}

/// Why the program of `file` cannot be used for anything, whatever the person allows; `works` is all it does.
fn refusal(file: &ModuleFile, works: &[WorkRow]) -> Option<String> {
    if asks_for_device(file) {
        return Some(ASKS_FOR_DEVICE.to_owned());
    }
    let Some(first) = works.first() else {
        return Some(SERVES_NOTHING.to_owned());
    };
    let is_refused = works.iter().all(|row| row.refusal.is_some());
    first.refusal.clone().filter(|_| is_refused)
}

/// What the signature beside `one` does for it, as `agreed` says.
fn signature(one: &One, agreed: &Agreed) -> Signature {
    match (&one.seal, &one.file) {
        (Seal::Fits, Ok(file)) => Signature::Fits(agreed.signature(file)),
        (Seal::Unfit(why), _) => Signature::Unfit(why.clone()),
        (Seal::None | Seal::Fits, _) => Signature::None,
    }
}

/// The row of `one` alone, with why the exports' side refuses it.
fn row(one: &One, agreed: &Agreed, exports: Option<&String>) -> ProgramRow {
    let listed = one.file.as_ref().ok().map(|file| agreed.list().standing(file));
    let is_signed = one.file.as_ref().is_ok_and(|file| agreed.is_signed(file));
    let others = match (&one.file, &listed) {
        (Ok(file), Some(standing)) if is_signed || matches!(standing, Standing::Allowed(_) | Standing::Lacking { .. }) => {
            agreed.list().others(file).map(|_| 1_u64).sum()
        }
        _ => 0,
    };
    let work = |(work, offers): &(Work, Result<Offers, String>)| WorkRow {
        work: *work,
        is_asked: one.file.as_ref().is_ok_and(|file| agreed.is_asked(file, *work)),
        is_new: one.file.as_ref().is_ok_and(|file| agreed.is_new(file, *work)),
        takes: offers.as_ref().map(Offers::takes).unwrap_or_default(),
        refusal: match work {
            Work::Export => exports.cloned(),
            Work::Read | Work::Step | Work::Pipeline | Work::Call => offers.as_ref().err().cloned(),
        },
    };
    let works: Vec<WorkRow> = one.offers.iter().map(work).collect();
    let refusal = one.file.as_ref().ok().and_then(|file| refusal(file, &works));
    let usable = works.iter().filter(|row| row.refusal.is_none());
    let is_agreed = usable.clone().count() == 0 || usable.clone().any(|row| row.is_asked);
    let module = one.file.clone().map(|file| {
        let standing = agreed.stands(&file);
        // allowed for something it can't be used for here says nothing of the rest
        let is_known = matches!(standing, Standing::Allowed(_) | Standing::Lacking { .. });
        let standing = if is_known && !is_agreed { Standing::New } else { standing };
        (file, standing)
    });
    ProgramRow {
        program: one.program.clone(),
        path: one.path.clone(),
        real: one.real.clone(),
        place: one.place,
        module,
        listed,
        others: Count::new(others),
        works,
        refusal,
        is_like_own: false,
        signature: signature(one, agreed),
        withdrawn: one.file.as_ref().ok().and_then(|file| agreed.withdrawn(file)),
    }
}

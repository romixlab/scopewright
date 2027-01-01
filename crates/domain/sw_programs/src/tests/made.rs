//! Programs made for the tests: files that say what a module does and are never started.

use crate::Work;
use crate::judge::One;
use eventfull_call_module::api::CallInfoOwned;
use eventfull_module_api::{SettingsGroupOwned, ShapeOwned};
use eventfull_module_host::{AllowList, Found, Grants, ModuleFile, PersonsAct, Place, read_module};
use eventfull_pipeline::{Info, NoSettings, Pipeline, Tracks, samples_of};
use eventfull_reader_module::api::{FileHeadOwned, ReaderInfoOwned, RequestOwned as ReadRequest, RestOwned, Sure};
use eventfull_step_module::api::{FindingsOwned, InputInfoOwned, PlanOwned, RequestOwned, RoleNeeded, StepInfoOwned};
use eventfull_step_module::{Step, need};
use shrink_wrap::SerializeShrinkWrapOwned as _;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use sw_modules::InUse;

/// The name of the program in each folder.
const PROGRAM: &str = "made";
/// The grants of most tests.
pub(super) const GRANTS: Grants = Grants {
    memory: None,
    temporary_files: None,
    gpu: false,
    network: false,
    openers: BTreeSet::new(),
    unprotected: true,
};

/// A step that is only listed.
struct Keep;

impl Step for Keep {
    fn info(&self) -> StepInfoOwned {
        StepInfoOwned {
            id: "keep".to_owned(),
            label: "Keep".to_owned(),
            about: "Never run.".to_owned(),
            menu: "Made".to_owned(),
            settings: vec![],
            inputs: vec![InputInfoOwned {
                label: "Curve".to_owned(),
                tables_min: 1,
                tables_max: 1,
                needs: vec![need("Counts", RoleNeeded::Measured)],
            }],
            drawn: vec![],
        }
    }

    fn check(&self, _request: &RequestOwned) -> eventfull_step_module::Result<PlanOwned> {
        Err(eventfull_step_module::failed("it is only listed"))
    }

    fn run(
        &self,
        _request: RequestOwned,
        _desk: eventfull_step_module::Desk,
    ) -> eventfull_step_module::Work<eventfull_step_module::Result<FindingsOwned>> {
        Box::pin(async { Err(eventfull_step_module::failed("it is only listed")) })
    }
}

/// A reader that is only listed.
struct Counts;

impl eventfull_reader_module::Reader for Counts {
    fn info(&self) -> ReaderInfoOwned {
        ReaderInfoOwned {
            id: "counts".to_owned(),
            label: "Counts".to_owned(),
            about: "Never read.".to_owned(),
            extensions: vec!["cnt".to_owned()],
            signatures: vec![],
            settings: vec![],
        }
    }

    fn recognise(&self, _file: &FileHeadOwned) -> Option<(Sure, String)> {
        None
    }

    fn read(
        &self,
        _request: ReadRequest,
        _desk: eventfull_reader_module::Desk,
    ) -> eventfull_reader_module::Work<eventfull_reader_module::Result<RestOwned>> {
        Box::pin(async { Err(eventfull_reader_module::failed("it is only listed")) })
    }
}

/// A pipeline that is only listed.
struct Level;

impl Pipeline for Level {
    type Settings = NoSettings;

    fn info() -> Info {
        Info::new("level", "Level", "Never run.")
            .menu("Made")
            .takes_samples("in", "Input", samples_of(vec![], 1))
            .gives_samples("level", "Level")
    }

    fn start(_settings: NoSettings, _tracks: &Tracks) -> eventfull_pipeline::Result<Self> {
        Ok(Self)
    }
}

/// What the module `id` with one call says about itself. No menu entry of it makes the call.
fn called(id: &str) -> ShapeOwned {
    let info = CallInfoOwned { name: "go".to_owned(), settings: vec![] };
    let module = eventfull_call_module::Module::new(id, "Made", "1.0.0", "MIT");
    let module = module.call(info, |_called, _desk| async { eventfull_call_module::done("") });
    module.shape().expect("a module describes itself")
}

/// What the module `id` that does all of `works` says about itself.
pub(crate) fn shape(id: &str, works: &[Work]) -> ShapeOwned {
    let one = |work: &Work| {
        let said = match work {
            Work::Export => eventfull_export_module::Module::new(id, "Made", "1.0.0", "MIT").shape(),
            Work::Read => eventfull_reader_module::Module::new(id, "Made", "1.0.0", "MIT").reader(Counts).shape(),
            Work::Step => eventfull_step_module::Module::new(id, "Made", "1.0.0", "MIT").step(Keep).shape(),
            Work::Pipeline => eventfull_pipeline::Module::new(id, "Made", "1.0.0", "MIT").pipeline::<Level>().shape(),
            Work::Call => Ok(called(id)),
        };
        said.expect("a module describes itself")
    };
    let mut shapes = works.iter().map(one);
    let mut whole = shapes.next().expect("a module does something");
    for more in shapes {
        whole.serves.extend(more.serves);
    }
    whole
}

/// A settings group `id` that reads.
pub(super) fn group(id: &str) -> SettingsGroupOwned {
    let own = InUse::own().steps.into_iter().flat_map(|module| module.groups).next();
    SettingsGroupOwned {
        id: id.to_owned(),
        ..own.expect("a step of the app has settings")
    }
}

/// The program in `folder` of `root`, whose file holds `bytes`.
fn write(root: &Path, folder: &str, (bytes, shape): (&str, &ShapeOwned)) -> PathBuf {
    let own = root.join(folder);
    std::fs::create_dir_all(&own).expect("a scratch folder");
    let program = own.join(PROGRAM);
    std::fs::write(&program, bytes).expect("written");
    let says = shape.to_ww_bytes_owned().expect("it has a wire form");
    std::fs::write(own.join(format!("{PROGRAM}.shape")), says).expect("written");
    program
}

/// The folder `name` of `root`, made so that nobody else can write to it.
pub(crate) fn bin(root: &Path, name: &str) -> PathBuf {
    let folder = root.join(name);
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    set_mode(&folder, 0o755);
    folder
}

/// Has the system take the file at `path` for a program. Where the name says that, nothing is to do.
pub(crate) fn make_program(path: &Path) {
    set_mode(path, 0o755);
}

/// Gives `path` the rights `mode`, on a system that has such.
pub(crate) fn set_mode(path: &Path, mode: u32) {
    #[cfg(unix)]
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(mode)).expect("a file of the test");
    #[cfg(not(unix))]
    let _ = (path, mode);
}

/// The files of a program in `root` that says `shape`; another one for other `bytes`.
pub(crate) fn file(root: &Path, bytes: &str, shape: &ShapeOwned) -> ModuleFile {
    read_module(&write(root, "one", (bytes, shape))).expect("its files read")
}

/// The program in `folder` of `root` that says `shape`, as a look finds it.
pub(super) fn found(root: &Path, folder: &str, shape: &ShapeOwned) -> One {
    let program = write(root, folder, ("a program", shape));
    let module = read_module(&program);
    One::from(Found { program, place: Place::Person, module })
}

/// The list of a person who allowed `file`, as the versions before contracts were told apart keep it.
pub(crate) fn allowed(list: &mut AllowList, file: &ModuleFile) {
    list.allow(PersonsAct::by_the_person(), file, GRANTS).expect("it needs nothing");
}

//! What a module in use does for the app, by the contracts it serves, and why an entry cannot run one of its works.

use eventfull_module_api::{PlaceOwned, RunsOwned, ShapeOwned};
use eventfull_module_host::EntryOff;
use sw_data_api::{ModuleWork, StepModuleInfoOwned};
use sw_export::Modules;
use sw_modules::{CallModule, InUse, Listed};
use sw_step_tries::{module_info, reference, said};

/// Why an entry that asks for a command of the app is off.
const NO_COMMANDS: &str = "the app opens none of its commands to modules yet";
/// Why nothing runs from the menu of a device.
const NOT_ON_DEVICE: &str = "no work of a module takes a device yet";
/// Why an entry does not run what its module does not offer.
const NOT_OFFERED: &str = "its module does not offer what this entry runs";

/// A module in use, with the works the person allowed it.
pub(crate) struct Module<'m> {
    pub(crate) shape: &'m ShapeOwned,
    pub(crate) info: StepModuleInfoOwned,
    /// Each kind of work it does, with the ids it offers of it.
    works: Vec<(ModuleWork, Vec<&'m str>)>,
}

/// The modules in use, each once, in the order the app lists them.
pub(crate) fn modules<'m>(modules: &'m InUse, exports: &'m Modules) -> Vec<Module<'m>> {
    let mut all = Vec::new();
    for module in &modules.steps {
        add(&mut all, of(module), (ModuleWork::Step, module.offers.iter().map(|info| info.id.as_str())));
    }
    for module in &modules.readers {
        add(&mut all, of(module), (ModuleWork::Reader, module.offers.iter().map(|info| info.id.as_str())));
    }
    for module in &modules.pipelines {
        add(&mut all, of(module), (ModuleWork::Pipeline, module.offers.iter().map(|info| info.id.as_str())));
    }
    for program in exports.programs() {
        let info = StepModuleInfoOwned {
            says_label: said(&program.shape.label),
            says_version: said(&program.shape.version),
            is_program: true,
            has_network: program.has_network,
        };
        let formats = program.formats.iter().map(|info| info.id.as_str());
        add(&mut all, (program.shape, info), (ModuleWork::Export, formats));
    }
    for module in &modules.calls {
        let shape = &module.file.shape;
        let info = StepModuleInfoOwned {
            says_label: said(&shape.label),
            says_version: said(&shape.version),
            is_program: true,
            has_network: module.has_network,
        };
        add(&mut all, (shape, info), (ModuleWork::Call, called(module)));
    }
    all
}

/// The calls that the entries of `module` make.
fn called(module: &CallModule) -> impl Iterator<Item = &str> {
    module.file.shape.entries.iter().filter_map(|entry| match &entry.runs {
        RunsOwned::Call { name, .. } => Some(name.as_str()),
        _ => None,
    })
}

fn of<M: ?Sized, I>(module: &Listed<M, I>) -> (&ShapeOwned, StepModuleInfoOwned) {
    (module.shape(), module_info(module))
}

/// Adds a work of the module of `shape` to `all`, to what is known of it already where it does another one.
fn add<'m>(
    all: &mut Vec<Module<'m>>,
    (shape, info): (&'m ShapeOwned, StepModuleInfoOwned),
    (work, ids): (ModuleWork, impl Iterator<Item = &'m str>),
) {
    let work = (work, ids.collect());
    match all.iter_mut().find(|known| known.shape.module == shape.module) {
        Some(known) => {
            known.info.has_network |= info.has_network;
            known.works.push(work);
        }
        None => all.push(Module { shape, info, works: vec![work] }),
    }
}

/// The kind of work the contract `id` is for; `None` for one the app has no use for yet.
fn work_of(contract: &str) -> Option<ModuleWork> {
    let known = [
        (eventfull_call_api::CONTRACT.id, ModuleWork::Call),
        (eventfull_step_api::CONTRACT.id, ModuleWork::Step),
        (eventfull_reader_api::CONTRACT.id, ModuleWork::Reader),
        (eventfull_pipeline_api::CONTRACT.id, ModuleWork::Pipeline),
        (eventfull_export_host::api::CONTRACT.id, ModuleWork::Export),
    ];
    known.into_iter().find(|(id, _)| *id == contract).map(|(_, work)| work)
}

/// What `runs` runs, of a kind the app has a use for: the kind and the id.
pub(crate) fn named(runs: &RunsOwned) -> Option<(ModuleWork, &str)> {
    match runs {
        RunsOwned::Work { contract, name } => Some((work_of(contract)?, name)),
        RunsOwned::Call { name, .. } => Some((ModuleWork::Call, name)),
        RunsOwned::Panel { .. } | RunsOwned::Host { .. } | RunsOwned::Newer(_) => None,
    }
}

impl Module<'_> {
    /// Why an entry of it that `runs` this is off in every menu; `off` is what its shape file alone says.
    pub(crate) fn off(&self, runs: &RunsOwned, off: Option<EntryOff>) -> Option<String> {
        if let Some(off) = off {
            return Some(off.to_string());
        }
        let contract = match runs {
            RunsOwned::Work { contract, .. } => contract.as_str(),
            RunsOwned::Call { .. } => eventfull_call_api::CONTRACT.id,
            _ => return Some(NO_COMMANDS.to_owned()),
        };
        let Some((work, id)) = named(runs) else {
            return Some(format!("the app runs no work of the contract {contract} yet"));
        };
        let Some((_, offered)) = self.works.iter().find(|(known, _)| *known == work) else {
            let is_served = self.shape.serves.iter().any(|served| served.contract.crate_id == contract);
            let why = if is_served {
                "its module is not allowed to do this: allow it in the Settings window, on the page Module programs"
            } else {
                NOT_OFFERED
            };
            return Some(why.to_owned());
        };
        let is_offered = offered.contains(&id) && reference(&self.shape.module, id).is_some();
        (!is_offered).then(|| NOT_OFFERED.to_owned())
    }
}

/// Why `work` does not start from `place`, whatever was clicked there; `None`: it does.
pub(crate) const fn off_at(work: ModuleWork, place: &PlaceOwned) -> Option<&'static str> {
    match (place, work) {
        // the entry stands where its module takes what is clicked
        (_, ModuleWork::Call) => None,
        (PlaceOwned::Device { .. }, _) => Some(NOT_ON_DEVICE),
        (PlaceOwned::Table { .. }, ModuleWork::Step | ModuleWork::Export)
        | (PlaceOwned::Lane { .. } | PlaceOwned::Selection { .. }, ModuleWork::Pipeline | ModuleWork::Export)
        | (PlaceOwned::Modules, ModuleWork::Reader) => None,
        (_, ModuleWork::Step) => Some("a step takes a table: choose it in the menu of a table"),
        (_, ModuleWork::Reader) => Some("it reads a file: choose it in the menu Tools, Modules or in File, Import"),
        (_, ModuleWork::Pipeline) => Some("it takes a track: choose it in the menu of a lane"),
        (_, ModuleWork::Export) => Some("it writes a lane or a table: choose it in the menu of one"),
        (_, ModuleWork::Other | ModuleWork::Unknown(_)) => Some(NO_COMMANDS),
    }
}

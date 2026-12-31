//! Made modules with entries, for the tests of the list and of the menus. None of them runs.

use eventfull_module_api::{ColumnOwned, ShapeOwned};
use eventfull_pipeline_api::{InputPortOwned, PipelineInfoOwned, SamplesTakenOwned, TakesOwned};
use eventfull_step_api::StepModuleDyn;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use sw_modules::{InUse, Listed};

pub use eventfull_module_api::{Effect, EntryOwned, PlaceOwned, RunsOwned};

/// The id of the made module.
pub const MODULE: &str = "org.example.bench";
/// Its name and its id, as a menu shows them.
pub const TITLE: &str = "Bench (org.example.bench)";
/// The id and the name of the decoder of [with_decoder].
pub const DECODER: (&str, &str) = ("decode", "Bench decoder");
/// Why the decoder of [with_decoder] does not start.
pub const NO_START: &str = "the made decoder does not start";

/// The app's own modules and a program called Bench of the app's first steps, which offers `entries`.
///
/// # Panics
///
/// A start of it panics: a menu starts no module.
#[must_use]
pub fn with(entries: Vec<EntryOwned>) -> InUse {
    let mut modules = InUse::own();
    let own = &modules.steps[0];
    let start = || -> Box<dyn StepModuleDyn> { panic!("a menu starts no module") };
    let mut program = Listed::own(shape(own.shape(), entries), own.offers.clone(), start);
    program.is_program = true;
    modules.steps.push(program);
    modules
}

/// The app's own modules alone, which offer no entry: as after the made one was turned off.
#[must_use]
pub fn without() -> InUse {
    InUse::own()
}

/// The app's own modules and a program called Bench with one decoder of any track, which offers `entries`. A start of it is
/// counted in `starts` and fails with [NO_START].
#[must_use]
pub fn with_decoder(entries: Vec<EntryOwned>, starts: Arc<AtomicUsize>) -> InUse {
    let mut modules = InUse::own();
    let any = SamplesTakenOwned { elements: vec![], channels_min: 1, channels_max: 64, unit: None };
    let input = InputPortOwned {
        name: "in".to_owned(),
        label: "Input".to_owned(),
        takes: vec![TakesOwned::AnyEvents, TakesOwned::Samples(any)],
        tracks_min: 1,
        tracks_max: 1,
    };
    let info = PipelineInfoOwned {
        id: DECODER.0.to_owned(),
        label: DECODER.1.to_owned(),
        about: "Decodes a track.".to_owned(),
        menu: "Decoders".to_owned(),
        settings: vec![],
        inputs: vec![input],
        outputs: vec![],
        ports_by_settings: false,
        source: None,
    };
    let shape = shape(modules.steps[0].shape(), entries);
    modules.pipelines.push(Listed::program(shape, vec![info], move || {
        starts.fetch_add(1, Ordering::SeqCst);
        Err(NO_START.into())
    }));
    modules
}

/// The app's own modules and a program called Bench whose `entries` call it; its files lie in `folder`. No program runs: each call
/// is answered by what `says` gives.
///
/// # Panics
///
/// The entries break a rule of the contract, or the folder can't be written.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn with_calls(folder: &std::path::Path, entries: Vec<EntryOwned>, says: impl Fn() -> String + Send + Sync + 'static) -> InUse {
    use eventfull_call_module::api::{CallDoneOwned, CallInfoOwned};
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;

    let mut module = eventfull_call_module::Module::new(MODULE, "Bench", "1.0.0", "MIT");
    for entry in entries {
        if let RunsOwned::Call { name, .. } = &entry.runs {
            let info = CallInfoOwned { name: name.clone(), settings: vec![] };
            module = module.call(info, |_called, _desk| async { eventfull_call_module::done("") });
        }
        module = module.entry(entry);
    }
    let shape = module.shape().expect("the entries keep to the contract");
    let program = folder.join("bench");
    std::fs::write(&program, "no program").expect("written");
    let bytes = shape.to_ww_bytes_owned().expect("it has a wire form");
    std::fs::write(folder.join("bench.shape"), bytes).expect("written");
    let file = eventfull_module_host::read_module(&program).expect("both files read");
    let mut modules = InUse::own();
    let answer = move |_run: sw_modules::CallRun<'_>| Ok(CallDoneOwned { said: says() });
    modules.calls.push(sw_modules::CallModule::program(file, false, answer));
    modules
}

fn shape(own: &ShapeOwned, entries: Vec<EntryOwned>) -> ShapeOwned {
    ShapeOwned {
        module: MODULE.to_owned(),
        label: "Bench".to_owned(),
        entries,
        ..own.clone()
    }
}

/// An entry `id` called `Do <id>`.
#[must_use]
pub fn entry(id: &str, places: Vec<PlaceOwned>, runs: RunsOwned) -> EntryOwned {
    EntryOwned {
        id: id.to_owned(),
        label: format!("Do {id}"),
        help: format!("Does {id}."),
        places,
        group: 0,
        runs,
    }
}

/// The run of the work `name` by the contract `contract`.
#[must_use]
pub fn work(contract: &str, name: &str) -> RunsOwned {
    RunsOwned::Work { contract: contract.to_owned(), name: name.to_owned() }
}

/// The call `name` of the module itself, which states that it does `effect`.
#[must_use]
pub fn a_call(name: &str, effect: Effect) -> RunsOwned {
    RunsOwned::Call { name: name.to_owned(), effect }
}

/// The run of the step that [with] offers first.
#[must_use]
pub fn a_step() -> RunsOwned {
    work(eventfull_step_api::CONTRACT.id, &step())
}

/// The run of the decoder of [with_decoder].
#[must_use]
pub fn a_decoder() -> RunsOwned {
    work(eventfull_pipeline_api::CONTRACT.id, DECODER.0)
}

/// The id of the step that [with] offers first.
#[must_use]
pub fn step() -> String {
    InUse::own().steps[0].offers[0].id.clone()
}

/// The menu of the tables with `columns`, each a name and a unit.
#[must_use]
pub fn on_table(columns: &[(&str, &str)]) -> PlaceOwned {
    let column = |(name, unit): &(&str, &str)| ColumnOwned { name: (*name).to_owned(), unit: (*unit).to_owned() };
    PlaceOwned::Table { columns: columns.iter().map(column).collect() }
}

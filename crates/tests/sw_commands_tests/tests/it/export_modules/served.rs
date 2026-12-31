//! Programs of steps and readers (DATA-14): each is in use once the person allowed it for that, starts for one piece of
//! work, and is ended with it. The programs are real processes.

use super::{ExportsApart, PROGRAM, install};
use crate::Bench;
use eventfull_module_host::{Confinement, Grants, OpenPart, PersonsAct, Relay, Standing, stays_open};
use eventfull_reader_module::api::ReaderModuleDyn;
use eventfull_step_module::api::{InputColumnOwned, InputOwned, RequestOwned, StepModuleDyn};
use eventfull_step_module::tables::{CellsOwned, ColumnOwned, JobErrorOwned, KindOwned, Role, Stored, ValuesOwned};
use eventfull_table_testkit::{read_all, run_step};
use std::collections::BTreeSet;
use std::fmt::Display;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{Data as _, ImporterEntryOwned, ImporterState};
use sw_export_programs::{ProgramRow, StartedBy, Stopping};
use sw_modules::{ReaderModule, StepModule};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_si::Bytes;

const STEPS_PROGRAM: &str = env!("CARGO_BIN_EXE_sw_test_steps");
const READERS_PROGRAM: &str = env!("CARGO_BIN_EXE_sw_test_readers");
const STEPS: &str = "tech.vhrd.test-steps";
const READERS: &str = "tech.vhrd.test-readers";
/// The programs that run at once, and those of them that are not the person's.
const RUNNING_MAX: usize = 8;
const RUNNING_OF_OTHERS_MAX: usize = 4;
/// What the person grants where a test is not about it.
pub(super) const GRANTS: Grants = Grants {
    memory: None,
    temporary_files: None,
    gpu: false,
    network: false,
    openers: BTreeSet::new(),
    unprotected: true,
};

/// A bench with both programs in the person's folder, looked for and not allowed; and where the one of steps lies.
fn installed() -> (Bench, PathBuf) {
    let bench = Bench::on_files_on(Arc::new(ExportsApart(tokio::runtime::Handle::current())));
    let steps = install(&bench, "steps", STEPS_PROGRAM);
    install(&bench, "readers", READERS_PROGRAM);
    bench.commands.use_export_programs(Relay { program: PROGRAM.into(), command: "relay".into() });
    (bench, steps)
}

/// The program of the module `id`.
fn row(bench: &Bench, id: &str) -> ProgramRow {
    let shown = bench.commands.module_programs().programs();
    let is_it = |row: &&ProgramRow| row.module.as_ref().is_ok_and(|(file, _)| file.shape.module == id);
    shown.programs.iter().find(is_it).expect("it is found").clone()
}

/// The person allows the module `id` all it does, with `grants`.
pub(super) fn allow(bench: &Bench, id: &str, grants: Grants) {
    bench.commands.module_programs().allow(PersonsAct::by_the_person(), row(bench, id), grants);
}

/// The module of steps in use, if it is.
fn steps(bench: &Bench) -> Option<StepModule> {
    bench.commands.modules_in_use().steps.into_iter().find(|module| module.id == STEPS)
}

/// The module of readers in use, if it is.
fn readers(bench: &Bench) -> Option<ReaderModule> {
    bench.commands.modules_in_use().readers.into_iter().find(|module| module.id == READERS)
}

/// The module of steps, which the person allowed.
fn allowed_steps() -> (Bench, PathBuf, StepModule) {
    let (bench, program) = installed();
    allow(&bench, STEPS, GRANTS);
    let module = steps(&bench).expect("in use");
    (bench, program, module)
}

/// Nobody stops the work.
fn goes_on() -> Stopping {
    Arc::new(|| false)
}

/// Why nothing started.
fn why<M: ?Sized, E: Display>(started: Result<Box<M>, E>) -> String {
    match started {
        Ok(_) => panic!("it started"),
        Err(error) => error.to_string(),
    }
}

/// What a call says that the program did not answer.
fn unanswered(error: CallError<JobErrorOwned>) -> String {
    match error.into_api() {
        Ok(answer) => panic!("the program answered: {answer:?}"),
        Err(error) => error.to_string(),
    }
}

/// The request of the step `id` for a table of three counts.
fn request(id: &str) -> RequestOwned {
    let column = ColumnOwned {
        name: "counts".to_owned(),
        unit: String::new(),
        role: Role::Measured,
        kind: KindOwned::Number { stored: Stored::F64 },
    };
    let table = InputOwned {
        input: 0,
        name: "Curve".to_owned(),
        columns: vec![InputColumnOwned { need: 0, column }],
        conditions: vec![],
        rows: 3,
    };
    RequestOwned { step: id.to_owned(), tables: vec![table], settings: vec![] }
}

#[tokio::test]
async fn an_allowed_program_of_steps_works_on_a_table() {
    let (bench, _) = installed();
    let own = bench.commands.modules_in_use();
    assert!(
        own.steps.iter().all(|module| !module.is_program),
        "only the app's own before the person allows more"
    );
    assert_eq!(own.waiting.get(), 2, "both wait for the person");

    allow(&bench, STEPS, GRANTS);
    let in_use = bench.commands.modules_in_use();
    assert!(!in_use.steps[0].is_program, "the app's own come first");
    assert_eq!(in_use.waiting.get(), 1);
    assert!(readers(&bench).is_none(), "the other one is not allowed with it");
    let module = steps(&bench).expect("in use");
    assert!(module.is_program);
    assert_eq!((module.label.as_str(), module.offers.len()), ("Test steps", 3));

    let started = module.start_for(StartedBy::Person, goes_on()).expect("it starts");
    let cells = vec![CellsOwned::numbers(vec![1.0, 2.5, 4.0])];
    let made = run_step(&*started, &module.offers[0], &request("double"), &[cells], 2).expect("it runs");
    assert_eq!(made.numbers(0, 0), [2.0, 5.0, 8.0]);
}

#[tokio::test]
async fn an_allowed_program_of_readers_reads_a_file() {
    let (bench, _) = installed();
    assert!(readers(&bench).is_none());
    allow(&bench, READERS, GRANTS);
    let module = readers(&bench).expect("in use");
    let started: Box<dyn ReaderModuleDyn> = module.start().expect("it starts");
    let (found, blocks, _) = read_all(&*started, &module.offers[0], "a.tst", b"TEST\x01\x02\x03", vec![]).expect("it reads");
    assert_eq!(found.parts.len(), 1);
    let cells: Vec<_> = blocks.iter().flat_map(|block| &block.columns).map(|cells| &cells.values).collect();
    assert_eq!(cells, [&ValuesOwned::U8(vec![1, 2, 3])]);
}

/// The stop is asked for before the call: a program that never answers then still answers with the stop.
#[tokio::test]
async fn a_stop_ends_the_wait_for_a_program() {
    let (_bench, _, module) = allowed_steps();
    let is_stopped = Arc::new(AtomicBool::new(false));
    let asked = Arc::clone(&is_stopped);
    let started = module
        .start_for(StartedBy::Other, Arc::new(move || asked.load(Ordering::Acquire)))
        .expect("it starts");
    is_stopped.store(true, Ordering::Release);
    let refused = started.check(&CallContext::local(), request("stuck")).await.expect_err("it never answers");
    let refused = unanswered(refused);
    assert!(refused.contains("stopped"), "{refused}");

    let refused = why(module.start_for(StartedBy::Other, Arc::new(|| true)));
    assert!(refused.contains("stopped"), "nor does one start for what is to stop: {refused}");
}

#[tokio::test]
async fn a_program_that_ends_is_told_by_name_with_its_last_words() {
    let (_bench, _, module) = allowed_steps();
    let started = module.start().expect("it starts");
    let failed = started.check(&CallContext::local(), request("crash")).await.expect_err("it ended");
    let told = unanswered(failed);
    assert!(told.starts_with("Program \"Test steps\": "), "{told}");
    assert!(told.contains("the last word of the step"), "{told}");
}

#[tokio::test]
async fn a_program_changed_since_it_was_allowed_does_not_start_and_says_why() {
    let (bench, program, module) = allowed_steps();
    let mut bytes = std::fs::read(&program).expect("the program");
    bytes.push(0);
    std::fs::remove_file(&program).expect("removed");
    std::fs::write(&program, bytes).expect("another program");
    let refused = why(module.start());
    assert!(refused.starts_with("Program \"Test steps\": "), "{refused}");
    assert!(refused.contains("changed since it was allowed"), "{refused}");

    bench.commands.module_programs().look_again();
    assert!(steps(&bench).is_none(), "the next look takes it out");
    let (_, standing) = row(&bench, STEPS).module.expect("its files read");
    assert!(matches!(standing, Standing::Changed { .. }), "{standing:?}");
}

#[tokio::test]
async fn a_program_forgotten_while_it_is_listed_does_not_start() {
    let (bench, _, module) = allowed_steps();
    bench.commands.module_programs().forget(STEPS.to_owned());
    assert!(steps(&bench).is_none());
    let refused = why(module.start());
    assert!(refused.contains("not allowed"), "a list read before starts nothing: {refused}");
}

#[tokio::test]
async fn a_program_with_the_network_is_marked() {
    for network in [false, true] {
        let (bench, _) = installed();
        allow(&bench, STEPS, Grants { network, ..GRANTS });
        let (file, _) = row(&bench, STEPS).module.expect("its files read");
        // a system may leave some way open whatever is granted: the mark says so then
        let open = stays_open(&Confinement::of(&file, &Grants { network, ..GRANTS }, PathBuf::new(), Bytes::new(0)));
        let is_way_out = |part: &OpenPart| matches!(part, OpenPart::Tcp | OpenPart::Udp | OpenPart::OtherNetwork);
        let has_network = steps(&bench).expect("in use").has_network;
        assert_eq!(has_network, open.iter().any(is_way_out));
        assert!(has_network || !network, "one that was granted it is marked on every system");
    }
}

/// The places are of all contracts together. The person keeps half of them.
#[tokio::test]
async fn programs_that_run_at_once_have_a_limit_and_the_person_has_a_share() {
    let (_bench, _, module) = allowed_steps();
    let start = |by| module.start_for(by, goes_on());
    let mut running = Vec::new();
    for _ in 0..RUNNING_OF_OTHERS_MAX {
        running.push(start(StartedBy::Other).expect("a place"));
    }
    let refused = why(start(StartedBy::Other));
    assert!(refused.contains("too many programs of agents and scripts"), "{refused}");
    for _ in RUNNING_OF_OTHERS_MAX..RUNNING_MAX {
        running.push(start(StartedBy::Person).expect("a place of the person"));
    }
    let refused = why(start(StartedBy::Person));
    assert!(refused.contains("too many programs run already"), "{refused}");
    running.remove(0);
    assert!(start(StartedBy::Other).is_ok(), "a dropped one is ended, and its place is free");
}

#[tokio::test]
async fn a_test_puts_other_modules_in_the_place_of_those_in_use() {
    let (bench, _) = installed();
    let mut none = bench.commands.modules_in_use();
    none.steps.clear();
    bench.commands.use_modules(none);
    assert!(bench.commands.modules_in_use().steps.is_empty());
}

/// The importers of the module of readers, as the window has them and as any caller lists them.
async fn importers(bench: &Bench) -> [Vec<ImporterEntryOwned>; 2] {
    let is_its = |entry: &ImporterEntryOwned| entry.importer.module.as_str() == READERS;
    let shown = bench.commands.importers().into_iter().filter(is_its).collect();
    let page = bench.served.data().importers(&Bench::agent(), None).await.expect("it lists them");
    [shown, page.importers.into_inner().into_iter().filter(is_its).collect()]
}

#[tokio::test]
async fn the_importers_of_a_program_come_and_go_with_it() {
    let (bench, _) = installed();
    let first = bench.commands.modules_revision();
    let [shown, listed] = importers(&bench).await;
    assert!(!shown.is_empty(), "the person sees them before they allow any");
    assert!(shown.iter().chain(&listed).all(|entry| entry.state == ImporterState::Waits));
    assert!(shown.iter().all(|entry| !entry.says_label.is_empty()));
    assert!(listed.iter().all(|entry| entry.says_label.is_empty()), "nobody has looked at its texts yet");

    allow(&bench, READERS, GRANTS);
    let allowed = bench.commands.modules_revision();
    assert_ne!(allowed, first, "the menu hears of it");
    let [shown, listed] = importers(&bench).await;
    assert_eq!(shown, listed, "the menu and the command agree");
    assert!(shown.iter().all(|entry| entry.state == ImporterState::Ready));

    let id = READERS.to_owned();
    bench.commands.module_programs().forget(id);
    assert_ne!(bench.commands.modules_revision(), allowed);
    let [shown, _] = importers(&bench).await;
    assert!(shown.iter().all(|entry| entry.state == ImporterState::Waits), "it waits again");
}

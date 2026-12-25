//! What an older Scopewright let a person allow, before one list held the programs of every contract (DATA-14): it stays
//! allowed as it was, and is no answer to a question nobody asked. And what else says it allows a program, and does not.

use super::{ExportsApart, MODULE, PROGRAM, ended, install, installed, module_folder, row, spectrum, start};
use crate::Bench;
use eventfull_module_host::{Grants, ModuleFile, PersonsAct, Relay, Standing, read_module};
use std::path::Path;
use std::sync::Arc;
use sw_export_programs::Work;
use sw_session_api::JobStateOwned;
use sw_settings::ExportsSettings;
use wire_weaver::shrink_wrap::SerializeShrinkWrapOwned as _;

/// A module of steps, whose program the tests of an older list only list.
const STEPS_PROGRAM: &str = env!("CARGO_BIN_EXE_sw_test_steps");
/// What was allowed in the tests.
const GRANTS: Grants = Grants {
    memory: None,
    temporary_files: None,
    gpu: false,
    network: false,
    unprotected: true,
};

/// A bench whose folders no Scopewright has looked at yet.
fn unread() -> Bench {
    Bench::on_files_on(Arc::new(ExportsApart(tokio::runtime::Handle::current())))
}

/// The list as versions up to 0.37 write it after the person allowed `files` without the network, by hand here so that no
/// change of the code changes it too.
fn older_list(files: &[&ModuleFile]) -> String {
    let mut files = files.to_vec();
    files.sort_by_key(|file| file.shape.module.clone());
    let entry = |file: &ModuleFile| format!("{}  {}\n  network refused\n  unprotected granted\n", file.hash, file.shape.module);
    files.into_iter().map(entry).collect()
}

/// Puts `list` where a Scopewright keeps it in `folder`.
fn write_list(folder: &Path, list: &str) {
    let own = folder.join("export_modules");
    std::fs::create_dir_all(&own).expect("a scratch folder");
    std::fs::write(own.join("allowed.txt"), list).expect("written");
}

/// Starts the use of programs, as the app does after an update.
fn update(bench: &Bench) {
    bench.commands.use_export_programs(Relay { program: PROGRAM.into(), command: "relay".into() });
}

#[tokio::test]
async fn what_was_allowed_before_exports_without_a_second_question() {
    let bench = unread();
    let file = read_module(&install(&bench, "bad", PROGRAM)).expect("its files read");
    let list = older_list(&[&file]);
    write_list(bench.root.path(), &list);
    update(&bench);
    let found = row(&bench);
    assert_eq!((found.not_asked(), found.refusal), (vec![], None));
    assert_eq!(found.module.expect("its files read").1, Standing::Allowed(GRANTS), "with the same grants");

    let what = spectrum(&bench).await;
    let job = start(&bench, &what, "honest", &bench.root.path().join("out")).await.expect("begun");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    let kept = std::fs::read_to_string(bench.root.path().join("export_modules/allowed.txt")).expect("the list");
    assert_eq!(kept, list, "and nobody wrote the list");
}

#[tokio::test]
async fn a_program_of_steps_in_an_older_list_is_asked_about() {
    let bench = unread();
    let file = read_module(&install(&bench, "steps", STEPS_PROGRAM)).expect("its files read");
    write_list(bench.root.path(), &older_list(&[&file]));
    update(&bench);
    assert_eq!(row(&bench).module.expect("its files read").1, Standing::New);
    let in_use = bench.commands.modules_in_use();
    assert!(in_use.steps.iter().all(|module| !module.is_program));
    assert_eq!(in_use.waiting.get(), 1);
}

/// The program says in its shape file that it works on tables too. What was allowed of these very files was exports.
#[tokio::test]
async fn a_program_that_does_more_than_it_was_allowed_for_is_asked_about_anew() {
    let bench = unread();
    let program = install(&bench, "bad", PROGRAM);
    let steps = read_module(&install(&bench, "steps", STEPS_PROGRAM)).expect("its files read");
    std::fs::remove_dir_all(bench.root.path().join("modules/steps")).expect("only its description was needed");
    let mut shape = read_module(&program).expect("its files read").shape;
    shape.serves.extend(steps.shape.serves);
    let mut says = program.clone().into_os_string();
    says.push(".shape");
    std::fs::write(says, shape.to_ww_bytes_owned().expect("it has a wire form")).expect("written");
    let file = read_module(&program).expect("its files read");
    write_list(bench.root.path(), &older_list(&[&file]));
    update(&bench);

    let found = row(&bench);
    assert_eq!(found.not_asked(), [Work::Step]);
    assert!(found.is_in_use(Work::Export) && !found.is_in_use(Work::Step));
    let is_listed = || bench.commands.modules_in_use().steps.iter().any(|module| module.id == MODULE);
    assert!(!is_listed(), "it gets no table before the person says so");

    let works = found.usable();
    bench.commands.module_programs().allow(PersonsAct::by_the_person(), file, GRANTS, works);
    assert!(row(&bench).is_in_use(Work::Step) && row(&bench).is_in_use(Work::Export));
    assert!(is_listed());
}

/// A project's folder and the settings come from others: a program or a list in them is none.
#[tokio::test]
async fn neither_a_projects_folder_nor_a_setting_allows_or_adds_a_program() {
    let (bench, _) = installed().await;
    let (file, _) = row(&bench).module.expect("its files read");
    let project = bench.root.path().join("projects");
    let theirs = project.join("modules").join("theirs");
    std::fs::create_dir_all(&theirs).expect("a scratch folder");
    for entry in std::fs::read_dir(module_folder(&bench)).expect("the program's folder") {
        let from = entry.expect("readable").path();
        std::fs::copy(&from, theirs.join(from.file_name().expect("a file"))).expect("a copy");
    }
    write_list(&project, &older_list(&[&file]));
    let says = serde_json::json!({ "allowed": true, "unprotected": "granted" });
    bench.commands.use_export_settings(&ExportsSettings {
        groups: [(MODULE.to_owned(), says)].into_iter().collect(),
        ..ExportsSettings::default()
    });
    bench.commands.module_programs().look_again();
    assert_eq!(row(&bench).module.expect("its files read").1, Standing::New, "still the one program, and new");
}

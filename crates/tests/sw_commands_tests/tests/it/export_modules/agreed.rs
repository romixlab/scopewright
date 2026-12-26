//! What the person agreed to holds as they saw it: the files of an export, and what a program may do, also while another
//! Scopewright of theirs changes it.

use super::{MODULE, agents_preview, agents_preview_asks, allowed, allowed_with, ended, files, id, row, sorted, start, targets};
use crate::Bench;
use crate::sound::path;
use eventfull_module_host::{AllowList, Grant, Grants, PersonsAct, Standing};
use std::fs::File;
use sw_api::Scopewright as _;
use sw_export_programs::Work;
use sw_session_api::{ExportShown, ExportTargetOwned, Exports as _, JobStateOwned, Session as _, SessionError};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The app's own folder of what is allowed.
const OWN: &str = "export_modules";

#[tokio::test]
async fn a_file_nobody_agreed_to_is_not_written() {
    let (bench, what) = allowed().await;
    let folder = bench.root.path().join("out");
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    assert_eq!(targets(&bench, &what, "pair", &folder).await.expect("told"), ["tones.txt", "tones_2.txt"]);
    let job = start(&bench, &what, "pair", &folder).await.expect("begun");
    let JobStateOwned::Failed { error } = ended(&bench, job).await else {
        panic!("it wrote a file nobody agreed to")
    };
    assert!(error.contains("tones_2.txt"), "{}", error.as_str());
    assert_eq!(files(&folder), Vec::<String>::new());
}

#[tokio::test]
async fn a_file_agreed_to_as_a_new_one_is_not_written_over() {
    let (bench, what) = allowed().await;
    let folder = bench.root.path().join("out");
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let file = |name: &str| path(folder.join(name).to_str().expect("text"));
    let begin = async || {
        let new = |name| ExportTargetOwned { path: file(name), exists: false };
        let files = MaxLen::new(vec![new("tones.txt"), new("tones_2.txt")]).expect("few files");
        let none = MaxLen::new(String::new()).expect("none");
        let session = bench.served.session();
        session
            .exports()
            .start(&Bench::person(), what.clone(), id("pair"), none, file("tones.txt"), files)
            .await
    };
    let job = begin().await.expect("begun");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    assert_eq!(sorted(files(&folder)), ["tones.txt", "tones_2.txt"]);
    let again = begin().await;
    assert!(matches!(again, Err(CallError::Api(SessionError::Exists))), "{again:?}");
}

#[tokio::test]
async fn a_program_allowed_more_by_another_app_starts_after_the_next_look() {
    let (bench, what) = allowed().await;
    assert!(agents_preview(&bench, &what, "honest").await, "as the app knows it");
    let (file, _) = row(&bench).module.expect("it reads");
    let more = Grants { unprotected: true, network: true, ..Grants::default() };
    let mut list = AllowList::default();
    list.allow(PersonsAct::by_the_person(), &file, more).expect("allowed");
    std::fs::write(bench.root.path().join(OWN).join("allowed.txt"), list.to_text()).expect("written by the other app");

    assert!(!agents_preview(&bench, &what, "honest").await, "nobody was asked, so it does not start");
    let (_, standing) = row(&bench).module.expect("it reads");
    assert_eq!(standing, Standing::Allowed(more), "the app looked again");
    agents_preview_asks(&bench, &what).await;
}

/// The turn to change the list, held as another Scopewright that hangs does.
fn held_turn(bench: &Bench) -> File {
    let file = File::options().write(true).open(bench.root.path().join(OWN).join("allowed.lock"));
    let file = file.expect("made by the first change");
    file.try_lock().expect("free");
    file
}

/// What the window tells of the list.
fn notice(bench: &Bench) -> String {
    bench.commands.module_programs().programs().notice.expect("the person is told")
}

/// How the one program stands, whatever the notice.
fn standing(bench: &Bench) -> Standing {
    let shown = bench.commands.module_programs().programs();
    let row = shown.programs.first().expect("the program");
    row.module.clone().expect("it reads").1
}

#[tokio::test]
async fn a_program_is_taken_back_while_another_app_holds_the_list() {
    let grants = Grants { unprotected: true, network: true, ..Grants::default() };
    let (bench, what) = allowed_with(grants).await;
    let turn = held_turn(&bench);
    bench.commands.module_programs().take_back(MODULE.to_owned(), Grant::Network);
    assert_eq!(standing(&bench), Standing::Allowed(Grants { network: false, ..grants }));
    assert!(notice(&bench).starts_with("Taken back"), "{}", notice(&bench));
    bench.commands.module_programs().forget(MODULE.to_owned());
    assert_eq!(standing(&bench), Standing::New);
    let refused = start(&bench, &what, "honest", &bench.root.path().join("out")).await;
    assert!(refused.is_err(), "{refused:?}");
    drop(turn);
}

#[tokio::test]
async fn nothing_is_allowed_while_another_app_holds_the_list() {
    let (bench, _) = allowed().await;
    let (file, before) = row(&bench).module.expect("it reads");
    let turn = held_turn(&bench);
    let more = Grants { unprotected: true, network: true, ..Grants::default() };
    bench
        .commands
        .module_programs()
        .allow(PersonsAct::by_the_person(), file.clone(), more, vec![Work::Export]);
    assert_eq!(standing(&bench), before);
    assert!(notice(&bench).starts_with("Nothing changed"), "{}", notice(&bench));
    drop(turn);
    bench.commands.module_programs().allow(PersonsAct::by_the_person(), file, more, vec![Work::Export]);
    assert_eq!(standing(&bench), Standing::Allowed(more), "in its turn");
}

/// The look at an export hands the program its data, and one that can open connections could send them on.
#[tokio::test]
async fn a_program_with_the_network_gets_no_data_for_a_look() {
    for (network, shown_as) in [(false, ExportShown::Text), (true, ExportShown::HeldBack)] {
        let (bench, what) = allowed_with(Grants { unprotected: true, network, ..Grants::default() }).await;
        let session = bench.served.session();
        let shown = session
            .exports()
            .preview(&Bench::person(), what, id("honest"), MaxLen::default())
            .await
            .expect("a look");
        assert_eq!(shown.shown, shown_as, "with the network: {network}");
        assert_eq!(shown.text.is_empty(), network, "{}", shown.text.as_str());
    }
}

/// A look may end at any time, also one an agent asked for. It must not take away what the person has not read.
#[tokio::test]
async fn why_a_change_was_not_made_is_told_until_the_person_does_something_else() {
    let (bench, _) = allowed().await;
    let (file, _) = row(&bench).module.expect("it reads");
    let programs = bench.commands.module_programs();
    let turn = held_turn(&bench);
    let allow = || programs.allow(PersonsAct::by_the_person(), file.clone(), Grants::default(), vec![Work::Export]);
    allow();
    drop(turn);
    programs.look_again();
    assert!(notice(&bench).starts_with("Nothing changed"), "{}", notice(&bench));
    programs.acted();
    assert_eq!(programs.programs().notice, None);

    let turn = held_turn(&bench);
    allow();
    drop(turn);
    allow();
    assert_eq!(programs.programs().notice, None, "a change that was made leaves none of the one before");
}

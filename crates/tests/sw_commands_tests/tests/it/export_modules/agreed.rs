//! What the person agreed to holds as they saw it: the files of an export, and what a program may do, also while another
//! Scopewright of theirs changes it.

use super::{MODULE, agents_preview, agents_preview_asks, allowed, allowed_with, ended, files, id, row, sorted, start, targets};
use crate::Bench;
use crate::data_tables;
use crate::sound::path;
use eventfull_module_host::{AllowList, Grant, Grants, PersonsAct, Standing};
use std::fs::File;
use sw_api::Scopewright as _;
use sw_exports_api::{ExportShown, ExportTargetOwned, ExportWhatOwned, Exports as _, TableExportOwned};
use sw_session_api::{JobStateOwned, Session as _, SessionError};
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

/// The program names one file as the person is shown them. The table gets more rows, the program names two files as the export
/// runs, and the second came meanwhile.
#[tokio::test]
async fn a_program_that_names_more_files_than_it_showed_writes_none() {
    let (bench, _) = allowed().await;
    let folder = bench.root.path().join("out");
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let person = Bench::person();
    data_tables::fill(&bench, &person, false, &[1.0, 2.0]).await.expect("a table");
    let what = ExportWhatOwned::Table(TableExportOwned { path: data_tables::path() });
    assert_eq!(targets(&bench, &what, "turns", &folder).await.expect("told"), ["tones.txt"]);
    data_tables::fill(&bench, &person, true, &[1.0, 2.0, 3.0]).await.expect("a longer table");
    std::fs::write(folder.join("tones_2.txt"), "kept").expect("written");
    let job = start(&bench, &what, "turns", &folder).await.expect("begun");
    let JobStateOwned::Failed { error } = ended(&bench, job).await else {
        panic!("it wrote a file nobody was shown")
    };
    assert!(error.contains("would also write") && error.contains("tones_2.txt"), "{}", error.as_str());
    assert_eq!(files(&folder), ["tones_2.txt"]);
    assert_eq!(std::fs::read_to_string(folder.join("tones_2.txt")).expect("text"), "kept");
    assert_eq!(targets(&bench, &what, "turns", &folder).await.expect("told"), ["tones.txt", "tones_2.txt"]);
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
    list.allow(PersonsAct::by_the_person(), &file, more.clone()).expect("allowed");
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
    let (bench, what) = allowed_with(grants.clone()).await;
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
    let asked = row(&bench);
    let before = standing(&bench);
    let turn = held_turn(&bench);
    let more = Grants { unprotected: true, network: true, ..Grants::default() };
    bench.commands.module_programs().allow(PersonsAct::by_the_person(), asked.clone(), more.clone());
    assert_eq!(standing(&bench), before);
    assert!(notice(&bench).starts_with("Nothing changed"), "{}", notice(&bench));
    drop(turn);
    bench.commands.module_programs().allow(PersonsAct::by_the_person(), asked, more.clone());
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
    let asked = row(&bench);
    let programs = bench.commands.module_programs();
    let turn = held_turn(&bench);
    let allow = || programs.allow(PersonsAct::by_the_person(), asked.clone(), Grants::default());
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

/// Two Scopewrights of one person: this one did not look since the other changed the list, and the answer is about what this
/// one showed.
#[tokio::test]
async fn an_answer_about_an_older_list_changes_nothing() {
    let grants = Grants { unprotected: true, network: true, ..Grants::default() };
    let less = Grants { network: false, ..grants.clone() };
    let taken: fn(&mut AllowList) = |list| list.take_back(MODULE, &Grant::Network);
    let forgotten: fn(&mut AllowList) = |list| list.forget(MODULE);
    for (change, after) in [(taken, Standing::Allowed(less)), (forgotten, Standing::New)] {
        let (bench, _) = allowed_with(grants.clone()).await;
        let asked = row(&bench);
        let file = bench.root.path().join(OWN).join("allowed.txt");
        let text = std::fs::read_to_string(&file).expect("the list");
        let mut list = AllowList::parse(&text).expect("a list").list;
        change(&mut list);
        std::fs::write(&file, list.to_text()).expect("written by the other app");

        let programs = bench.commands.module_programs();
        programs.allow(PersonsAct::by_the_person(), asked, grants.clone());
        assert!(notice(&bench).contains("Look again"), "{}", notice(&bench));
        assert_eq!(std::fs::read_to_string(&file).expect("the list"), list.to_text(), "nothing is written");
        assert_eq!(standing(&bench), after, "and the window shows the list as it is");

        programs.acted();
        programs.allow(PersonsAct::by_the_person(), row(&bench), grants.clone());
        assert_eq!(standing(&bench), Standing::Allowed(grants.clone()), "asked anew, the answer holds");
    }
}

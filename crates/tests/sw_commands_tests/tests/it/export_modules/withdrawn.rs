//! Programs that Scopewright withdrew (DATA-23): one does not start, one that runs is ended as by a stop, and only a click after
//! the person could read of it allows it again. The keys are made for one test and thrown away.

use super::signed::{another, exported, pair, signature_over, signed};
use super::tracks;
use super::{LOOK_EVERY, MODULE, NEVER, allowed, ended, files, row, spectrum, start};
use crate::Bench;
use eventfull_module_host::{Grants, PersonsAct, Standing};
use minisign::KeyPair;
use std::collections::BTreeSet;
use std::path::Path;
use std::time::Instant;
use sw_api::Scopewright as _;
use sw_export_programs::{BySignature, ModuleKeys, Signature, WithdrawnTexts, withdraw};
use sw_exports_api::ExportWhatOwned;
use sw_session_api::{JobId, JobInfoOwned, JobStateOwned, Jobs as _, Session as _};

const REASON: &str = "It writes past the end of a table.";
const NOTHING: Grants = Grants {
    memory: None,
    temporary_files: None,
    gpu: false,
    network: false,
    openers: BTreeSet::new(),
    unprotected: true,
};

/// The first list, which names `program`.
fn naming(program: &Path) -> String {
    withdraw(None, &[program.to_owned()], ("2026-12-31", REASON)).expect("a list")
}

/// Gives `bench` the list `list` signed by `key`, as an update check does.
fn refresh(bench: &Bench, list: &str, key: &KeyPair) {
    let signature = signature_over(list, key);
    bench.commands.module_programs().refresh_withdrawn(WithdrawnTexts { list, signature: &signature });
}

fn allow_by_hand(bench: &Bench) {
    bench.commands.module_programs().allow(PersonsAct::by_the_person(), row(bench), NOTHING);
}

/// Waits until `is_so` says yes of `job`, which nobody stops yet.
async fn until(bench: &Bench, job: JobId, is_so: impl Fn(&JobInfoOwned) -> bool) {
    let begun = Instant::now();
    while begun.elapsed() < NEVER {
        let info = bench.served.session().jobs().one(&Bench::person(), job).await.expect("listed");
        assert_eq!(info.state, JobStateOwned::Running, "nobody stops it yet");
        if is_so(&info) {
            return;
        }
        tokio::time::sleep(LOOK_EVERY).await;
    }
    panic!("the program did not begin within {NEVER:?}");
}

/// An export into `folder` by a format that never answers, once a part of the file is written.
async fn stuck(bench: &Bench, what: &ExportWhatOwned, folder: &Path) -> JobId {
    let job = start(bench, what, "stuck", folder).await.expect("begun");
    until(bench, job, |_info| !files(folder).is_empty()).await;
    job
}

#[tokio::test]
async fn a_withdrawn_program_starts_nowhere_and_a_click_after_that_allows_it_by_hand() {
    let (bench, program, release, keys) = signed();
    let other = another(&bench, &keys);
    let what = spectrum(&bench).await;
    let there = spectrum(&other).await;
    assert_eq!(exported(&bench, &what).await, Some(JobStateOwned::Done));
    let news = |bench: &Bench| bench.commands.module_programs().take_news();
    news(&bench);

    refresh(&bench, &naming(&program), &release);
    let withdrawn = row(&bench);
    assert_eq!(
        (&withdrawn.module.as_ref().expect("it reads").1, &withdrawn.signature),
        (&Standing::New, &Signature::Fits(BySignature::Withdrawn))
    );
    assert!(withdrawn.is_barred());
    let told = news(&bench);
    assert!(
        matches!(told.as_slice(), [line] if line.contains(REASON) && line.contains("no longer starts")),
        "{told:?}"
    );
    assert_ne!(exported(&bench, &what).await, Some(JobStateOwned::Done));
    assert_ne!(exported(&other, &there).await, Some(JobStateOwned::Done), "the other one did not look since");
    bench.commands.module_programs().look_again();
    assert_eq!(news(&bench), Vec::<String>::new(), "told once");

    allow_by_hand(&bench);
    let by_hand = row(&bench);
    assert_eq!(by_hand.module.as_ref().expect("it reads").1, Standing::Allowed(NOTHING));
    assert_eq!(by_hand.signature, Signature::Fits(BySignature::Withdrawn), "its signature still allows nothing");
    assert_eq!(exported(&bench, &what).await, Some(JobStateOwned::Done));

    bench.commands.module_programs().forget(MODULE.to_owned());
    assert!(row(&bench).is_barred());
    assert_ne!(exported(&bench, &what).await, Some(JobStateOwned::Done));
}

/// A person who allowed the program before it was withdrawn did not know of that.
#[tokio::test]
async fn an_older_click_is_asked_for_again() {
    let (bench, program, release, _keys) = signed();
    let module = row(&bench).module.expect("it reads").0.shape.module;
    bench.commands.module_programs().turn_off(module);
    allow_by_hand(&bench);
    let before = row(&bench);
    assert_eq!(before.module.as_ref().expect("it reads").1, Standing::Allowed(NOTHING));
    let what = spectrum(&bench).await;
    assert_eq!(exported(&bench, &what).await, Some(JobStateOwned::Done));

    refresh(&bench, &naming(&program), &release);
    let asked = row(&bench);
    assert_eq!(asked.module.as_ref().expect("it reads").1, Standing::New);
    assert_eq!(asked.listed, Some(Standing::Allowed(NOTHING)), "the list still has the answer");
    assert_ne!(exported(&bench, &what).await, Some(JobStateOwned::Done));

    // an answer to the question as it was before the list came
    bench.commands.module_programs().allow(PersonsAct::by_the_person(), before, NOTHING);
    let notice = bench.commands.module_programs().programs().notice;
    assert!(notice.is_some_and(|why| why.contains("Nothing changed")));
    bench.commands.module_programs().acted();
    assert!(row(&bench).is_barred());
    allow_by_hand(&bench);
    assert!(!row(&bench).is_barred());
    assert_eq!(exported(&bench, &what).await, Some(JobStateOwned::Done));
}

#[tokio::test]
async fn an_export_that_runs_is_ended_and_a_knowing_click_lets_the_next_one_run() {
    let (bench, program, release, _keys) = signed();
    let what = spectrum(&bench).await;
    let folder = bench.root.path().join("out");
    let job = stuck(&bench, &what, &folder).await;
    refresh(&bench, &naming(&program), &release);
    assert_eq!(ended(&bench, job).await, JobStateOwned::Cancelled);

    allow_by_hand(&bench);
    let job = stuck(&bench, &what, &folder).await;
    bench.served.session().jobs().cancel(&Bench::person(), job).await.expect("asked to stop");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Cancelled);
}

#[tokio::test]
async fn an_analysis_that_runs_is_ended() {
    let release = pair();
    let keys = ModuleKeys::of(&release.pk.to_base64(), &pair().pk.to_base64()).expect("two public keys");
    let (bench, program, job) = tracks::stuck(keys).await;
    until(&bench, job, |info| info.phase.as_str() == "the program works").await;
    refresh(&bench, &naming(&program), &release);
    assert_eq!(ended(&bench, job).await, JobStateOwned::Cancelled);
}

#[tokio::test]
async fn a_list_that_does_not_count_withdraws_nothing() {
    let (bench, program, _release, _keys) = signed();
    let what = spectrum(&bench).await;
    refresh(&bench, &naming(&program), &pair());
    let state = bench.commands.module_programs().programs().withdrawn;
    assert!(state.number.is_none() && state.notice.is_some_and(|why| why.contains("not Scopewright's")));
    assert!(row(&bench).is_by_signature());
    assert_eq!(exported(&bench, &what).await, Some(JobStateOwned::Done));
}

/// Without a signature and without a list, nothing of this changes what a person allowed.
#[tokio::test]
async fn a_program_that_no_list_names_stays_as_it_was() {
    let (bench, what) = allowed().await;
    let state = bench.commands.module_programs().programs().withdrawn;
    assert_eq!(state, sw_export_programs::WithdrawnState::default());
    assert_eq!(exported(&bench, &what).await, Some(JobStateOwned::Done));
}

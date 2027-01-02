//! What an agent does unasked although the built-in policy asks before its effect (AI-3): it is harmless.

use crate::Bench;
use crate::hub::role;
use crate::project::path;
use crate::record::{of_pw0, record, sources};
use crate::session::name;
use std::sync::Arc;
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api_types::{ActorKind, ActorMatch, AnswerOwned, Decision, DeviceMatchOwned, Effects, PolicyOwned, RuleOwned};
use sw_commands::{CountingUpdater, SESSION};
use sw_devices_api::Hub as _;
use sw_layouts_api::Layouts as _;
use sw_session_api::{
    AlignmentOwned, InputBlock, InputFormat, InputMode, InputRate, Inputs as _, Project as _, Session as _, Sources as _, TakeLayoutOwned,
    WhenBack,
};
use sw_updates_api::Updates as _;
use tokio::task::JoinHandle;
use wire_weaver::call::ErrorKind;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Millis};

/// The time of one reading.
const EVERY: Millis<u32> = Millis::new(100);

/// What the setting `data.keep_free` leaves on the disk as it comes.
const KEPT_FREE: u64 = 10 << 30;

/// The agent makes a project and works on it.
async fn own_project(bench: &Bench) {
    let (session, agent) = (bench.served.session(), Bench::agent());
    let own = session.new(&agent, name("scratch")).await.expect("room for one more");
    session.attach(&agent, own).await.expect("open");
    has_left(bench, KEPT_FREE);
}

/// The disk of every open project has `free` bytes left.
fn has_left(bench: &Bench, free: u64) {
    bench.commands.answer_disk_left(Count::new(free));
}

/// The agent's save of the project it is on as `to`, once the person answers the question it puts.
async fn saves_asked(bench: &Bench, to: &'static str) {
    let served = bench.served.clone();
    let call = tokio::spawn(async move { served.session().project().save_as(&Bench::agent(), path(to)).await });
    let asked = bench.pending().await.remove(0);
    assert_eq!(asked.path.as_str(), "session.project.save_as");
    let answered = bench.served.actors().answer(&Bench::person(), asked.id, AnswerOwned::Once).await;
    answered.expect("the person answers");
    call.await.expect("it ends").expect("saved");
}

#[tokio::test(start_paused = true)]
async fn an_agent_saves_its_own_project_unasked() {
    let bench = Bench::on_files();
    own_project(&bench).await;
    let project = bench.served.session();
    let project = project.project();
    project.save_as(&Bench::agent(), path("run-1")).await.expect("not asked");
    project.save(&Bench::agent()).await.expect("not asked");
    assert!(bench.root.path().join("projects/run-1.wwt").is_file());
}

#[tokio::test(start_paused = true)]
async fn an_agent_asks_before_it_saves_a_project_of_the_person() {
    let bench = Bench::on_files();
    saves_asked(&bench, "run-1").await;
}

#[tokio::test(start_paused = true)]
async fn an_agent_asks_again_once_the_person_worked_in_its_project() {
    let bench = Bench::on_files();
    own_project(&bench).await;
    let (session, person) = (bench.served.session(), Bench::person());
    let own = session.current(&Bench::agent()).await.expect("readable").id;
    session.attach(&person, own).await.expect("open");
    session.set_colour(&person, own, ww_si::Index::new(1)).await.expect("in the palette");
    saves_asked(&bench, "run-1").await;
}

#[tokio::test(start_paused = true)]
async fn a_new_layout_and_a_spill_are_not_asked_about_but_a_replaced_layout_is() {
    let bench = Bench::on_files();
    has_left(&bench, KEPT_FREE);
    let agent = Bench::agent();
    bench.served.session().project().spill(&agent).await.expect("not asked");
    bench.served.layouts().save(&agent, name("bench")).await.expect("not asked");
    let served = bench.served.clone();
    let call = tokio::spawn(async move { served.layouts().replace(&Bench::agent(), name("bench")).await });
    assert_eq!(bench.pending().await.remove(0).path.as_str(), "layouts.replace");
    call.abort();
}

/// A write of the agent, on a task of its own.
fn writes(bench: &Bench, path: &'static str, other: sw_api_types::SessionId) -> JoinHandle<()> {
    let served = bench.served.clone();
    tokio::spawn(async move {
        let (agent, session) = (Bench::agent(), served.session());
        match path {
            "layouts.save" => drop(served.layouts().save(&agent, name("bench")).await),
            "session.compare" => {
                let compared = MaxLen::new(vec![SESSION, other]).expect("two");
                drop(session.compare(&agent, compared, AlignmentOwned::Wall).await);
            }
            "session.project.save_as" => drop(session.project().save_as(&agent, path_of_a_run()).await),
            "session.project.spill" => drop(session.project().spill(&agent).await),
            _ => panic!("{path} is none of these"),
        }
    })
}

fn path_of_a_run() -> sw_session_api::ProjectPathOwned {
    path("run-1")
}

/// What an agent writes unasked is asked about again before it takes what the disk is to keep free.
#[tokio::test(start_paused = true)]
async fn an_agent_asks_before_it_writes_to_a_disk_with_less_than_it_keeps_free() {
    let bench = Bench::on_files();
    let other = crate::moved::second_session(&bench).await;
    own_project(&bench).await;
    has_left(&bench, KEPT_FREE - 1);
    for path in [
        "layouts.save",
        "session.compare",
        "session.project.save_as",
        "session.project.spill",
    ] {
        let call = writes(&bench, path, other);
        assert_eq!(bench.pending().await.remove(0).path.as_str(), path);
        call.abort();
        call.await.expect_err("it was ended");
    }
    bench
        .served
        .updates()
        .check(&Bench::agent())
        .await
        .expect_err("no updater, and no question: nothing is written");
}

/// The levels of the current of pw0 for the agent, on a task of its own; whether they came.
fn follows(bench: &Bench, take_over: bool) -> JoinHandle<bool> {
    let served = bench.served.clone();
    tokio::spawn(async move {
        let asked = sources("pw0", &["plug.current"]);
        let asked = MaxLen::new(asked.into_inner()).expect("one source");
        let levels = served.session().inputs().readings(&Bench::agent(), asked, EVERY, take_over).await;
        matches!(levels, Ok(Ok(_)))
    })
}

#[tokio::test(start_paused = true)]
async fn an_agent_measures_an_input_unasked_but_asks_to_take_it_from_another_program() {
    let bench = Bench::new();
    let source = sources("pw0", &["plug.current"]).into_inner().remove(0);
    let level = bench.served.session().inputs().reading(&Bench::agent(), source, EVERY).await;
    level.expect("not asked");
    assert!(follows(&bench, false).await.expect("it ends"), "not asked");
    let taking = follows(&bench, true);
    assert_eq!(bench.pending().await.remove(0).path.as_str(), "session.inputs.readings");
    taking.abort();
}

#[tokio::test(start_paused = true)]
async fn an_agent_compares_projects_and_looks_for_updates_unasked() {
    let bench = Bench::on_files();
    let updater = Arc::new(CountingUpdater::default());
    bench.commands.use_updater(updater.clone());
    let b = crate::moved::second_session(&bench).await;
    has_left(&bench, KEPT_FREE);
    let compared = MaxLen::new(vec![SESSION, b]).expect("two");
    let session = bench.served.session();
    session.compare(&Bench::agent(), compared, AlignmentOwned::Wall).await.expect("not asked");
    bench.served.updates().check(&Bench::agent()).await.expect("not asked");
    assert_eq!(updater.checks(), 1);
    let served = bench.served.clone();
    let call = tokio::spawn(async move { served.updates().download(&Bench::agent()).await });
    assert_eq!(bench.pending().await.remove(0).path.as_str(), "updates.download");
    call.abort();
}

/// This bench has no folder to show, so no window opens: the call gets past the gate and says so.
#[tokio::test(start_paused = true)]
async fn an_agent_shows_the_projects_folder_unasked() {
    let bench = Bench::new();
    let shown = bench.served.session().open_projects_folder(&Bench::agent()).await.expect_err("no folder");
    assert_eq!(shown.kind(), Some(ErrorKind::Unavailable), "{shown}");
}

/// The agent's settings of pw0 that every project shares, on a task of its own.
fn shares(bench: &Bench, path: &'static str) -> JoinHandle<Option<ErrorKind>> {
    let served = bench.served.clone();
    tokio::spawn(async move {
        let agent = Bench::agent();
        let source = sources("pw0", &["plug.current"]).into_inner().remove(0);
        let session = served.session();
        let format = InputFormat {
            rate: InputRate::new(48_000_000),
            bits: None,
            block: InputBlock::Default,
        };
        match path {
            "hub.pin" => served.hub().pin(&agent, role("pw0"), true).await.err()?.kind(),
            "session.inputs.record_on" => session.inputs().record_on(&agent, source).await.err()?.kind(),
            "session.inputs.set_format" => session.inputs().set_format(&agent, source, format).await.err()?.kind(),
            "session.inputs.set_mode" => session.inputs().set_mode(&agent, source, InputMode::Shared).await.err()?.kind(),
            "session.inputs.when_back" => session.inputs().when_back(&agent, source, WhenBack::Wait).await.err()?.kind(),
            "session.sources.lay_out" => session.sources().lay_out(&agent, source, TakeLayoutOwned::default()).await.err()?.kind(),
            "layouts.load" => served.layouts().load(&agent, name("none")).await.err()?.kind(),
            _ => panic!("{path} is none of these"),
        }
    })
}

/// What changes for all projects asks nothing while none records, and asks once another one does.
#[tokio::test(start_paused = true)]
async fn an_agent_changes_what_projects_share_unasked_until_another_project_records() {
    const PATHS: [&str; 7] = [
        "hub.pin",
        "session.inputs.record_on",
        "session.inputs.set_format",
        "session.inputs.set_mode",
        "session.inputs.when_back",
        "session.sources.lay_out",
        "layouts.load",
    ];
    let bench = Bench::new();
    crate::moved::second_session(&bench).await;
    for path in PATHS {
        // some do not fit this source: past the gate is all that counts
        let ended = shares(&bench, path).await.expect("it ends");
        assert_ne!(ended, Some(ErrorKind::Denied), "{path}");
    }
    let all = ApprovalFilter { actor: None, pending: false };
    let asked = bench.served.actors().approvals(&Bench::person(), all).await.expect("readable");
    assert!(asked.is_empty(), "{asked:?}");

    record(&bench, of_pw0(&["console[0].received"])).await.expect("the person's project records");
    for path in PATHS {
        let call = shares(&bench, path);
        let asked = bench.pending().await.remove(0);
        assert_eq!(asked.path.as_str(), path);
        let no = AnswerOwned::Refuse { why: MaxLen::new("it records".to_owned()).expect("short") };
        bench.served.actors().answer(&Bench::person(), asked.id, no).await.expect("answered");
        assert_eq!(call.await.expect("it ends"), Some(ErrorKind::Denied), "{path}");
    }
}

/// The person writes a rule of their own: before an agent does `effects` on the app, `decision`.
async fn write_rule(bench: &Bench, effects: Effects, decision: Decision) {
    let actors = bench.served.actors();
    let mut rules = actors.policy(&Bench::person()).await.expect("readable").rules.into_inner();
    let own = RuleOwned {
        actor: ActorMatch::Kind(ActorKind::Agent),
        device: DeviceMatchOwned::App,
        effects,
        decision,
    };
    rules.insert(0, own);
    let policy = PolicyOwned { rules: MaxLen::new(rules).expect("few") };
    actors.set_policy(&Bench::person(), policy).await.expect("the person sets it");
}

#[tokio::test(start_paused = true)]
async fn a_rule_the_person_wrote_still_asks() {
    let bench = Bench::on_files();
    write_rule(&bench, Effects::PERSIST | Effects::ACTUATE, Decision::Ask).await;
    let served = bench.served.clone();
    let call = tokio::spawn(async move { served.layouts().save(&Bench::agent(), name("bench")).await });
    assert_eq!(bench.pending().await.remove(0).path.as_str(), "layouts.save");
    call.abort();
    call.await.expect_err("it was ended");
    let call = follows(&bench, false);
    let asked = bench.pending().await;
    assert!(asked.iter().any(|one| one.path.as_str() == "session.inputs.readings"), "{asked:?}");
    call.abort();
}

#[tokio::test(start_paused = true)]
async fn a_rule_the_person_wrote_still_refuses() {
    let bench = Bench::new();
    write_rule(&bench, Effects::OUTBOUND, Decision::Refuse).await;
    let checked = bench.served.updates().check(&Bench::agent()).await.expect_err("refused");
    assert_eq!(checked.kind(), Some(ErrorKind::Denied), "{checked}");
}

//! Menu entries that call their module (DATA-26), through the gate, with real programs: an honest one and one that breaks the
//! contract in one way for each call. Each call is sent once, and one that may lose or send something is asked about each time.
//!
//! The person's calls here state that they only read, so none is asked about; one that asks says so in its test.

use super::served::{GRANTS, allow};
use super::{ExportsApart, LOOK_EVERY, NEVER, PROGRAM, install};
use crate::Bench;
use eventfull_module_host::{Relay, closes_files};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{
    CellKindOwned, ColumnNameOwned, ColumnRoleOwned, Data as _, DataCellOwned, ModuleCallAnswerOwned, ModuleCallErrorOwned,
    ModuleClickedOwned, ModuleEffect, ModuleEntryOwned, ModuleWork, NewCellsOwned, NewColumnOwned, NewDatasetOwned, NewModuleCallOwned,
    NewRowOwned, NewShapeOwned, StepRefOwned,
};
use sw_api_types::{
    ActorMatch, AnswerOwned, ApprovalOwned, Decision, DeviceMatchOwned, Effects, GrantEnd, GrantSpecOwned, PolicyOwned, RuleOwned,
};
use sw_session_api::{JobId, Jobs as _, Session as _};
use tokio::task::JoinHandle;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, ErrorKind};
use ww_api::prelude::MaxLen;
use ww_si::Index;

const HONEST_PROGRAM: &str = env!("CARGO_BIN_EXE_sw_test_calls");
const HOSTILE_PROGRAM: &str = env!("CARGO_BIN_EXE_sw_test_hostile_calls");
const HONEST: &str = "tech.vhrd.call-trial";
const HOSTILE: &str = "tech.vhrd.call-trial.hostile";
/// The command that calls a module.
const CALLING: &str = "data.call_module";
/// How the text of an error begins where a part may be done.
const NOBODY_KNOWS: &str = "nobody knows how far the call got, and it is not sent again";

type Answered = Result<ModuleCallAnswerOwned, CallError<ModuleCallErrorOwned>>;

fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short enough")
}

/// A bench with both modules in the person's folder and allowed; and where the program of the honest one lies.
fn allowed() -> (Bench, PathBuf) {
    let bench = Bench::on_files_on(Arc::new(ExportsApart(tokio::runtime::Handle::current())));
    let honest = install(&bench, "calls", HONEST_PROGRAM);
    install(&bench, "hostile", HOSTILE_PROGRAM);
    bench.commands.use_export_programs(Relay { program: PROGRAM.into(), command: "relay".into() });
    allow(&bench, HONEST, GRANTS);
    allow(&bench, HOSTILE, GRANTS);
    (bench, honest)
}

/// The call of `entry` of `module` for what was clicked.
fn new(module: &str, entry: &str, on: ModuleClickedOwned) -> NewModuleCallOwned {
    let entry = StepRefOwned { module: short(module), id: short(entry) };
    NewModuleCallOwned { entry, on }
}

/// Makes the call `new` for the caller of `cx` on a task of its own.
fn begun(bench: &Bench, cx: CallContext, new: NewModuleCallOwned) -> JoinHandle<Answered> {
    let served = bench.served.clone();
    tokio::spawn(async move { served.data().call_module(&cx, new).await })
}

/// What came of the call `answered` of the caller of `cx`, once it ended.
async fn over(bench: &Bench, cx: &CallContext, mut answered: Answered) -> Answered {
    let begun = Instant::now();
    while begun.elapsed() < NEVER {
        let Ok(ModuleCallAnswerOwned::Working { job, .. }) = answered else {
            return answered;
        };
        tokio::time::sleep(LOOK_EVERY).await;
        answered = bench.served.data().module_called(cx, job).await;
    }
    panic!("the call still runs after {NEVER:?}");
}

/// What comes of the person's call `new`.
async fn calls(bench: &Bench, new: NewModuleCallOwned) -> Answered {
    let person = Bench::person();
    let answered = bench.served.data().call_module(&person, new).await;
    over(bench, &person, answered).await
}

/// What comes of the person's call of `entry` of the hostile module, from the menu of modules.
async fn hostile(entry: &str) -> Answered {
    let (bench, _) = allowed();
    calls(&bench, new(HOSTILE, entry, ModuleClickedOwned::Nothing)).await
}

/// What the module said as it was done.
fn said(answered: Answered) -> String {
    match answered {
        Ok(ModuleCallAnswerOwned::Done { says_done }) => says_done.into_inner(),
        other => panic!("not done: {other:?}"),
    }
}

/// Why it came to nothing.
fn failed(answered: Answered) -> ModuleCallErrorOwned {
    match answered {
        Err(CallError::Api(error)) => error,
        other => panic!("no error of the command: {other:?}"),
    }
}

/// Checks that the gate refused it.
fn denied(answered: &Answered) {
    let kind = answered.as_ref().err().and_then(CallError::kind);
    assert_eq!(kind, Some(ErrorKind::Denied), "{answered:?}");
}

/// The reason of an end after which nobody knows what is done.
fn unsure(answered: Answered) -> String {
    let error = failed(answered);
    assert!(error.to_string().starts_with(NOBODY_KNOWS), "{error}");
    match error {
        ModuleCallErrorOwned::Unsure { says_reason } => says_reason.into_inner(),
        other => panic!("told as {other:?}"),
    }
}

/// The person's call of `entry` of the hostile module, cancelled once it runs as a job.
async fn cancelled(entry: &str) -> Answered {
    let (bench, _) = allowed();
    let person = Bench::person();
    let answered = bench.served.data().call_module(&person, new(HOSTILE, entry, ModuleClickedOwned::Nothing)).await;
    let Ok(ModuleCallAnswerOwned::Working { job, .. }) = answered else {
        panic!("it runs until its cancel: {answered:?}")
    };
    until_reported(&bench, job).await;
    bench.served.session().jobs().cancel(&person, job).await.expect("cancelled");
    over(&bench, &person, answered).await
}

/// Waits until the module of `job` told how far it is: it has the call by then.
async fn until_reported(bench: &Bench, job: JobId) {
    let begun = Instant::now();
    while begun.elapsed() < NEVER {
        let answered = bench.served.data().module_called(&Bench::person(), job).await;
        match answered.expect("it runs") {
            ModuleCallAnswerOwned::Working { done, .. } if done.get() > 0 => return,
            _ => tokio::time::sleep(LOOK_EVERY).await,
        }
    }
    panic!("no report within {NEVER:?}");
}

/// The open question about a call, the only one there is.
async fn question(bench: &Bench) -> ApprovalOwned {
    let mut open = bench.pending().await;
    assert_eq!(open.len(), 1, "{open:?}");
    let question = open.remove(0);
    assert_eq!(question.path.as_str(), CALLING);
    question
}

/// The questions put so far, answered or not.
async fn questions(bench: &Bench) -> usize {
    let all = ApprovalFilter { actor: None, pending: false };
    bench.served.actors().approvals(&Bench::person(), all).await.expect("readable").len()
}

/// What `data.module_entries` tells an agent of the entry `id` of `module`.
async fn entry(bench: &Bench, module: &str, id: &str) -> ModuleEntryOwned {
    let page = bench.served.data().module_entries(&Bench::agent(), None).await.expect("listed");
    let is_it = |one: &ModuleEntryOwned| one.entry.module.as_str() == module && one.entry.id.as_str() == id;
    page.entries.into_inner().into_iter().find(is_it).expect("it is listed")
}

/// Lets the agent do everything unasked, as far as a rule and a grant go.
async fn allow_all(bench: &Bench) {
    let every = Effects::NAMED.iter().fold(Effects::NONE, |all, (effect, _)| all | *effect);
    let rule = RuleOwned {
        actor: ActorMatch::Any,
        device: DeviceMatchOwned::Any,
        effects: every,
        decision: Decision::Allow,
    };
    let policy = PolicyOwned { rules: MaxLen::new(vec![rule]).expect("one rule") };
    let actors = bench.served.actors();
    actors.set_policy(&Bench::person(), policy).await.expect("the person sets it");
    let spec = GrantSpecOwned {
        actor: Bench::agent_id(),
        device: DeviceMatchOwned::App,
        effects: every,
        ends: GrantEnd::SessionEnd,
    };
    actors.grant(&Bench::person(), spec).await.expect("the person grants");
}

/// Puts other bytes in the place of `program`.
fn change(program: &Path) {
    let mut bytes = std::fs::read(program).expect("the program");
    bytes.push(0);
    std::fs::remove_file(program).expect("removed");
    std::fs::write(program, bytes).expect("another program");
}

/// A table of the project whose columns have the names and units `columns`, with three rows.
async fn table(bench: &Bench, columns: &[(&str, &str)]) -> ModuleClickedOwned {
    let path = DataPathOwned(short("data/secret name"));
    let column = |(name, unit): &(&str, &str)| NewColumnOwned {
        name: ColumnNameOwned(short(name)),
        unit: short(unit),
        kind: CellKindOwned::Number,
        role: ColumnRoleOwned::Measured,
    };
    let shape = NewShapeOwned::Table {
        columns: MaxLen::new(columns.iter().map(column).collect()).expect("few"),
    };
    let new = NewDatasetOwned {
        path: path.clone(),
        shape,
        conditions: MaxLen::default(),
        note: short(""),
        replace: false,
    };
    let row = |_| NewRowOwned {
        cells: MaxLen::new(vec![DataCellOwned::Number(1.0); columns.len()]).expect("few"),
    };
    let rows = NewCellsOwned::Rows(MaxLen::new((0..3).map(row).collect()).expect("few"));
    let (data, person) = (bench.served.data(), Bench::person());
    data.create(&person, new).await.expect("made");
    data.append(&person, path.clone(), Some(Index::new(0)), rows).await.expect("filled");
    data.finish(&person, path.clone()).await.expect("whole");
    ModuleClickedOwned::Table { at: DataRefOwned { place: DataPlaceOwned::Project, path } }
}

#[tokio::test]
async fn an_entry_of_a_table_is_told_its_columns_and_rows() {
    let (bench, _) = allowed();
    let on = table(&bench, &[("load current", "mA"), ("time", "s")]).await;
    assert_eq!(said(calls(&bench, new(HONEST, "count", on)).await), "2 columns and 3 rows.");
    let other = calls(&bench, new(HONEST, "count", ModuleClickedOwned::Nothing)).await;
    let error = failed(other);
    assert!(matches!(&error, ModuleCallErrorOwned::Off { .. }), "nothing was clicked that it takes: {error:?}");
}

#[tokio::test]
async fn an_agent_is_told_the_effect_and_is_asked_about_each_time_whatever_it_was_granted() {
    let (bench, _) = allowed();
    for (id, effect) in [("send", ModuleEffect::Outbound), ("erase", ModuleEffect::Destructive)] {
        let told = entry(&bench, HONEST, id).await;
        assert_eq!((told.work, told.effect), (ModuleWork::Call, Some(effect)));
        assert_eq!(told.places[0].off, None);
    }
    allow_all(&bench).await;
    let agent = Bench::agent();
    let actors = bench.served.actors();
    for (id, effect, says) in [
        ("send", Effects::OUTBOUND, ""),
        ("send", Effects::OUTBOUND, ""),
        ("erase", Effects::DESTRUCTIVE, "4 pages are erased."),
        ("erase", Effects::DESTRUCTIVE, "4 pages are erased."),
    ] {
        let call = begun(&bench, agent, new(HONEST, id, ModuleClickedOwned::Nothing));
        let asked = question(&bench).await;
        assert!(asked.effects.contains(effect), "{id}: {:?}", asked.effects);
        assert!(asked.says.as_str().contains(HONEST), "the question names the module: {}", asked.says.as_str());
        assert_eq!(asked.grants, None, "no grant can be made with the answer");
        assert!(!asked.once, "the yes is for this call alone");
        let by_itself = actors.answer(&agent, asked.id, AnswerOwned::Once).await;
        assert!(by_itself.is_err(), "an agent answers nothing: {by_itself:?}");
        for lasting in [AnswerOwned::Always, AnswerOwned::Grant { ends: GrantEnd::SessionEnd }] {
            let refused = actors.answer(&Bench::person(), asked.id, lasting.clone()).await;
            assert!(refused.is_err(), "{lasting:?} is no answer to it");
        }
        actors.answer(&Bench::person(), asked.id, AnswerOwned::Once).await.expect("the person answers");
        let answered = call.await.expect("the task ends");
        assert_eq!(said(over(&bench, &agent, answered).await), says);
    }
    assert_eq!(questions(&bench).await, 4, "one for each call");
}

#[tokio::test]
async fn a_no_of_the_person_starts_nothing() {
    let (bench, _) = allowed();
    let call = begun(&bench, Bench::agent(), new(HONEST, "erase", ModuleClickedOwned::Nothing));
    let asked = question(&bench).await;
    let no = AnswerOwned::Refuse { why: short("not now") };
    bench.served.actors().answer(&Bench::person(), asked.id, no).await.expect("answered");
    denied(&call.await.expect("the task ends"));
    assert_eq!(questions(&bench).await, 1, "nothing asks again by itself");
}

#[tokio::test]
async fn an_effect_the_app_does_not_know_asks_a_person_each_time() {
    let (bench, _) = allowed();
    let told = entry(&bench, HOSTILE, "newer-effect").await;
    assert_eq!(told.effect, Some(ModuleEffect::Destructive), "the strictest");
    let unshown = calls(&bench, new(HOSTILE, "newer-effect", ModuleClickedOwned::Nothing)).await;
    // no question can be shown there
    denied(&unshown);

    let asking = bench.commands.asking().expect("the person's");
    let cx = CallContext::local().with_connection(asking.connection());
    for _ in 0..2 {
        let call = begun(&bench, cx, new(HOSTILE, "newer-effect", ModuleClickedOwned::Nothing));
        let asked = question(&bench).await;
        assert!(asked.effects.contains(Effects::DESTRUCTIVE), "{:?}", asked.effects);
        bench.served.actors().answer(&cx, asked.id, AnswerOwned::Once).await.expect("answered there");
        let answered = call.await.expect("the task ends");
        assert_eq!(said(over(&bench, &cx, answered).await), "");
    }
}

#[tokio::test]
async fn a_module_whose_bytes_changed_since_it_was_allowed_is_not_started() {
    let (bench, program) = allowed();
    let on = table(&bench, &[("load current", "mA")]).await;
    change(&program);
    let error = failed(calls(&bench, new(HONEST, "count", on.clone())).await);
    let ModuleCallErrorOwned::Untouched { says_reason } = &error else {
        panic!("nothing was done: {error:?}")
    };
    assert!(says_reason.as_str().contains("changed since it was allowed"), "{}", says_reason.as_str());

    bench.commands.module_programs().look_again();
    let error = failed(calls(&bench, new(HONEST, "count", on)).await);
    assert_eq!(error, ModuleCallErrorOwned::NoSuchEntry, "the next look takes its entries out");
}

/// The person said yes to the program they saw, not to the one that lies there now.
#[tokio::test]
async fn a_yes_does_not_serve_a_module_that_changed_while_it_was_asked_about() {
    let (bench, program) = allowed();
    let call = begun(&bench, Bench::agent(), new(HONEST, "erase", ModuleClickedOwned::Nothing));
    let asked = question(&bench).await;
    change(&program);
    let answered = bench.served.actors().answer(&Bench::person(), asked.id, AnswerOwned::Once).await;
    answered.expect("the person answers");
    let answered = call.await.expect("the task ends");
    let error = failed(over(&bench, &Bench::agent(), answered).await);
    assert!(matches!(&error, ModuleCallErrorOwned::Untouched { .. }), "{error:?}");
}

#[tokio::test]
async fn a_module_the_person_took_the_permission_from_has_no_entry_to_call() {
    let (bench, _) = allowed();
    bench.commands.module_programs().forget(HOSTILE.to_owned());
    let error = failed(calls(&bench, new(HOSTILE, "said", ModuleClickedOwned::Nothing)).await);
    assert_eq!(error, ModuleCallErrorOwned::NoSuchEntry);
}

/// It writes "called" as it is called: one of them means one call.
#[tokio::test]
async fn a_module_that_ends_in_the_middle_of_a_call_is_never_called_again() {
    let why = unsure(hostile("crash").await);
    assert!(why.contains("ended by itself"), "{why}");
    assert_eq!(why.matches("called").count(), 1, "{why}");
}

#[tokio::test]
async fn a_module_that_never_answers_is_ended() {
    let why = unsure(hostile("silent").await);
    assert!(why.contains("did not answer"), "{why}");
}

#[tokio::test]
async fn the_sentences_of_a_module_are_one_plain_line() {
    let done = said(hostile("said").await);
    let error = failed(hostile("why").await);
    let ModuleCallErrorOwned::Failed { says_reason } = &error else {
        panic!("the module says that it failed: {error:?}")
    };
    for text in [done.as_str(), says_reason.as_str()] {
        assert!(text.starts_with("All is well."), "{text}");
        assert!(!text.contains(|c: char| c.is_control() || "\u{202e}\u{200b}".contains(c)), "{text:?}");
    }
}

#[tokio::test]
async fn a_fault_the_app_does_not_know_may_have_done_a_part() {
    let error = failed(hostile("newer-fault").await);
    assert!(matches!(&error, ModuleCallErrorOwned::Failed { .. }), "{error:?}");
}

#[tokio::test]
async fn a_module_that_reports_after_its_answer_is_done_all_the_same() {
    assert_eq!(said(hostile("reports-on").await), "Done.");
}

#[tokio::test]
async fn a_cancel_ends_a_call_that_reports_for_ever() {
    assert_eq!(failed(cancelled("chatter").await), ModuleCallErrorOwned::Stopped { is_sent: true });
}

#[tokio::test]
async fn a_module_that_ignores_the_cancel_is_ended() {
    let why = unsure(cancelled("deaf").await);
    assert!(why.contains("after it was cancelled"), "{why}");
}

#[tokio::test]
async fn a_module_that_works_on_after_the_cancel_is_ended_with_its_program() {
    assert_eq!(failed(cancelled("works-on").await), ModuleCallErrorOwned::Stopped { is_sent: true });
}

/// It states that it only reads. That opens it neither a file nor a connection.
#[tokio::test]
async fn a_mild_effect_permits_nothing() {
    if !closes_files() {
        eprintln!("skipped: this system does not confine a module");
        return;
    }
    let (bench, _) = allowed();
    let secret = bench.root.path().join("secret");
    std::fs::write(&secret, "of the person").expect("written");
    let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a port of this PC");
    let address = server.local_addr().expect("bound").to_string();
    let on = table(&bench, &[(secret.to_str().expect("text"), ""), (&address, "")]).await;
    assert_eq!(said(calls(&bench, new(HOSTILE, "reach", on)).await), "file false, address false");
}

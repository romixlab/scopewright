//! What the person's undo steps over (DATA-12): the kinds their setting lists stay as they are, nobody else's undo changes, and
//! a refusal names the later change in the way.

use crate::Bench;
use crate::edits::{on, text, time};
use crate::session::refused;
use sw_api::Scopewright as _;
use sw_api::sw_data_api::Data as _;
use sw_api_types::EntryRef;
use sw_session_api::{History as _, Session as _, SessionError, Threads as _};
use sw_settings::project_keys::Base;
use sw_settings::{EditKind, Settings};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

const FOLD: &str = "timeline.fold_lanes";

/// The person's settings from now on: undo steps over `kinds`.
fn step_over(bench: &Bench, kinds: &[EditKind]) {
    let mut settings = Settings::default();
    settings.undo.step_over = kinds.to_vec();
    bench.commands.use_settings(Base::new(settings, &[]));
}

async fn comment(bench: &Bench, cx: &CallContext, words: &str) -> EntryRef {
    let tags = MaxLen::new(Vec::new()).expect("none");
    bench.served.session().threads().comment(cx, on(&[time(10)]), text(words), tags).await.expect("put")
}

async fn comments(bench: &Bench) -> usize {
    let page = bench.served.session().threads().user_items(&Bench::agent(), None, 50).await.expect("readable");
    page.items.len()
}

/// Sets how lanes fold in the project, as the person.
async fn set_fold(bench: &Bench) {
    let set = bench.served.data().set_setting(&Bench::person(), text(FOLD), Some(text("true"))).await;
    set.expect("set");
}

fn folds(bench: &Bench) -> bool {
    bench.commands.own_timeline(bench.commands.focused()).is_some()
}

/// What the person's next undo and redo are about.
fn next(bench: &Bench) -> (Option<String>, Option<String>) {
    let steps = bench.commands.next_steps(bench.commands.focused());
    (steps.undo.map(|step| step.edit.did), steps.redo.map(|step| step.edit.did))
}

#[tokio::test(start_paused = true)]
async fn undo_leaves_the_settings_when_the_person_says_so() {
    let bench = Bench::on_files();
    let (person, session) = (Bench::person(), bench.served.session());
    let history = session.history();
    comment(&bench, &person, "a spike").await;
    set_fold(&bench).await;
    assert_eq!(next(&bench), (Some("set timeline.fold_lanes".to_owned()), None), "nothing is stepped over at first");

    step_over(&bench, &[EditKind::Settings]);
    let steps = bench.commands.next_steps(bench.commands.focused());
    let undo = steps.undo.expect("the comment");
    assert_eq!(undo.edit.did, "add a comment");
    assert_eq!(undo.over.iter().map(|edit| edit.did.as_str()).collect::<Vec<_>>(), ["set timeline.fold_lanes"]);
    history.undo(&person).await.expect("the comment");
    assert_eq!(comments(&bench).await, 0);
    assert!(folds(&bench), "the setting stays");
    assert_eq!(refused(history.undo(&person).await), Some(SessionError::NothingToUndo));
    assert_eq!(next(&bench), (None, Some("add a comment".to_owned())));
    history.redo(&person).await.expect("the comment again");
    assert_eq!(comments(&bench).await, 1);

    step_over(&bench, &[]);
    history.undo(&person).await.expect("the newest in force");
    history.undo(&person).await.expect("the other");
    assert_eq!((comments(&bench).await, folds(&bench)), (0, false));
}

#[tokio::test(start_paused = true)]
async fn an_agents_undo_steps_over_nothing() {
    let bench = Bench::on_files();
    step_over(&bench, &[EditKind::Notes]);
    let (person, agent) = (Bench::person(), Bench::agent());
    let session = bench.served.session();
    let history = session.history();
    comment(&bench, &person, "mine").await;
    comment(&bench, &agent, "the agent's").await;
    history.undo(&agent).await.expect("its own comment");
    assert_eq!(comments(&bench).await, 1);
    assert_eq!(refused(history.undo(&person).await), Some(SessionError::NothingToUndo));
    assert_eq!(comments(&bench).await, 1, "the person's own setting holds for the person");
}

#[tokio::test(start_paused = true)]
async fn a_refusal_names_the_later_change() {
    let bench = Bench::on_files();
    let (person, agent) = (Bench::person(), Bench::agent());
    let session = bench.served.session();
    let mine = comment(&bench, &person, "a spike").await;
    let mine = MaxLen::new(vec![mine]).expect("one");
    session.threads().edit_items(&agent, mine, text("noise")).await.expect("edited");
    let front = bench.commands.focused();
    let made = bench.commands.edits_made(front);
    let Some(SessionError::ChangedSince { entry }) = refused(session.history().undo(&person).await) else {
        panic!("the agent's change stands in the way")
    };
    assert_eq!(bench.commands.edits_made(front), made, "nothing was written");
    let told = bench.commands.edit_told(front, entry).expect("an open session");
    assert_eq!(told.did, "change a comment");
    assert!(told.by.is_some(), "whose it is");
    session.history().revert(&person, entry).await.expect("taken back first");
}

#[tokio::test(start_paused = true)]
async fn undo_steps_over_a_script_as_a_script() {
    let bench = crate::scripts::with_scripts(Bench::on_files());
    let person = Bench::person();
    comment(&bench, &person, "a spike").await;
    crate::scripts::person(&bench).program("read clock").await;
    step_over(&bench, &[EditKind::Notes]);
    assert_eq!(next(&bench).0.as_deref(), Some("write power"), "it is no note");
    step_over(&bench, &[EditKind::Scripts]);
    assert_eq!(next(&bench).0.as_deref(), Some("add a comment"));
}

//! The undo history (DATA-12): the steps of every actor, and a way back or forward to one of the caller's own.

use crate::Bench;
use crate::edits::{on, text, time};
use crate::session::refused;
use sw_api::Scopewright as _;
use sw_api_types::EntryRef;
use sw_session_api::{History as _, Session as _, SessionError, StepInfoOwned, StepStays, StepStop, Threads as _};
use sw_settings::project_keys::Base;
use sw_settings::{EditKind, Settings};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// Puts a comment as the caller of `cx`.
async fn comment(bench: &Bench, cx: &CallContext, words: &str) -> EntryRef {
    let tags = MaxLen::new(Vec::new()).expect("none");
    bench.served.session().threads().comment(cx, on(&[time(10)]), text(words), tags).await.expect("put")
}

async fn comments(bench: &Bench) -> usize {
    let page = bench.served.session().threads().user_items(&Bench::agent(), None, 50).await.expect("readable");
    page.items.len()
}

/// The history as the caller of `cx` reads it, the newest step first.
async fn steps(bench: &Bench, cx: &CallContext) -> Vec<StepInfoOwned> {
    let page = bench.served.session().history().steps(cx, None).await.expect("read");
    assert_eq!((page.left_out.get(), page.next), (0, None), "one page");
    page.steps.into_inner()
}

fn stays(steps: &[StepInfoOwned]) -> Vec<Option<StepStays>> {
    steps.iter().map(|step| step.stays).collect()
}

#[tokio::test(start_paused = true)]
async fn the_history_tells_who_did_what_and_which_steps_stay() {
    let bench = Bench::on_files();
    let (person, agent) = (Bench::person(), Bench::agent());
    comment(&bench, &person, "a spike").await;
    comment(&bench, &agent, "noise").await;

    let seen = steps(&bench, &person).await;
    assert_eq!(seen.iter().map(|step| step.did.as_str()).collect::<Vec<_>>(), ["add a comment", "add a comment"]);
    assert_eq!(seen.iter().map(|step| step.by).collect::<Vec<_>>(), [Bench::agent_id(), Bench::person_id()]);
    assert!(seen.iter().all(|step| step.by_name.is_some() && step.is_in_force));
    assert_eq!(stays(&seen), [Some(StepStays::NotYours), None]);
    assert_eq!(
        seen.iter().map(|step| (step.can_go, step.is_here)).collect::<Vec<_>>(),
        [(false, false), (true, true)]
    );

    let agents = steps(&bench, &agent).await;
    assert_eq!(
        stays(&agents),
        [None, Some(StepStays::NotYours)],
        "an agent reads the same, and its own are the other ones"
    );
    let others = bench.served.session().history().go_to(&agent, Some(agents[1].entry)).await;
    assert!(others.is_err(), "an agent undoes its own steps alone");
    assert_eq!(comments(&bench).await, 2);
}

#[tokio::test(start_paused = true)]
async fn a_step_is_gone_back_to_and_forward_to() {
    let bench = Bench::on_files();
    let (person, agent) = (Bench::person(), Bench::agent());
    for words in ["one", "two", "three"] {
        comment(&bench, &person, words).await;
    }
    comment(&bench, &agent, "the agent's").await;
    let session = bench.served.session();
    let history = session.history();
    let seen = steps(&bench, &person).await;
    let (three, one) = (seen[1].entry, seen[3].entry);

    let went = history.go_to(&person, Some(one)).await.expect("back");
    assert_eq!((went.steps, went.stopped), (Count::new(2), None));
    assert_eq!(comments(&bench).await, 2, "the first, and the agent's");
    let seen = steps(&bench, &person).await;
    assert_eq!(seen.len(), 4, "an undo is no step");
    assert_eq!(seen.iter().map(|step| step.is_in_force).collect::<Vec<_>>(), [true, false, false, true]);
    assert!(seen[3].is_here);
    assert!(seen[1].can_go && seen[2].can_go, "redos lead to both");

    let went = history.go_to(&person, Some(three)).await.expect("forward");
    assert_eq!((went.steps, went.stopped), (Count::new(2), None));
    assert_eq!(comments(&bench).await, 4);
    let went = history.go_to(&person, Some(three)).await.expect("there");
    assert_eq!(went.steps, Count::new(0), "it is there already");

    let went = history.go_to(&person, None).await.expect("before the first");
    assert_eq!(went.steps, Count::new(3));
    assert_eq!(comments(&bench).await, 1, "the agent's stays");
    history.redo(&person).await.expect("redo goes on from there");
    assert_eq!(comments(&bench).await, 2);
}

/// A change made after an undo ends the redo of what was undone before it, also once that change is undone itself.
#[tokio::test(start_paused = true)]
async fn a_step_no_redo_reaches_says_so() {
    let bench = Bench::on_files();
    let person = Bench::person();
    let session = bench.served.session();
    let history = session.history();
    comment(&bench, &person, "one").await;
    history.undo(&person).await.expect("undone");
    comment(&bench, &person, "two").await;
    assert_eq!(stays(&steps(&bench, &person).await), [None, Some(StepStays::NoRedo)]);
    history.undo(&person).await.expect("undone");
    let seen = steps(&bench, &person).await;
    assert_eq!(stays(&seen), [None, Some(StepStays::NoRedo)]);
    assert!(history.go_to(&person, Some(seen[1].entry)).await.is_err());
    assert_eq!(comments(&bench).await, 0, "a way that leads nowhere is not begun");
}

#[tokio::test(start_paused = true)]
async fn a_later_change_of_the_same_stops_the_way() {
    let bench = Bench::on_files();
    let (person, agent) = (Bench::person(), Bench::agent());
    let session = bench.served.session();
    let history = session.history();
    let first = comment(&bench, &person, "a spike").await;
    comment(&bench, &person, "another").await;
    let first = MaxLen::new(vec![first]).expect("one");
    session.threads().edit_items(&agent, first, text("noise")).await.expect("edited");
    let agents = steps(&bench, &person).await[0].entry;

    let went = history.go_to(&person, None).await.expect("a part of the way");
    assert_eq!((went.steps, went.stopped), (Count::new(1), Some(StepStop::ChangedSince { entry: agents })));
    assert_eq!(comments(&bench).await, 1);
    let again = refused(history.go_to(&person, None).await);
    assert_eq!(again, Some(SessionError::ChangedSince { entry: agents }), "not one step is possible");
    history.revert(&person, agents).await.expect("taken back first");
}

#[tokio::test(start_paused = true)]
async fn a_kind_stepped_over_says_so() {
    let bench = Bench::on_files();
    let person = Bench::person();
    comment(&bench, &person, "a spike").await;
    let mut settings = Settings::default();
    settings.undo.step_over = vec![EditKind::Notes];
    bench.commands.use_settings(Base::new(settings, &[]));
    assert_eq!(stays(&steps(&bench, &person).await), [Some(StepStays::SteppedOver)]);
    let went = bench.served.session().history().go_to(&person, None).await.expect("nothing to do");
    assert_eq!((went.steps, comments(&bench).await), (Count::new(0), 1));
}

#[tokio::test(start_paused = true)]
async fn a_long_history_comes_in_pages() {
    let bench = Bench::on_files();
    let person = Bench::person();
    for number in 0..60 {
        comment(&bench, &person, &format!("comment {number}")).await;
    }
    let session = bench.served.session();
    let first = session.history().steps(&person, None).await.expect("read");
    assert_eq!((first.steps.len(), first.left_out.get()), (50, 10));
    let rest = session.history().steps(&person, first.next).await.expect("read");
    assert_eq!((rest.steps.len(), rest.left_out.get(), rest.next), (10, 0, None));
    let all: Vec<EntryRef> = first.steps.iter().chain(rest.steps.iter()).map(|step| step.entry).collect();
    assert_eq!(all.iter().collect::<std::collections::BTreeSet<_>>().len(), 60, "each once");
}

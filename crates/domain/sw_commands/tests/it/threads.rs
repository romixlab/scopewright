//! Comment threads through the gate (MRK-5): an agent starts one and resolves it, a person answers, and an edit of a
//! version read meets a change since.

use crate::Bench;
use crate::changes::Follower;
use crate::edits::{on, text, time};
use crate::session::refused;
use sw_api::Scopewright as _;
use sw_api_types::{LimitError, SessionTime, ThreadState, TimeRange};
use sw_session_api::{ChangeKind, History as _, Session as _, SessionError, ThreadInfoOwned, ThreadQueryOwned, Threads as _};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Index, Nanos};

fn none<T, const MAX: usize>() -> MaxLen<Vec<T>, MAX> {
    MaxLen::new(Vec::new()).expect("none")
}

/// Every thread, as a person reads them.
async fn threads(bench: &Bench, query: ThreadQueryOwned) -> Vec<ThreadInfoOwned> {
    let page = bench.served.session().threads().list(&Bench::person(), query, None, 50).await.expect("readable");
    page.threads.into_inner()
}

#[tokio::test(start_paused = true)]
async fn an_agent_starts_a_thread_a_person_answers_and_the_agent_resolves_it() {
    let bench = Bench::new();
    let session = bench.served.session();
    let (person, agent) = (Bench::person(), Bench::agent());
    let mut follower = Follower::new(&bench).await;
    let range = TimeRange {
        start: SessionTime::new(Nanos::new(5)),
        end: SessionTime::new(Nanos::new(9)),
    };
    let targets = on(&[time(2), sw_api_types::TargetOwned::Range(range)]);
    let tags = MaxLen::new(vec![text("power")]).expect("one");
    let root = session.threads().comment(&agent, targets, text("a brown-out here?"), tags).await.expect("started");
    session.threads().reply(&person, root, text("the load stepped"), None).await.expect("answered");
    session.threads().resolve(&agent, root, true).await.expect("resolved");
    let seen = follower.seen();
    assert_eq!(seen.len(), 3, "each post told: {seen:?}");
    assert!(seen.iter().all(|what| matches!(what, ChangeKind::Entry(_))));

    let resolved = threads(&bench, ThreadQueryOwned { resolved: Some(true), ..Default::default() }).await;
    let [thread] = resolved.as_slice() else {
        panic!("one thread: {resolved:?}")
    };
    assert_eq!((thread.root.id, thread.root.actor), (root, Bench::agent_id()));
    assert_eq!(thread.targets.len(), 2);
    assert_eq!(thread.range.map(|range| range.end), Some(range.end), "over both targets");
    let replies: Vec<_> = thread.replies.iter().map(|reply| (reply.actor, reply.state)).collect();
    assert_eq!(replies, [(Bench::person_id(), None), (Bench::agent_id(), Some(ThreadState::Resolved))]);

    session.threads().resolve(&person, root, false).await.expect("reopened");
    assert!(threads(&bench, ThreadQueryOwned { resolved: Some(true), ..Default::default() }).await.is_empty());
    let blank = session.threads().reply(&person, root, text(" "), None).await;
    assert!(matches!(blank, Err(CallError::Common(_))), "a reply without a state has words: {blank:?}");
}

#[tokio::test(start_paused = true)]
async fn an_edit_of_a_version_read_meets_a_change_since_and_targets_come_and_go() {
    let bench = Bench::new();
    let session = bench.served.session();
    let (person, agent) = (Bench::person(), Bench::agent());
    let root = session
        .threads()
        .comment(&person, on(&[]), text("about the session"), none())
        .await
        .expect("started");
    let read = threads(&bench, ThreadQueryOwned::default()).await[0].root.changed;
    session
        .threads()
        .edit(&agent, root, Some(read), text("about the bench"), none())
        .await
        .expect("as read");
    let stale = session.threads().edit(&person, root, Some(read), text("mine"), none()).await;
    assert_eq!(refused(stale), Some(SessionError::Conflict));

    session.threads().add_targets(&agent, root, None, on(&[time(3), time(4)])).await.expect("two more");
    let thread = threads(&bench, ThreadQueryOwned::default()).await.remove(0);
    assert_eq!((thread.root.text.as_str(), thread.targets.len()), ("about the bench", 2));
    session
        .threads()
        .remove_target(&person, root, Some(thread.root.changed), Index::new(0))
        .await
        .expect("one off");
    assert_eq!(threads(&bench, ThreadQueryOwned::default()).await[0].targets.as_slice(), [Some(time(4))]);
    let past = session.threads().remove_target(&person, root, None, Index::new(5)).await;
    assert!(matches!(past, Err(CallError::Common(_))), "{past:?}");
    let many: Vec<_> = (10..74).map(time).collect();
    let too_many = session.threads().add_targets(&agent, root, None, on(&many)).await;
    assert_eq!(refused(too_many), Some(SessionError::Limit { limit: LimitError::TooMany { max: 64 } }));
    session.history().undo(&person).await.expect("the person's take-off undone");
    assert_eq!(threads(&bench, ThreadQueryOwned::default()).await[0].targets.len(), 2);
}

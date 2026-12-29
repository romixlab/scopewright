//! Comments, markers and what takes them back through the gate (PLAT-8): a person and an agent on one project, its
//! changes told, kept by a save and dropped by a discard.

use crate::Bench;
use crate::changes::Follower;
use crate::project::{at, scratch, wrong_state};
use crate::session::refused;
use sw_api::Scopewright as _;
use sw_api_types::{ActorId, EntryRef, LookupError, MarkerKind, SessionTime, TargetOwned};
use sw_session_api::{
    ChangeKind, History as _, Project as _, Session as _, SessionError, Tapes as _, Threads as _, UserItemInfoOwned, UserItemKindOwned,
};
use sw_view_api::{View as _, ViewError};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// `text` as a text of any length limit.
pub(crate) fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short")
}

fn entries(ids: &[EntryRef]) -> MaxLen<Vec<EntryRef>, 64> {
    MaxLen::new(ids.to_vec()).expect("a few")
}

/// `targets` as a command takes them.
pub(crate) fn on(targets: &[TargetOwned]) -> MaxLen<Vec<TargetOwned>, 64> {
    MaxLen::new(targets.to_vec()).expect("a few")
}

pub(crate) fn time(nanos: i64) -> TargetOwned {
    TargetOwned::Time(SessionTime::new(Nanos::new(nanos)))
}

/// `words` as a comment of `cx`. Its id.
pub(crate) async fn comment(bench: &Bench, cx: &CallContext, words: &str) -> EntryRef {
    let tags = MaxLen::new(Vec::new()).expect("none");
    bench.served.session().threads().comment(cx, on(&[time(10)]), text(words), tags).await.expect("put")
}

/// The comments and markers as an agent reads them.
async fn items(bench: &Bench) -> Vec<UserItemInfoOwned> {
    let page = bench.served.session().threads().user_items(&Bench::agent(), None, 50).await.expect("readable");
    page.items.into_inner()
}

/// What they say, and who put them.
async fn said(bench: &Bench) -> Vec<(String, ActorId)> {
    let said = |item: &UserItemInfoOwned| match &item.what {
        UserItemKindOwned::Comment { text, .. } => text.as_str().to_owned(),
        UserItemKindOwned::Marker { name, .. } => name.as_str().to_owned(),
        UserItemKindOwned::Unknown(_) => panic!("a kind of item this version writes"),
    };
    items(bench).await.iter().map(|item| (said(item), item.actor)).collect()
}

#[tokio::test(start_paused = true)]
async fn a_person_and_an_agent_comment_edit_and_take_back() {
    let bench = Bench::new();
    let session = bench.served.session();
    let (person, agent) = (Bench::person(), Bench::agent());
    let mut follower = Follower::new(&bench).await;
    let mine = comment(&bench, &person, "a spike").await;
    let marked = bench.served.view().mark(&agent, time(20), text("boot"), MarkerKind::Flag).await.expect("put");
    assert_eq!(
        said(&bench).await,
        [("a spike".to_owned(), Bench::person_id()), ("boot".to_owned(), Bench::agent_id())]
    );
    let put: Vec<_> = items(&bench).await.iter().map(|item| ChangeKind::Entry(item.changed)).collect();
    assert_eq!(follower.seen(), put, "each tells the entry that made it");
    assert!(session.tapes().list(&person).await.expect("readable").is_empty(), "no edit opens a tape");
    assert!(session.current(&person).await.expect("the one session").unsaved);

    session.threads().edit_items(&agent, entries(&[mine, marked]), text("noise")).await.expect("both");
    let [ChangeKind::Entry(edit)] = follower.seen()[..] else {
        panic!("one entry for both")
    };
    session.history().revert(&person, edit).await.expect("the agent's edit");
    session.threads().delete_items(&person, entries(&[marked])).await.expect("deleted");
    assert_eq!(said(&bench).await, [("a spike".to_owned(), Bench::person_id())]);
    session.history().undo(&person).await.expect("the delete");
    session.history().redo(&person).await.expect("the delete again");
    session
        .history()
        .undo(&agent)
        .await
        .expect_err("its edit is reverted, its marker deleted by another");
    assert_eq!(said(&bench).await.len(), 1);
    assert_eq!(follower.seen().len(), 4, "every entry made is told, no refused one");
}

#[tokio::test(start_paused = true)]
async fn a_marker_changes_its_kind_in_one_step_that_undo_takes_back() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let marker = bench.served.view().mark(&cx, time(20), text("boot"), MarkerKind::Note).await.expect("put");
    let mut follower = Follower::new(&bench).await;
    session.threads().set_marker_kind(&cx, marker, MarkerKind::Issue).await.expect("changed");
    assert!(matches!(items(&bench).await[0].what, UserItemKindOwned::Marker { kind: MarkerKind::Issue, .. }));
    assert_eq!(follower.seen().len(), 1, "one entry");
    session.history().undo(&cx).await.expect("the change of the kind");
    assert!(matches!(items(&bench).await[0].what, UserItemKindOwned::Marker { kind: MarkerKind::Note, .. }));

    let words = comment(&bench, &cx, "a spike").await;
    let none = session.threads().set_marker_kind(&cx, words, MarkerKind::Flag).await;
    assert_eq!(refused(none), Some(SessionError::Lookup { lookup: LookupError::UnknownEntry }));
}

#[tokio::test(start_paused = true)]
async fn an_edit_that_fits_nothing_is_refused_with_the_reason() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let mut follower = Follower::new(&bench).await;
    assert_eq!(refused(session.history().undo(&cx).await), Some(SessionError::NothingToUndo));
    assert_eq!(refused(session.history().redo(&cx).await), Some(SessionError::NothingToUndo));
    let tags = || MaxLen::new(Vec::new()).expect("none");
    let blank = session.threads().comment(&cx, on(&[time(1)]), text(" "), tags()).await;
    assert!(matches!(blank, Err(CallError::Common(_))), "{blank:?}");
    let blank = bench.served.view().mark(&cx, time(1), text(" "), MarkerKind::Note).await;
    assert!(matches!(blank, Err(CallError::Common(_))), "{blank:?}");
    let none = session.threads().user_items(&cx, None, 0).await;
    assert!(matches!(none, Err(CallError::Common(_))), "{none:?}");
    assert!(follower.seen().is_empty(), "nothing changed");

    let gone = comment(&bench, &cx, "gone").await;
    let put = items(&bench).await[0].changed;
    session.history().undo(&cx).await.expect("taken back");
    let unknown = LookupError::UnknownEntry;
    let reply = session.threads().comment(&cx, on(&[TargetOwned::Entry(gone)]), text("why?"), tags()).await;
    assert_eq!(refused(reply), Some(SessionError::Lookup { lookup: unknown }));
    let marker = bench.served.view().mark(&cx, TargetOwned::Entry(gone), text("here"), MarkerKind::Note).await;
    assert_eq!(refused(marker), Some(ViewError::Lookup { lookup: unknown }));
    assert!(wrong_state(&session.history().revert(&cx, put).await), "taken back already");
}

#[tokio::test(start_paused = true)]
async fn a_save_keeps_the_comments_and_a_discard_drops_the_later_ones() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("bench.wwt");
    let bench = Bench::on_files();
    let session = bench.served.session();
    let cx = Bench::person();
    let first = comment(&bench, &cx, "kept").await;
    session.project().save_as(&cx, at(&file)).await.expect("saved");
    assert!(!session.current(&cx).await.expect("the one session").unsaved);

    comment(&bench, &Bench::agent(), "dropped").await;
    session
        .threads()
        .edit_items(&cx, entries(&[first]), text("edited"))
        .await
        .expect("an item of before the save");
    assert!(wrong_state(&session.project().close(&cx).await), "a close waits for a save");
    session.project().discard_and_close(&cx).await.expect("discarded");
    bench.agent_to_front().await;
    assert!(said(&bench).await.is_empty(), "the new project has none");

    session.open(&cx, at(&file)).await.expect("opened");
    bench.agent_to_front().await;
    assert_eq!(said(&bench).await, [("kept".to_owned(), Bench::person_id())]);
    assert!(!session.current(&cx).await.expect("the one session").unsaved);
}

#[tokio::test(start_paused = true)]
async fn an_untitled_project_with_a_comment_stays_to_be_recovered() {
    for commented in [true, false] {
        let bench = Bench::on_files();
        if commented {
            comment(&bench, &Bench::person(), "do not lose me").await;
        }
        assert!(scratch(&bench).is_empty(), "the untitled project lies in RAM");
        let Bench { commands, served, root, .. } = bench;
        drop((commands, served));
        let untitled = std::fs::read_dir(root.path().join("untitled")).map_or(0, Iterator::count);
        assert_eq!(untitled, usize::from(commented), "spilled to a folder of its own at the end, commented");
        drop(root);
    }
}

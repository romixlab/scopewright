//! A project another process writes opens read-only (PLAT-8): the session reads it and refuses every change.

use crate::edits::{text, time};
use crate::project::at;
use crate::session::cycle;
use crate::{Bench, WALL_ZERO};
use futures_lite::StreamExt;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_data_api::Data as _;
use sw_api_types::{CursorId, MarkerKind, SessionTime};
use sw_session_api::{History as _, Project as _, Session as _, Threads as _};
use sw_view_api::View as _;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// The longest a reader waits for the writer's change: the store's follower wakes on the file's change, or polls.
const FOLLOW_MAX: Duration = Duration::from_secs(10);

#[tokio::test(start_paused = true)]
async fn a_project_another_process_writes_opens_to_read() {
    let writer = Bench::on_files();
    let cx = Bench::person();
    cycle(&writer).await;
    let file = writer.root.path().join("held.wwt");
    writer.served.session().project().save_as(&cx, at(&file)).await.expect("saved");

    let reader = Bench::on_files_at([8; 16], WALL_ZERO);
    let session = reader.served.session();
    let opened = session.open(&cx, at(&file)).await.expect("opened to read, not refused as no project");
    let current = session.current(&cx).await.expect("the opened session");
    assert_eq!((current.id, current.read_only, current.unsaved), (opened, true, false));
    assert_eq!(reader.acts().await.len(), 1, "the writer's act reads");
    let mark = reader.served.view().mark(&cx, time(10), text("here"), MarkerKind::Note).await;
    assert!(matches!(mark, Err(CallError::Denied(_))), "a change is refused: {mark:?}");
    let gone = MaxLen::new(vec![DataPathOwned(MaxLen::new("data/a".to_owned()).expect("a short path"))]).expect("few");
    let removed = reader.served.data().remove(&cx, gone).await;
    assert!(matches!(removed, Err(CallError::Denied(_))), "a change of its data too: {removed:?}");
    reader
        .served
        .view()
        .set_cursor(&cx, CursorId::A, Some(SessionTime::new(Nanos::new(10))))
        .await
        .expect("the view moves");
    session.project().close(&cx).await.expect("a read-only session closes");
    assert!(!session.current(&cx).await.expect("the session left").read_only);
}

#[tokio::test]
async fn a_read_only_session_hears_what_the_writer_adds() {
    let writer = Bench::on_files();
    let cx = Bench::person();
    cycle(&writer).await;
    let file = writer.root.path().join("held.wwt");
    writer.served.session().project().save_as(&cx, at(&file)).await.expect("saved");
    let reader = Bench::on_files_at([8; 16], WALL_ZERO);
    reader.served.session().open(&cx, at(&file)).await.expect("opened to read");
    let ((), mut changes) = reader
        .served
        .session()
        .history()
        .changes(&cx, None)
        .await
        .expect("the stream opens")
        .expect("the feed opens");

    writer
        .served
        .view()
        .mark(&cx, time(10), text("from the writer"), MarkerKind::Note)
        .await
        .expect("put");
    writer.served.session().project().save(&cx).await.expect("saved");
    // the writer opens the run of its markers before it puts one there, and the reader hears of both
    let session = reader.served.session();
    let threads = session.threads();
    let marker = async {
        while let Some(change) = changes.next().await {
            change.expect("a change");
            let items = threads.user_items(&cx, None, 10).await.expect("readable").items;
            if !items.is_empty() {
                return items.len();
            }
        }
        panic!("the feed ended");
    };
    let count = tokio::time::timeout(FOLLOW_MAX, marker).await.expect("the reader hears of the marker");
    assert_eq!(count, 1, "the writer's marker reads");
}

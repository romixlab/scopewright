//! The shared view through the gate: the person moves it, an agent reads it and points, and moves it only while
//! the person follows it.

use crate::Bench;
use futures_lite::StreamExt;
use sw_api::Scopewright as _;
use sw_api_types::{CursorId, SessionTime, TargetOwned, TimeRange};
use sw_view_api::{View as _, ViewError};
use wire_weaver::call::CallError;
use ww_si::Nanos;

fn at(nanos: i64) -> SessionTime {
    SessionTime::new(Nanos::new(nanos))
}

#[tokio::test(start_paused = true)]
async fn the_person_moves_the_view_and_the_agent_sees_it() {
    let bench = Bench::new();
    let view = bench.served.view();
    view.set_cursor(&Bench::person(), CursorId::A, Some(at(1_000)))
        .await
        .expect("the person moves the cursor");
    let range = TimeRange::new(at(0), at(5_000)).expect("a range");
    view.show(&Bench::person(), range, None).await.expect("the person shows a range");

    let seen = view.get(&Bench::agent()).await.expect("the agent reads the view");
    assert_eq!(seen.cursors.a, Some(at(1_000)));
    assert_eq!(seen.visible.range, range);
}

#[tokio::test(start_paused = true)]
async fn an_agent_moves_the_view_only_while_followed() {
    let bench = Bench::new();
    let moved = bench.served.view().set_cursor(&Bench::agent(), CursorId::Playhead, Some(at(7))).await;
    assert!(matches!(moved, Err(CallError::Api(ViewError::NotFollowed))), "{moved:?}");
    let seen = bench.served.view().get(&Bench::person()).await.expect("readable");
    assert_eq!(seen.cursors.playhead, None, "a refused move changes nothing");
}

#[tokio::test(start_paused = true)]
async fn an_agents_pointer_reaches_the_presence_stream() {
    let bench = Bench::new();
    let view = bench.served.view();
    let Ok(((), mut presence)) = view.presence(&Bench::person()).await.expect("the stream opens") else {
        panic!("the presence stream opens")
    };
    let first = presence.next().await.expect("the presence now").expect("an item");
    let actors: Vec<_> = first.actors.iter().map(|entry| entry.actor).collect();
    assert_eq!(actors, vec![Bench::person_id()], "the person is present from the start");

    view.point(&Bench::agent(), Some(TargetOwned::Time(at(42))), None).await.expect("the agent points");
    let next = presence.next().await.expect("the presence again").expect("an item");
    let agent = next.actors.iter().find(|entry| entry.actor == Bench::agent_id()).expect("the agent is present");
    assert_eq!(agent.pointer, Some(TargetOwned::Time(at(42))));
}

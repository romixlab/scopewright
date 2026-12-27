//! What a tour asks of the view, through the gate (SCR-13): the caption, and the wait for the person's Next.

use crate::Bench;
use crate::scripts::text;
use sw_api::Scopewright as _;
use sw_view_api::{CaptionOwned, View as _, ViewError};
use wire_weaver::call::{CallError, ErrorKind};

/// Turns of the runtime a call takes at most until it waits.
const TURNS_MAX: usize = 100;

async fn caption(bench: &Bench) -> Option<CaptionOwned> {
    bench.served.view().captioned(&Bench::person()).await.expect("readable")
}

/// Lets the calls under way go on until the strip shows a caption, or none.
async fn until_shown(bench: &Bench, is_shown: bool) {
    for _ in 0..TURNS_MAX {
        if caption(bench).await.is_some() == is_shown {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("a caption: {is_shown} within {TURNS_MAX} turns");
}

async fn follow_the_agent(bench: &Bench) {
    let followed = bench.served.view().follow(&Bench::person(), Bench::agent_id(), true).await;
    followed.expect("the person follows the agent");
}

/// The bench's agent waits for Next under `said`.
fn waits(bench: &Bench, said: &str) -> tokio::task::JoinHandle<Result<(), CallError<ViewError>>> {
    let (served, said) = (bench.served.clone(), text(said));
    tokio::spawn(async move { served.view().wait_next(&Bench::agent(), said).await })
}

#[tokio::test(start_paused = true)]
async fn a_caption_is_of_who_may_move_the_view() {
    let bench = Bench::new();
    let view = bench.served.view();
    let refused = view.caption(&Bench::agent(), text("Look")).await;
    assert!(matches!(refused, Err(CallError::Api(ViewError::NotFollowed))), "{refused:?}");
    let refused = view.wait_next(&Bench::agent(), text("Look")).await;
    assert!(matches!(refused, Err(CallError::Api(ViewError::NotFollowed))), "{refused:?}");
    assert_eq!(caption(&bench).await, None);

    follow_the_agent(&bench).await;
    view.caption(&Bench::agent(), text("Look")).await.expect("followed");
    let shown = CaptionOwned { text: text("Look"), waits: false, by: Bench::agent_id() };
    assert_eq!(caption(&bench).await, Some(shown));
    view.caption(&Bench::agent(), text("")).await.expect("followed");
    assert_eq!(caption(&bench).await, None, "an empty text takes it away");
}

#[tokio::test(start_paused = true)]
async fn the_person_alone_presses_next_and_one_waits_at_a_time() {
    let bench = Bench::new();
    let view = bench.served.view();
    view.next(&Bench::person()).await.expect("without a wait nothing happens");
    follow_the_agent(&bench).await;
    let call = waits(&bench, "Look, then press Next");
    until_shown(&bench, true).await;
    assert!(caption(&bench).await.is_some_and(|caption| caption.waits));

    let by_agent = view.next(&Bench::agent()).await;
    assert!(matches!(by_agent, Err(CallError::Denied(_))), "{by_agent:?}");
    let second = view.wait_next(&Bench::person(), text("Me too")).await;
    assert_eq!(second.expect_err("another waits").kind(), Some(ErrorKind::Unavailable));
    assert!(!call.is_finished(), "neither ended the wait");

    view.next(&Bench::person()).await.expect("the person's");
    call.await.expect("no panic").expect("Next was pressed");
    assert_eq!(caption(&bench).await, None, "the text goes with the wait");
}

#[tokio::test(start_paused = true)]
async fn a_wait_ends_with_its_call() {
    let bench = Bench::new();
    follow_the_agent(&bench).await;
    let call = waits(&bench, "Look");
    until_shown(&bench, true).await;
    call.abort();
    until_shown(&bench, false).await;
    // and the next may wait
    let call = waits(&bench, "Look again");
    until_shown(&bench, true).await;
    bench.served.view().next(&Bench::person()).await.expect("the person's");
    call.await.expect("no panic").expect("Next was pressed");
}

//! How a link ends: at once, for good, and without telling who tries it later anything.

use crate::kit::{LIFE, Pc, SESSION, as_time_passes, files, patient, until};
use core::time::Duration;
use sw_commands::Sharer as _;
use sw_share::testing::Dialled;
use sw_share_api::{LinkLife, ShareError, ShareId, SharePhase};
use sw_share_guest_api::Seen;
use wire_weaver::call::CallError;
use ww_iroh::{CloseReason, DialError};
use ww_si::{Millis, Secs};

/// What who dials `link` of `pc` is told.
async fn refusal(pc: &Pc, link: &str, first: Option<&[u8]>) -> String {
    match as_time_passes(pc, Dialled::dial(link, first)).await {
        Ok(_) => "let in".to_owned(),
        Err(error) => format!("{error:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_an_ended_and_an_expired_link_give_the_same_answer() {
    let pc = Pc::within(patient());
    let (_, wrong) = pc.link().await;
    let (ended, ended_link) = pc.link_of(LinkLife::UntilEnded, false).await;
    let (expired, expired_link) = pc.link_of(LinkLife::For { time: Secs::new(60) }, false).await;
    pc.shares.end(ended).expect("ended");
    pc.time.advance(Duration::from_secs(60));
    until("it expired", || pc.share(expired).phase == SharePhase::Expired).await;

    let refused = format!("{:?}", DialError::Closed(CloseReason::Refused));
    assert_eq!(refusal(&pc, &wrong, Some(&[7; 32])).await, refused, "a secret that is wrong");
    assert_eq!(refusal(&pc, &wrong, Some(&[])).await, refused, "none at all");
    assert_eq!(refusal(&pc, &ended_link, None).await, refused);
    assert_eq!(refusal(&pc, &expired_link, None).await, refused);
    // and one the person refused
    let (share, link) = pc.link().await;
    let guest = Dialled::dial(&link, None).await.expect("may ask");
    let (answer, ()) = tokio::join!(guest.knock("Eve"), async {
        let asking = pc.asking(share, "Eve").await;
        pc.shares.answer(share, asking.id, false).expect("refused");
    });
    assert!(answer.is_err(), "{answer:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn ending_a_guest_cuts_it_at_once_and_nobody_else() {
    let pc = Pc::new();
    let (share, link) = pc.link().await;
    let (ada, bob) = (pc.guest((share, &link), "Ada").await, pc.guest((share, &link), "Bob").await);
    let seen = files(&ada).await.seen;
    let id = pc.share(share).guests.iter().find(|guest| guest.name.as_str() == "Ada").expect("listed").id;
    // a call that waits for a change is cut too
    let (waiting, ()) = tokio::join!(ada.files(seen, Millis::new(20_000)), async {
        pc.shares.end_guest(share, id).expect("ended");
    });
    assert!(waiting.is_err(), "{waiting:?}");
    assert_eq!(ada.closed().await, Some(CloseReason::Ended));
    files(&bob).await;
    assert_eq!(pc.share(share).guests.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn ending_a_link_or_all_cuts_every_guest_at_once() {
    let pc = Pc::new();
    let ((first, link), (second, other)) = (pc.link().await, pc.link().await);
    let ada = pc.guest((first, &link), "Ada").await;
    let bob = pc.guest((second, &other), "Bob").await;
    pc.shares.end(first).expect("ended");
    assert_eq!(ada.closed().await, Some(CloseReason::Ended));
    assert!(ada.files(Seen::default(), Millis::new(0)).await.is_err());
    files(&bob).await;
    pc.shares.end_all();
    assert_eq!(bob.closed().await, Some(CloseReason::Ended));
    let phases: Vec<_> = pc.list().shares.iter().map(|share| share.phase).collect();
    assert_eq!(phases, [SharePhase::Ended, SharePhase::Ended]);
    let again = pc.shares.end(first);
    assert!(matches!(again, Err(CallError::Api(ShareError::Ended))), "{again:?}");
    assert!(pc.shares.link(first).is_err(), "its text is gone");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_ends_in_time_by_whichever_clock_comes_first() {
    let pc = Pc::new();
    let (share, link) = pc.link().await;
    let guest = pc.guest((share, &link), "Ada").await;
    // the PC slept, and its clock is set back: neither gives the link more time
    pc.time.sleep_through(LIFE);
    until("it expired in its sleep", || pc.share(share).phase == SharePhase::Expired).await;
    assert_eq!(guest.closed().await, Some(CloseReason::Ended));
    let (share, _) = pc.link().await;
    pc.time.set_back(10 * LIFE);
    pc.time.advance(LIFE);
    until("it expired", || pc.share(share).phase == SharePhase::Expired).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_ends_with_its_project_unless_it_is_kept() {
    let pc = Pc::new();
    let ((share, _), (kept, _)) = (pc.link().await, pc.link_of(LinkLife::UntilEnded, true).await);
    pc.shares.closed(SESSION);
    assert_eq!(pc.share(share).phase, SharePhase::Ended);
    assert_eq!((pc.share(kept).phase, pc.share(kept).session), (SharePhase::Live, None));
}

/// Lets the app of `pc` exit, off the test's runtime as the app does.
async fn exit(pc: &Pc) {
    let shares = std::sync::Arc::clone(&pc.shares);
    tokio::task::spawn_blocking(move || shares.exit()).await.expect("it exits");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_kept_link_opens_after_a_restart_and_any_other_does_not() {
    let pc = Pc::new();
    let ((share, _), (kept, link)) = (pc.link().await, pc.link_of(LinkLife::For { time: Secs::new(3_600) }, true).await);
    let guest = pc.guest((share, &pc.text(share)), "Ada").await;
    exit(&pc).await;
    assert!(guest.closed().await.is_some(), "the exit cuts the guests");
    assert_eq!(pc.share(kept).phase, SharePhase::Live, "kept for the next start");

    pc.time.sleep_through(Duration::from_secs(600));
    let again = pc.again().await;
    until("the kept link is back", || again.list().shares.len() == 1).await;
    let back: ShareId = again.list().shares[0].id;
    assert_eq!(again.text(back), link, "the link is what it was");
    assert_eq!(again.share(back).left, Some(Secs::new(3_000)), "the time went on");
    again.guest((back, &link), "Bob").await;
    again.shares.end(back).expect("ended");
    let files = std::fs::read_dir(again.root.path().join("app/shares")).expect("the folder");
    let left: Vec<_> = files
        .map(|file| file.expect("an entry").path())
        .filter(|file| file.extension().is_some_and(|e| e == "json"))
        .collect();
    assert!(left.is_empty(), "nothing of it is kept: {left:?}");
}

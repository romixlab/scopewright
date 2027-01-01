//! The link of another PC opened here, both ends run by the app's own code.

use crate::kit::{Pc, as_time_passes, patient, until};
use core::num::NonZeroUsize;
use sw_commands::Sharer as _;
use sw_settings::{Bytes, ShareSettings};
use sw_share_api::{JoinId, JoinStateOwned, LinkTextOwned, ShareError};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

fn text(link: &str) -> LinkTextOwned {
    LinkTextOwned(MaxLen::new(link.to_owned()).expect("short"))
}

fn state(pc: &Pc, join: JoinId) -> JoinStateOwned {
    pc.list()
        .joins
        .iter()
        .find(|other| other.id == join)
        .map(|join| join.state.clone())
        .expect("it is listed")
}

/// The caches of the projects opened on `pc`.
fn caches(pc: &Pc) -> usize {
    std::fs::read_dir(sw_paths::Folders::under(pc.root.path().join("app")).opened_links()).map_or(0, Iterator::count)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_waits_for_the_yes_opens_and_learns_that_it_ended() {
    let (owner, guest) = (Pc::new(), Pc::new());
    let (share, link) = owner.link().await;
    let join = guest.shares.join(&text(&link), "Ada").expect("a link");
    let asking = owner.asking(share, "Ada").await;
    until("it waits", || state(&guest, join) == JoinStateOwned::WaitsForYes).await;
    assert!(guest.shares.shown(join).is_err(), "nothing to show yet");
    owner.shares.answer(share, asking.id, true).expect("let in");
    until("it is ready", || state(&guest, join) == JoinStateOwned::Ready).await;

    let shown = guest.shares.shown(join).expect("ready");
    assert_eq!(shown.title, "bench");
    assert!(!shown.project.exists(), "nothing lies where the project is shown");
    owner.shares.end(share).expect("ended");
    until("it learns of the end", || state(&guest, join) == JoinStateOwned::EndedByOwner).await;

    drop(shown);
    assert_eq!(guest.shares.leave(join).expect("left"), None);
    assert!(guest.list().joins.is_empty());
    until("its cache is gone", || caches(&guest) == 0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_opens_however_little_a_read_may_bring() {
    let owner = Pc::within(ShareSettings {
        ranges_max: NonZeroUsize::MIN,
        answer_max: Bytes::new(1),
        ..patient()
    });
    let guest = Pc::new();
    let (share, link) = owner.link().await;
    let join = guest.shares.join(&text(&link), "Ada").expect("a link");
    let asking = owner.asking(share, "Ada").await;
    owner.shares.answer(share, asking.id, true).expect("let in");
    until("it is ready", || state(&guest, join) == JoinStateOwned::Ready).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_says_refused_whatever_the_reason() {
    let (owner, guest) = (Pc::within(patient()), Pc::new());
    let ((ended, ended_link), (share, link)) = (owner.link().await, owner.link().await);
    owner.shares.end(ended).expect("ended");
    let late = guest.shares.join(&text(&ended_link), "Ada").expect("a link");
    as_time_passes(&owner, until("the ended link refuses", || state(&guest, late) == JoinStateOwned::Refused)).await;
    let refused = guest.shares.join(&text(&link), "Ada").expect("a link");
    let asking = owner.asking(share, "Ada").await;
    owner.shares.answer(share, asking.id, false).expect("refused");
    until("the owner's no refuses", || state(&guest, refused) == JoinStateOwned::Refused).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_no_link_is_not_dialled_and_not_repeated() {
    let pc = Pc::new();
    let (_, link) = pc.link().await;
    let cut = &link[..link.len() - 3];
    for wrong in ["", "https://example.com/s#AAAA", cut] {
        let refused = pc.shares.join(&text(wrong), "Ada");
        assert!(matches!(refused, Err(CallError::Api(ShareError::NotALink))), "{wrong}");
    }
    let nameless = pc.shares.join(&text(&link), " ");
    assert!(matches!(nameless, Err(CallError::Api(ShareError::BadName))), "{nameless:?}");
    assert!(pc.list().joins.is_empty());
}

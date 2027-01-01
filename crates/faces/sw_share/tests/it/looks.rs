//! Who looks where (SHR-3): the newest look of each, between the owner and the guests, and nothing of one who may not look.

use crate::kit::{Pc, SESSION, as_time_passes, until};
use core::time::Duration;
use sw_api_types::SessionId;
use sw_commands::{LinkEnd, Look, Onlooker, Pointed, Sharer as _, Tick, TrackId};
use sw_share::testing::Dialled;
use sw_share_api::{JoinStateOwned, LinkTextOwned, ShareId};
use sw_share_guest_api::{GuestError, Lane, LookOwned, PeopleMark, PeopleNowOwned, Stretch};
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};

/// The session that shows the project at the guest's end.
const SHOWN: SessionId = SessionId(7);
/// The time between two looks that no flood is made of.
const PAUSE: Duration = Duration::from_millis(50);

/// A pointer at `at`, as the app tells it.
fn at(at: i64) -> Look {
    Look {
        pointer: Some(Pointed { at: Tick(at), lane: Some(TrackId(3)) }),
        ..Look::default()
    }
}

/// The same as a guest sends it.
fn wire(at: i64) -> LookOwned {
    LookOwned {
        pointer: Some(sw_share_guest_api::Pointed { at: Nanos::new(at), lane: Some(Lane(3)) }),
        picked: None,
        shown: None,
    }
}

/// Where the pointer of `name` is, as `pc` shows it beside `session`.
fn pointer(pc: &Pc, session: SessionId, name: &str) -> Option<i64> {
    let onlookers = pc.shares.onlookers(session);
    let onlooker = onlookers.iter().find(|onlooker| onlooker.name == name)?;
    onlooker.look.pointer.map(|pointed| pointed.at.0)
}

/// Who `guest` sees now; a moment of the test passes before, so that it is no flood.
async fn people(pc: &Pc, guest: &Dialled) -> PeopleNowOwned {
    pc.time.advance(PAUSE);
    guest.people(PeopleMark::default(), Millis::new(0)).await.expect("it is let in")
}

fn names(people: &PeopleNowOwned) -> Vec<String> {
    people.people.iter().map(|person| person.name.to_string()).collect()
}

/// A second PC that opened the project of `owner` as `name`.
async fn second(owner: &Pc, (share, link): (ShareId, &str), name: &str) -> Pc {
    let guest = Pc::new();
    let text = LinkTextOwned(MaxLen::new(link.to_owned()).expect("short"));
    let join = guest.shares.join(&text, name).expect("a link");
    let asking = owner.asking(share, name).await;
    owner.shares.answer(share, asking.id, true).expect("let in");
    until("it is ready", || guest.list().joins.iter().any(|join| join.state == JoinStateOwned::Ready)).await;
    assert!(guest.shares.opened(join, SHOWN));
    guest
}

#[tokio::test(flavor = "multi_thread")]
async fn both_ends_see_where_the_other_looks_and_a_guest_the_owner_ended_is_gone() {
    let owner = Pc::new();
    let (share, link) = owner.link().await;
    let guest = second(&owner, (share, &link), "Ada").await;

    guest.shares.look(SHOWN, &at(10));
    as_time_passes(&owner, until("the owner sees Ada", || pointer(&owner, SESSION, "Ada") == Some(10))).await;
    owner.shares.look(SESSION, &at(20));
    as_time_passes(&owner, until("Ada sees the owner", || pointer(&guest, SHOWN, "Owner") == Some(20))).await;
    let Some(Onlooker { id, look, .. }) = owner.shares.onlookers(SESSION).pop() else {
        panic!("Ada looks")
    };
    assert!(matches!(id.link, LinkEnd::Own(own) if own == share));
    assert_eq!(look, at(10));
    assert!(owner.shares.onlookers(SHOWN).is_empty(), "another session has nobody");

    let ada = owner.share(share).guests.iter().next().expect("listed").id;
    owner.shares.end_guest(share, ada).expect("ended");
    assert!(owner.shares.onlookers(SESSION).is_empty(), "gone in the same moment");
    as_time_passes(&owner, until("Ada sees nobody", || guest.shares.onlookers(SHOWN).is_empty())).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_newest_look_arrives_and_no_queue_of_old_ones() {
    let owner = Pc::new();
    let (share, link) = owner.link().await;
    let guest = second(&owner, (share, &link), "Ada").await;
    for n in 1..=10_000 {
        guest.shares.look(SHOWN, &at(n));
    }
    as_time_passes(&owner, until("the newest", || pointer(&owner, SESSION, "Ada") == Some(10_000))).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flood_of_looks_is_cut_and_the_reads_go_on() {
    let pc = Pc::new();
    let (share, link) = pc.link().await;
    let ada = pc.guest((share, &link), "Ada").await;
    let mut taken = 0;
    for n in 0..100 {
        match ada.look(wire(n)).await {
            Ok(()) => taken += 1,
            Err(why) => assert_eq!(why, Ok(GuestError::Busy)),
        }
    }
    assert_eq!(taken, 5, "the time stands still: only what may come at once");
    assert_eq!(pointer(&pc, SESSION, "Ada"), Some(4), "and the last one taken counts");
    crate::kit::files(&ada).await;
    pc.time.advance(Duration::from_secs(1));
    ada.look(wire(7)).await.expect("it may again");
    assert_eq!(pointer(&pc, SESSION, "Ada"), Some(7));

    let mut asked = 0;
    for _ in 0..100 {
        asked += u32::from(ada.people(PeopleMark::default(), Millis::new(0)).await.is_ok());
    }
    assert_eq!(asked, 5, "asking is held to the same");
}

#[tokio::test(flavor = "multi_thread")]
async fn guests_see_each_other_only_while_the_link_lets_them() {
    let pc = Pc::new();
    let (share, link) = pc.link().await;
    let (ada, bob) = (pc.guest((share, &link), "Ada").await, pc.guest((share, &link), "Bob").await);
    ada.look(wire(1)).await.expect("taken");
    pc.shares.look(SESSION, &at(2));
    let seen = people(&pc, &bob).await;
    assert_eq!(names(&seen), ["Owner", "Ada"]);
    assert_eq!(names(&people(&pc, &ada).await), ["Owner"], "nobody sees oneself");

    // one who waits learns of the switch at once
    pc.time.advance(PAUSE);
    let (alone, ()) = tokio::join!(bob.people(seen.mark, Millis::new(20_000)), async {
        pc.shares.set_together(share, false).expect("it lives");
    });
    assert_eq!(names(&alone.expect("let in")), ["Owner"]);
    assert!(!pc.share(share).together);
    assert_eq!(pointer(&pc, SESSION, "Ada"), Some(1), "the owner sees all of them");
    pc.shares.set_together(share, true).expect("it lives");
    assert_eq!(names(&people(&pc, &bob).await), ["Owner", "Ada"]);

    let id = pc.share(share).guests.iter().find(|guest| guest.name.as_str() == "Ada").expect("listed").id;
    pc.shares.end_guest(share, id).expect("ended");
    assert_eq!(names(&people(&pc, &bob).await), ["Owner"], "a guest the owner ended leaves no cursor");
}

#[tokio::test(flavor = "multi_thread")]
async fn who_is_not_let_in_tells_and_learns_nothing() {
    let pc = Pc::new();
    let (share, link) = pc.link().await;
    let eve = Dialled::dial(&link, None).await.expect("may ask");
    let refused = Ok(GuestError::NotLetIn);
    assert_eq!(eve.look(wire(1)).await, Err(refused.clone()));
    assert_eq!(eve.people(PeopleMark::default(), Millis::new(0)).await.expect_err("not let in"), refused);
    let knock = eve.knock("Eve");
    let asks = async {
        pc.asking(share, "Eve").await;
        assert_eq!(eve.look(wire(1)).await, Err(refused.clone()), "asking is not yet being let in");
        let asking = pc.asking(share, "Eve").await;
        pc.shares.answer(share, asking.id, true).expect("let in");
    };
    tokio::join!(knock, asks).0.expect("let in");
    assert!(pc.shares.onlookers(SESSION).is_empty(), "nothing of before was kept");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_look_that_runs_backward_is_refused() {
    let pc = Pc::new();
    let (share, link) = pc.link().await;
    let ada = pc.guest((share, &link), "Ada").await;
    let backward = LookOwned {
        shown: Some(Stretch { start: Nanos::new(2), end: Nanos::new(1) }),
        ..wire(1)
    };
    assert_eq!(ada.look(backward).await, Err(Ok(GuestError::BadLook)));
    assert!(pc.shares.onlookers(SESSION).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_kept_link_remembers_that_its_guests_do_not_see_each_other() {
    let pc = Pc::new();
    let (share, _) = pc.link_of(sw_share_api::LinkLife::UntilEnded, true).await;
    pc.shares.set_together(share, false).expect("it lives");
    let pc = pc.again().await;
    until("it is taken up", || !pc.list().shares.is_empty()).await;
    assert!(pc.list().shares.iter().all(|share| !share.together));
}

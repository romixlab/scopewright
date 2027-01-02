//! Each limit of a link, hit by a guest who does what the app of a guest would not.

use crate::kit::{Pc, files, until};
use core::num::NonZeroUsize;
use core::time::Duration;
use exact_units::Secs;
use futures_util::future::select_all;
use std::sync::Arc;
use sw_commands::Sharer as _;
use sw_settings::{Bytes, ShareSettings, ShareUpload};
use sw_share::testing::{Dialled, Silent};
use sw_share_api::{GuestPresence, ShareError};
use sw_share_guest_api::{ByteRange, Generation, GuestError, KnockOwned, SharedFileOwned};
use wire_weaver::call::CallError;
use ww_iroh::{CloseReason, DialError};
use ww_si::Millis;

const ONE: NonZeroUsize = NonZeroUsize::MIN;

fn range(offset: u64, len: u32) -> ByteRange {
    ByteRange { offset: ww_si::Bytes::new(offset), len: ww_si::Bytes::new(len) }
}

/// The project's own file, as `guest` is told of it.
async fn project(guest: &Dialled) -> SharedFileOwned {
    let files = files(guest).await;
    files
        .files
        .iter()
        .find(|file| file.name.as_str() == "project.wwt")
        .cloned()
        .expect("the project's file")
}

#[tokio::test(flavor = "multi_thread")]
async fn as_many_look_at_once_as_the_owner_set() {
    let pc = Pc::within(ShareSettings { guests_max: ONE, ..ShareSettings::default() });
    let (share, link) = pc.link().await;
    let ada = pc.guest((share, &link), "Ada").await;

    let bob = Dialled::dial(&link, None).await.expect("may ask");
    let knock = tokio::spawn(async move { (bob.knock("Bob").await, bob) });
    let asking = pc.asking(share, "Bob").await;
    let full = pc.shares.answer(share, asking.id, true);
    assert!(matches!(full, Err(CallError::Api(ShareError::GuestsFull))), "{full:?}");

    ada.leave().await;
    until("the place is free", || pc.shares.answer(share, asking.id, true).is_ok()).await;
    knock.await.expect("answered").0.expect("let in");
}

#[tokio::test(flavor = "multi_thread")]
async fn as_many_ask_at_once_as_the_owner_set_and_each_once() {
    let pc = Pc::within(ShareSettings { asking_max: ONE, ..ShareSettings::default() });
    let (share, link) = pc.link().await;
    let ada = Arc::new(Dialled::dial(&link, None).await.expect("may ask"));
    for _ in 0..2 {
        let ada = Arc::clone(&ada);
        tokio::spawn(async move { ada.knock("Ada").await });
    }
    pc.asking(share, "Ada").await;
    let bob = Dialled::dial(&link, None).await.expect("may come");
    assert_eq!(bob.knock("Bob").await.expect_err("no place"), Ok(GuestError::Busy));
    let view = pc.share(share);
    assert_eq!((view.guests.len(), view.turned_away), (1, 1), "one question of Ada, none of Bob");
}

#[tokio::test(flavor = "multi_thread")]
async fn who_proves_nothing_takes_few_places_and_only_for_a_time() {
    let settings = ShareSettings {
        unproven_max: NonZeroUsize::new(2).expect("two"),
        ..ShareSettings::default()
    };
    let wait = settings.proof_wait;
    let pc = Pc::within(settings);
    let (share, link) = pc.link().await;
    let first = Silent::dial(&link).await.expect("a place");
    let second = Silent::dial(&link).await.expect("a place");
    let busy = Dialled::dial(&link, None).await;
    assert!(
        matches!(busy, Err(DialError::Closed(CloseReason::Busy))),
        "a third finds no place, also with the secret"
    );
    assert!(!first.is_closed() && !second.is_closed());

    pc.time.advance(Duration::from_secs(u64::from(wait.get())));
    first.closed().await;
    second.closed().await;
    // the places are free again once both are gone
    let mut late = Dialled::dial(&link, None).await;
    while matches!(late, Err(DialError::Closed(CloseReason::Busy))) {
        late = Dialled::dial(&link, None).await;
    }
    late.expect("a place");
    assert!(pc.share(share).guests.is_empty(), "nobody of them was shown to the person");
}

#[tokio::test(flavor = "multi_thread")]
async fn who_proves_the_secret_and_says_no_name_is_cut() {
    let pc = Pc::within(ShareSettings { proof_wait: Secs::new(3), ..ShareSettings::default() });
    let (_, link) = pc.link().await;
    let mute = Dialled::dial(&link, None).await.expect("the secret is right");
    let closed = async {
        loop {
            // the watch may begin its wait after a step
            pc.time.advance(Duration::from_secs(3));
            if let Ok(why) = tokio::time::timeout(Duration::from_millis(20), mute.closed()).await {
                return why;
            }
        }
    };
    assert_eq!(closed.await, Some(CloseReason::Ended));
}

#[tokio::test(flavor = "multi_thread")]
async fn one_guest_runs_as_many_requests_at_once_as_the_owner_set() {
    let pc = Pc::within(ShareSettings {
        requests_max: NonZeroUsize::new(2).expect("two"),
        ..ShareSettings::default()
    });
    let (share, link) = pc.link().await;
    let guest = pc.guest((share, &link), "Ada").await;
    // a second connection gives the guest no second share
    let other = guest.again(&link).await.expect("one more connection");
    let seen = files(&guest).await.seen;
    // each waits for a change that does not come, so the first answer is a refusal
    let asked = [&guest, &guest, &other].map(|guest| Box::pin(guest.files(seen, Millis::new(20_000))));
    let (first, ..) = select_all(asked).await;
    assert!(matches!(first, Err(Ok(GuestError::Busy))), "{first:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_has_as_many_ranges_and_bytes_as_the_owner_set() {
    let pc = Pc::new();
    let (share, link) = pc.link().await;
    let guest = pc.guest((share, &link), "Ada").await;
    let file = project(&guest).await;
    let read = async |ranges: Vec<ByteRange>| guest.read("project.wwt", file.generation, ranges).await;

    let most = read(vec![range(0, 1); 1_024]).await.expect("as many ranges as may be");
    assert_eq!(most.bytes.len(), 1_024);
    assert_eq!(read(vec![range(0, 1); 1_025]).await, Err(Ok(GuestError::TooMuch)));
    assert_eq!(read(vec![range(0, (4 << 20) + 1)]).await, Err(Ok(GuestError::TooMuch)));
    assert_eq!(read(vec![range(0, (255 << 10) + 1)]).await, Err(Ok(GuestError::TooMuch)));
    assert_eq!(read(vec![range(0, u32::MAX); 1_024]).await, Err(Ok(GuestError::TooMuch)));
    let past = u32::try_from(file.end.get() + 1).expect("a small file");
    assert_eq!(read(vec![range(0, past)]).await, Err(Ok(GuestError::OutOfRange)), "past the final end");
    assert_eq!(read(vec![range(u64::MAX, 1)]).await, Err(Ok(GuestError::OutOfRange)));
    assert_eq!(read(vec![range(0, 0)]).await, Err(Ok(GuestError::OutOfRange)));
    assert_eq!(read(Vec::new()).await, Err(Ok(GuestError::OutOfRange)));
}

/// As many bytes as the owner's PC says with its yes come in one answer, also where its settings allow more.
#[tokio::test(flavor = "multi_thread")]
async fn the_longest_answer_the_owner_allows_goes_out() {
    let pc = Pc::within(ShareSettings { answer_max: Bytes::new(4 << 20), ..ShareSettings::default() });
    let (share, link) = pc.link().await;
    let guest = pc.guest((share, &link), "Ada").await;
    let Ok(KnockOwned::Welcome { limits, .. }) = guest.knock("Ada").await else {
        panic!("it is let in")
    };
    let file = project(&guest).await;
    let (most, whole) = (limits.len_max.get(), u32::try_from(file.end.get()).expect("a small file"));
    let (times, rest) = (most / whole, most % whole);
    let mut ranges = vec![range(0, whole); usize::try_from(times).expect("few")];
    ranges.extend((rest > 0).then(|| range(0, rest)));
    let answer = guest.read("project.wwt", file.generation, ranges).await.expect("it goes out");
    assert_eq!(answer.bytes.len(), usize::try_from(most).expect("it fits"));
}

#[tokio::test(flavor = "multi_thread")]
async fn guests_wait_for_the_rate_the_owner_set() {
    // the slowest rate there is, 64 KiB/s: a file of some bytes takes some time of the link's clock, which stands still
    let settings = ShareSettings {
        upload: ShareUpload::BytesPerSecond(Bytes::new(1)),
        ..ShareSettings::default()
    };
    let pc = Pc::within(settings);
    let (share, link) = pc.link().await;
    let guest = pc.guest((share, &link), "Ada").await;
    let file = project(&guest).await;
    guest
        .read("project.wwt", file.generation, vec![range(0, 64)])
        .await
        .expect("nothing was sent before it");
    let second = guest.read("project.wwt", file.generation, vec![range(0, 64)]);
    let mut second = core::pin::pin!(second);
    let early = tokio::time::timeout(Duration::from_millis(200), &mut second).await;
    assert!(early.is_err(), "it waits for the first to be sent: {early:?}");
    pc.time.advance(Duration::from_secs(1));
    second.await.expect("sent in its time");
    assert_eq!(pc.share(share).sent.get(), 128);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_is_short_and_shows() {
    let pc = Pc::new();
    let (share, link) = pc.link().await;
    let guest = Dialled::dial(&link, None).await.expect("the secret is right");
    for name in ["", "   ", &"x".repeat(33), "a\u{202e}b", "a\nb"] {
        assert_eq!(guest.knock(name).await.expect_err("no name"), Ok(GuestError::BadName), "{name:?}");
    }
    assert!(pc.share(share).guests.is_empty(), "the person is asked nothing");
    pc.guest((share, &link), &"é".repeat(32)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_reads_before_the_yes_and_no_name_leads_out_of_the_project() {
    let pc = Pc::new();
    let (share, link) = pc.link().await;
    std::fs::write(pc.root.path().join("private.txt"), "private").expect("written");
    let early = Dialled::dial(&link, None).await.expect("the secret is right");
    assert_eq!(
        early.files(sw_share_guest_api::Seen::default(), Millis::new(0)).await,
        Err(Ok(GuestError::NotLetIn))
    );
    assert_eq!(
        early.read("project.wwt", Generation([0; 16]), vec![range(0, 1)]).await,
        Err(Ok(GuestError::NotLetIn))
    );

    let guest = pc.guest((share, &link), "Ada").await;
    let file = project(&guest).await;
    let private = pc.root.path().join("private.txt");
    for name in [
        "private.txt",
        "../private.txt",
        "project.files/../private.txt",
        private.to_str().expect("text"),
        "bench.wwt",
    ] {
        let read = guest.read(name, file.generation, vec![range(0, 1)]).await;
        assert_eq!(read, Err(Ok(GuestError::NoSuchFile)), "{name}");
    }
    let other = guest.read("project.wwt", Generation([0; 16]), vec![range(0, 1)]).await;
    assert_eq!(other, Err(Ok(GuestError::OldGeneration)));
    assert_eq!(pc.share(share).guests.iter().filter(|guest| guest.presence == GuestPresence::Looks).count(), 1);
}

/// The pieces of a track with a keep rule lie in a folder of its own: a guest gets them, and learns which one went (REC-27).
#[tokio::test(flavor = "multi_thread")]
async fn the_pieces_of_a_track_with_a_keep_rule_are_shared_until_they_go() {
    let pc = Pc::new();
    let (share, link) = pc.link().await;
    let track = format!("{}-{}", "1".repeat(48), "2".repeat(16));
    let folder = pc.root.path().join("bench.files").join(&track);
    std::fs::create_dir_all(&folder).expect("the folder of the track");
    for name in ["00000003.wwt", "00000004.wwt", "notes.txt"] {
        // any whole tape stands for a piece
        std::fs::copy(pc.project(), folder.join(name)).expect("a piece");
    }
    let guest = pc.guest((share, &link), "Ada").await;
    let names = |files: &[SharedFileOwned]| files.iter().map(|file| file.name.to_string()).collect::<Vec<_>>();
    let pieces = ["00000003.wwt", "00000004.wwt"].map(|piece| format!("project.files/{track}/{piece}"));
    let now = files(&guest).await;
    assert_eq!(names(&now.files), [pieces[0].clone(), pieces[1].clone(), "project.wwt".to_owned()]);
    let first = &now.files[0];
    guest.read(&pieces[0], first.generation, vec![range(0, 1)]).await.expect("a guest reads it");

    std::fs::remove_file(folder.join("00000003.wwt")).expect("the rule lets it go");
    let later = guest.files(now.seen, Millis::new(20_000)).await.expect("a change");
    assert!(later.whole, "a file left the list");
    assert_eq!(names(&later.files), [pieces[1].clone(), "project.wwt".to_owned()]);
}

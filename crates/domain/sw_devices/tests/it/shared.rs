//! A sound card used beside other programs (REC-23): listened to through the system, recorded alone or shared.

use crate::listen::{Bench, WAIT_MAX, asked, next, next_at, until};
use eventfull_audio_in::{Captured, FakeEndpoint, Mode, UMC202HD_ID};
use futures_lite::future::block_on;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sw_api::sw_session_api::{InputMode, InputState};
use sw_devices::ReadingsError;

/// What the port told of each card's use.
type Told = Arc<Mutex<Vec<(String, bool)>>>;

/// `endpoint` behind a port that remembers no card as shared, or this one, and whose backend opens a card to probe it.
fn bench(endpoint: FakeEndpoint, is_shared: bool) -> (Bench, Told) {
    let told = Told::default();
    let tells = Arc::clone(&told);
    let kept: BTreeSet<String> = is_shared.then(|| UMC202HD_ID.to_owned()).into_iter().collect();
    let bench = Bench::with(endpoint, |port| {
        port.probing_when_asked().with_shared(kept, move |id, is_shared| {
            tells.lock().expect("no test thread panicked").push((id.to_owned(), is_shared));
        })
    });
    (bench, told)
}

#[test]
fn listening_shares_the_card_and_asks_it_nothing() {
    let (bench, _) = bench(FakeEndpoint::umc202hd().used_by(4711, "a player"), false);
    let info = bench.info();
    assert!(info.listens_when_asked, "nobody is heard unasked");
    assert!(info.sharing.is_some_and(|sharing| !sharing.is_only), "the system shares it");
    assert_eq!(info.mode, InputMode::Exclusive, "a recording has it alone until somebody chooses");

    let mut readings = bench.follow(false);
    bench.window();
    assert_eq!(next_at(&mut readings, InputState::Listening).state, InputState::Listening);
    assert_eq!(bench.input.open_modes(UMC202HD_ID), [Mode::Shared], "the player keeps the card");
    assert_eq!(bench.input.probes(), 0, "no probe opened it alone");

    drop(readings);
    until("let go after the last who listens", || !bench.streams());
}

#[test]
fn an_exclusive_recording_after_listening_keeps_its_first_samples() {
    let (bench, _) = bench(FakeEndpoint::umc202hd(), false);
    let mut readings = bench.follow(false);
    bench.window();
    next_at(&mut readings, InputState::Listening);

    let mut opened = bench.sound.open().expect("opens");
    assert_eq!(bench.input.open_modes(UMC202HD_ID), [Mode::Exclusive], "the shared stream made way");
    opened.stream.start().expect("starts");
    bench.window();
    let deadline = Instant::now() + WAIT_MAX;
    let first = loop {
        assert!(Instant::now() < deadline, "no block came");
        if let Some(Captured::Block(block)) = opened.stream.next(Duration::from_millis(10)).expect("reads") {
            break block.position;
        }
    };
    assert_eq!(first.get(), 0, "from the first sample on");

    drop(opened);
    until("listening goes on beside others", || bench.input.open_modes(UMC202HD_ID) == [Mode::Shared]);
    drop(readings);
    until("the card is let go", || !bench.streams());
}

#[test]
fn a_recording_is_shared_only_once_chosen_and_the_choice_is_told() {
    let (bench, told) = bench(FakeEndpoint::umc202hd(), false);
    block_on(bench.readings().set_mode(InputMode::Shared)).expect("the system shares it");
    assert_eq!(*told.lock().expect("no test thread panicked"), [(UMC202HD_ID.to_owned(), true)]);
    let info = bench.info();
    assert_eq!(info.mode, InputMode::Shared);
    let rate = info.sharing.expect("shared").rate;
    assert_eq!(info.format.map(|format| format.rate), Some(rate), "at the system's rate");
    let refused = block_on(bench.readings().set_format(asked(192_000, 24)));
    assert!(matches!(refused, Err(ReadingsError::NoSuchFormat)), "the system sets it: {refused:?}");

    let opened = bench.sound.open().expect("opens");
    assert_eq!(bench.input.open_modes(UMC202HD_ID), [Mode::Shared]);
    drop(opened);

    block_on(bench.readings().set_mode(InputMode::Exclusive)).expect("alone again");
    drop(bench.sound.open().expect("opens"));
    assert_eq!(told.lock().expect("no test thread panicked").last(), Some(&(UMC202HD_ID.to_owned(), false)));
}

#[test]
fn a_card_kept_as_shared_is_recorded_so_after_a_restart() {
    let (bench, _) = bench(FakeEndpoint::umc202hd(), true);
    assert_eq!(bench.info().mode, InputMode::Shared);
    let _opened = bench.sound.open().expect("opens");
    assert_eq!(bench.input.open_modes(UMC202HD_ID), [Mode::Shared]);
}

#[test]
fn a_card_the_system_does_not_share_cannot_be_set_to_shared() {
    let (bench, told) = bench(FakeEndpoint::umc202hd().exclusive_only(), false);
    assert_eq!(bench.info().sharing, None);
    let refused = block_on(bench.readings().set_mode(InputMode::Shared));
    assert!(matches!(refused, Err(ReadingsError::NotOffered)), "{refused:?}");
    assert!(told.lock().expect("no test thread panicked").is_empty(), "nothing to remember");
}

#[test]
fn a_card_tells_its_rates_once_asked() {
    let (bench, _) = bench(FakeEndpoint::umc202hd(), false);
    assert!(bench.info().asks_rates, "a probe would take it from others");
    assert_eq!(bench.input.probes(), 0, "so nothing probed it");
    block_on(bench.readings().ask_rates()).expect("asked");
    let info = bench.info();
    assert!(!info.asks_rates, "it told them");
    assert!(info.choices.len() > 1, "{:?}", info.choices);
    let mut readings = bench.follow(false);
    bench.window();
    next(&mut readings);
    assert_eq!(bench.input.probes(), 1, "asked once");
}

//! The fake session holds: its three inputs are listed, the card is heard without a recording, and all three record.

use sw_api::sw_api_types::{RunId, SourceRefOwned};
use sw_api::sw_capture_api::CaptureState;
use sw_api::sw_session_api::SourceKind;
use sw_record_testkit::{AT_48K, BUS, Bench, POWER, SOUND, TAKE_TOLD_BLOCKS, source};

use ww_si::Fixed;
use ww_uart::Second;

/// The three inputs, one of each kind.
fn inputs() -> Vec<SourceRefOwned> {
    vec![source(SOUND, "samples"), source(POWER, "plug.current"), source(BUS, "uart[0].rx")]
}

/// How many items the run holds on each of its tracks.
fn items(bench: &Bench, run: RunId) -> Vec<usize> {
    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store is readable");
    let run = snapshot.runs.get(&run).expect("the run is kept");
    let tracks = run.tracks.values().map(|track| {
        let read = track.items(None, store.cache()).expect("the track reads");
        read.items.len()
    });
    tracks.collect()
}

#[test]
fn an_input_of_each_kind_is_listed() {
    let bench = Bench::new();
    let sources = bench.sources();
    let listed = inputs().into_iter().map(|input| {
        let found = sources.iter().find(|source| source.source == input).expect("listed");
        (found.kind, found.live)
    });
    let wanted = [(SourceKind::Meter, true), (SourceKind::Meter, true), (SourceKind::Port, true)];
    assert_eq!(listed.collect::<Vec<_>>(), wanted);
}

#[test]
fn levels_are_read_then_all_three_inputs_record_until_stop() {
    let bench = Bench::new();

    let mut heard = bench.listen(AT_48K);
    bench.release(2);
    let live = heard.next();
    assert_eq!(live.levels.expect("a window ended").channels.len(), 2, "a level for each channel");
    assert_eq!(bench.state(), CaptureState::Idle, "listening records nothing");
    drop(heard);

    bench.set_card_format(AT_48K);
    let tape = bench.record(inputs());
    assert!(matches!(bench.state(), CaptureState::Recording { .. }));
    bench.release(TAKE_TOLD_BLOCKS);
    bench.power.plug().measure(Fixed::new(120));
    bench.bus.uarts()[0].receive(Second::micro(10_u32), b"hello");
    bench.until("items of all three inputs", |bench| {
        let tracks = items(bench, tape.run);
        tracks.len() >= inputs().len() && tracks.iter().all(|items| *items > 0)
    });
    // half a second at 48 kHz, nothing of what was only heard
    bench.until("half a second", |bench| bench.take().is_some_and(|take| take.length.get() == 24_000));

    let stopped = bench.stop();
    assert!(stopped.ended, "nothing of the run records any more");
    assert_eq!(bench.state(), CaptureState::Idle);
}

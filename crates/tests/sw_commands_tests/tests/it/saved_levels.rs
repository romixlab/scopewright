//! Levels as earlier versions stored them stay readable in a project that was saved with them: the channels of a capture as a
//! series of bits (LA-1), the signals of a VCD file as tracks of items (FILE-38).
//!
//! No writer of the app makes these forms any more, so the tests write them themselves, by the definitions they had.

use crate::project::at;
use crate::reads::{everything, listed, page, query, span};
use crate::uart_lines::{attach, capture, characters, sent};
use crate::{Bench, WALL_ZERO};
use std::num::{NonZeroU16, NonZeroU32};
use sw_api::Scopewright as _;
use sw_api_types::RunId;
use sw_capture::{Capture, Captures, DEVICE_DIMENSION, EventsTrack, SeriesTrack, Tick, TickSpan, TrackHints, TrackId};
use sw_decode_uart_lines::UartParams;
use sw_items::tape::FILE_DIMENSION;
use sw_items::wave::{WAVE_LEVELS_PATH, WaveLevelsOwned, WaveTime, WaveWidth};
use sw_session_api::{Project as _, Session as _, Tapes as _};
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};
use ww_si::{Fixed, Magnitude};
use ww_tape::Element;

/// The time of a character of 10 bits at 1 MBd.
const CHARACTER: i64 = 10_000;

/// Adds the channels 0 and 1 of an analyzer, as a capture stored them: the levels of `words`, a word for each sample.
fn add_bits(capture: &mut Capture, words: &[u32]) -> TrackId {
    let shape = SeriesTrack {
        label: "logic:0-1",
        dimensions: &[(DEVICE_DIMENSION, "la0")],
        channels: NonZeroU16::new(2).expect("above 0"),
        element: Element::Bool,
        rate: NonZeroU32::new(100_000_000).expect("above 0"),
        scale: Magnitude::ONE,
    };
    let (track, mut series) = capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a lane");
    let bits: Vec<bool> = words.iter().flat_map(|word| (0..2).map(move |pin| (word >> pin) & 1 == 1)).collect();
    series.push_samples(&bits).expect("written");
    track
}

/// Adds the signal `top.bus` of a VCD file, as its reader stored it: a span for each value, of four planes.
pub(crate) fn add_items(capture: &mut Capture) -> TrackId {
    let shape = EventsTrack {
        label: "top.bus",
        dimensions: &[(FILE_DIMENSION, "adder.vcd")],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: WAVE_LEVELS_PATH,
        item_wire: sw_items::WIRE,
        spans: true,
    };
    let (track, mut items) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    let plane = |byte: u8| MaxLen::new(vec![byte]).expect("one byte");
    // XX, then 2A, then Z in the lowest digit
    for (start, [value, other]) in [(0, [0xFF, 0xFF]), (100, [0x2A, 0x00]), (200, [0x20, 0x0F])] {
        let item = WaveLevelsOwned {
            width: WaveWidth::new(8),
            value: plane(value),
            other: plane(other),
            weak: MaxLen::default(),
            special: MaxLen::default(),
            time: WaveTime::Whole,
        };
        let payload = item.to_ww_bytes_owned().expect("it encodes");
        items.push(Tick(start), Tick(start + 100), 0, &payload).expect("written");
    }
    track
}

/// A run in `captures` with the tracks that `add` makes, shown over its first millisecond.
pub(crate) fn stored(captures: &Captures, nonce: u64, add: impl FnOnce(&mut Capture) -> TrackId) -> RunId {
    let mut capture = captures.begin(nonce).expect("a run");
    let track = add(&mut capture);
    let run = capture.id();
    capture.close().expect("closed");
    let shown = TickSpan::new(Tick(0), Tick(1_000_000)).expect("in order");
    captures.show_over(run, &[track], (captures.clock().key(), shown)).expect("shown");
    run
}

/// A session of its own on a project that was saved with the tracks that `add` makes.
async fn saved_and_opened(nonce: u64, add: impl FnOnce(&mut Capture) -> TrackId) -> (tempfile::TempDir, Bench) {
    let bench = Bench::on_files_at([1; 16], WALL_ZERO);
    let run = stored(&bench.commands.captures(), nonce, add);
    // the run of a device was on a tape, as each capture is; that of a file is no recording
    let strays = crate::strays::strays(&bench).await;
    if strays.iter().any(|stray| stray.run == run) {
        bench.served.session().tapes().adopt(&Bench::person(), run).await.expect("a tape");
    }
    reopened(bench).await
}

/// The project of `bench` saved, and opened in a session of its own, where no device is.
async fn reopened(bench: Bench) -> (tempfile::TempDir, Bench) {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let file = folder.path().join("before.wwt");
    bench.served.session().project().save_as(&Bench::person(), at(&file)).await.expect("saved");
    drop(bench);
    let bench = Bench::on_files_at([2; 16], WALL_ZERO);
    bench.served.session().open(&Bench::person(), at(&file)).await.expect("opened");
    bench.agent_to_front().await;
    (folder, bench)
}

#[tokio::test(start_paused = true)]
async fn a_capture_saved_as_a_series_of_bits_is_decoded() {
    let words = sent(b"ok");
    let (_folder, bench) = saved_and_opened(21, |capture| add_bits(capture, &words)).await;
    let lanes = listed(&bench, everything()).await;
    assert_eq!(lanes.len(), 1, "{lanes:?}");
    attach(&bench, UartParams { baud: Fixed::new(1_000_000), ..UartParams::default() })
        .await
        .expect("it attaches");
    let told = characters(&bench, 2).await;
    let first = told.first().expect("a character").0;
    assert_eq!(told, [(first, "o".to_owned()), (first + CHARACTER, "k".to_owned())]);
}

#[tokio::test(start_paused = true)]
async fn a_capture_is_decoded_in_its_saved_project_without_the_analyzer() {
    let bench = Bench::on_files_at([1; 16], WALL_ZERO);
    capture(&bench, sent(b"ok")).await;
    let (_folder, bench) = reopened(bench).await;
    attach(&bench, UartParams { baud: Fixed::new(1_000_000), ..UartParams::default() })
        .await
        .expect("it attaches");
    let told = characters(&bench, 2).await;
    let lines: Vec<_> = told.iter().map(|(_, line)| line.as_str()).collect();
    assert_eq!(lines, ["o", "k"]);
}

#[tokio::test(start_paused = true)]
async fn a_signal_saved_as_items_reads_by_its_value() {
    let (_folder, bench) = saved_and_opened(22, add_items).await;
    let lanes = listed(&bench, everything()).await;
    let lane = lanes.iter().find(|info| info.name.as_str().contains("top.bus")).expect("the signal's lane");
    let page = page(&bench, query(lane.track, span(-1_000_000_000_000, 1_000_000_000_000))).await;
    let lines: Vec<_> = page.items.iter().map(|item| item.line.as_str()).collect();
    assert_eq!(lines, ["0xXX", "0x2A", "0x2Z"]);
}

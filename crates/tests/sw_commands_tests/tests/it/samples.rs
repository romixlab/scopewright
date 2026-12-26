//! `capture.samples` (SCR-1): the numbers of a track as a stream of blocks.

use crate::Bench;
use crate::closed::reopened;
use crate::files::sound;
use crate::reads::{everything, listed, of_current, of_text, span};
use futures_lite::StreamExt as _;
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, TimeRange, TrackRef};
use sw_capture_api::{BLOCK_SAMPLES_MAX, BlockTimesOwned, Capture as _, CaptureError, SampleBlockOwned, SamplesSpec};
use sw_sound_testkit::{Clip, saw};
use wire_weaver::call::CallError;
use ww_si::Nanos;
use ww_si::exact_units::{Ratio64, Rounding};

/// More than are read at once.
const LONG: usize = 70_000;

fn all() -> TimeRange {
    span(-1_000_000, 1_000_000)
}

async fn samples(bench: &Bench, track: TrackRef, range: TimeRange) -> Result<Vec<SampleBlockOwned>, CallError<CaptureError>> {
    let spec = SamplesSpec { track, channel: 0, range, after: None };
    let blocks = bench.served.capture().samples(&Bench::agent(), spec).await;
    let (_, blocks) = blocks.map_err(CallError::from)?.map_err(CallError::Api)?;
    Ok(blocks.try_collect().await.expect("the samples read"))
}

/// The start of each sample of `block`, in nanoseconds.
pub(crate) fn starts(block: &SampleBlockOwned) -> Vec<i64> {
    let pace = |rate: Ratio64| Ratio64::int(1_000_000_000).and_then(|second| second.checked_div(rate));
    match &block.times {
        BlockTimesOwned::Even { start, step, rate } => {
            let period = rate.map_or_else(|| Ratio64::int(step.get()), pace).expect("a pace");
            let nth = 0..i64::try_from(block.values.len()).expect("a few");
            let after = |nth| period.apply_rounded(nth, Rounding::Floor).expect("short");
            nth.map(|nth| start.raw() + after(nth)).collect()
        }
        BlockTimesOwned::Each(each) => each.iter().map(|at| at.raw()).collect(),
        BlockTimesOwned::Unknown(_) => panic!("times of this version"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_streams_numbers_come_in_their_unit_at_their_times() {
    let bench = Bench::new();
    let track = of_current(&bench).await;
    let blocks = samples(&bench, track, all()).await.expect("numbers");
    let [block] = blocks.as_slice() else {
        panic!("one block: {blocks:?}")
    };
    assert_eq!((block.values.as_slice(), block.unit.as_str(), block.lost.get()), (&[0.1, 0.3, 0.2][..], "A", 0));
    let ms = |at: i64| SessionTime::new(Nanos::new(at * 1_000_000));
    assert_eq!(block.times, BlockTimesOwned::Even { start: ms(1), step: Nanos::new(1_000_000), rate: None });
    let blocks = samples(&bench, track, span(2, 3)).await.expect("numbers");
    assert_eq!(
        blocks.iter().flat_map(|block| block.values.to_vec()).collect::<Vec<_>>(),
        [0.3],
        "the range leaves out its end"
    );
    assert_eq!(samples(&bench, track, span(5, 6)).await.expect("numbers"), [], "no sample starts there");
}

#[tokio::test(start_paused = true)]
async fn a_track_without_numbers_and_a_channel_it_lacks_are_refused() {
    let bench = Bench::new();
    let text = of_text(&bench).await;
    let refused = samples(&bench, text, all()).await;
    assert!(matches!(refused, Err(CallError::Api(CaptureError::NotMeasurable))), "{refused:?}");
    let track = of_current(&bench).await;
    let spec = SamplesSpec { track, channel: 1, range: all(), after: None };
    let refused = bench.served.capture().samples(&Bench::agent(), spec).await;
    assert!(refused.is_err(), "the current has one channel");
}

/// A long sound comes whole and in order, read in several goes, the same from the project opened again.
#[tokio::test(start_paused = true)]
async fn a_long_sound_comes_whole_in_blocks() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let bench = Bench::on_files();
    let file = bench.root.path().join("long.wav");
    let written: Vec<i64> = saw(16).take(LONG).collect();
    Clip { rate: 192_000, bytes: 2 }.wav(&file, &written).expect("the clip written");
    sound(&bench, file.to_str().expect("text"), None).await;
    let track = listed(&bench, everything()).await.remove(0).track;
    let blocks = samples(&bench, track, all()).await.expect("numbers");
    assert!(blocks.iter().all(|block| block.values.len() <= BLOCK_SAMPLES_MAX && block.lost.get() == 0));
    let values: Vec<f64> = blocks.iter().flat_map(|block| block.values.to_vec()).collect();
    assert_eq!(values.len(), LONG);
    // full scale is 1
    let scale = values[1] / written[1] as f64;
    assert!(
        values.iter().zip(&written).all(|(read, written)| (read - *written as f64 * scale).abs() < 1e-9),
        "in order"
    );
    let times: Vec<i64> = blocks.iter().flat_map(starts).collect();
    assert_eq!(times.len(), LONG);
    let exact = |nth: usize| i64::try_from(nth * 1_000_000_000 / 192_000).expect("a second");
    let first = times[0];
    assert!(times.iter().enumerate().all(|(nth, at)| (at - first - exact(nth)).abs() <= 1), "192 kHz");
    for block in &blocks {
        assert!(
            matches!(&block.times, BlockTimesOwned::Even { rate, .. } if *rate == Ratio64::int(192_000)),
            "{:?}",
            block.times
        );
    }
    let cut = &blocks[40];
    let spec = SamplesSpec { track, channel: 0, range: all(), after: cut.last };
    let (_, rest) = bench.served.capture().samples(&Bench::agent(), spec).await.expect("it reads").expect("numbers");
    let rest: Vec<SampleBlockOwned> = rest.try_collect().await.expect("the samples read");
    let goes_on = rest.iter().flat_map(|block| block.values.to_vec());
    let before: usize = blocks[..=40].iter().map(|block| block.values.len()).sum();
    assert!(goes_on.eq(values[before..].iter().copied()), "from the sample after");
    let (bench, _) = reopened(bench, &kept.path().join("long.wwt")).await;
    let again = samples(&bench, track, all()).await.expect("numbers");
    assert_eq!(again.iter().flat_map(|block| block.values.to_vec()).collect::<Vec<_>>(), values);
}

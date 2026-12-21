//! The bars of a level meter: a peak shows at once and falls at a steady rate, the rms glides, both rest at the level.

use eventfull_audio_in::{ChannelLevel, Level, LevelsOwned};
use exact_units::{Count, Index, Nanos};
use std::time::Duration;
use sw_audio_in::meter::{Bar, Bars, FLOOR};

/// A frame at 50 Hz: a peak falls 0.48 dB in it.
const FRAME: Duration = Duration::from_millis(20);

/// Far longer than any bar takes to come to rest.
const LONG: Duration = Duration::from_secs(60);

fn level(value: f32) -> Level {
    Level::try_new(value).expect("a number")
}

/// Levels of `channels` channels with these values.
fn levels(channels: usize, peak: f32, rms: f32, held: f32) -> LevelsOwned {
    let channel = ChannelLevel {
        peak: level(peak),
        rms: level(rms),
        held: level(held),
        full_scale: Count::new(0),
    };
    LevelsOwned {
        at: Index::new(0),
        window: Nanos::new(20_000_000),
        hold: Nanos::new(3_000_000_000),
        channels: vec![channel; channels],
    }
}

fn first(bars: &Bars) -> Bar {
    *bars.channels().first().expect("a channel")
}

#[test]
fn a_peak_rises_at_once_and_falls_24_db_a_second() {
    let mut bars = Bars::default();
    bars.advance(&levels(1, -60.0, -60.0, -60.0), FRAME);
    bars.advance(&levels(1, -6.0, -9.0, -6.0), FRAME);
    assert_eq!(first(&bars).peak, level(-6.0), "a loud window shows in its frame");

    let quiet = levels(1, -60.0, -60.0, -6.0);
    assert!(bars.advance(&quiet, Duration::from_millis(500)), "still falling");
    assert!((first(&bars).peak.get() + 18.0).abs() < 0.001, "{bars:?}");
    assert_eq!(first(&bars).held, level(-6.0), "held as long as the card holds it");
}

#[test]
fn an_rms_glides_toward_its_level_without_passing_it() {
    let mut bars = Bars::default();
    bars.advance(&levels(1, 0.0, -40.0, 0.0), FRAME);
    let mut last = first(&bars).rms.get();
    for _ in 0..10 {
        bars.advance(&levels(1, 0.0, -10.0, 0.0), FRAME);
        let now = first(&bars).rms.get();
        assert!(now > last && now < -10.0, "from {last} to {now}");
        last = now;
    }
}

#[test]
fn bars_come_to_rest_at_the_levels_and_at_the_floor() {
    let mut bars = Bars::default();
    bars.advance(&levels(1, 0.0, -3.0, 0.0), FRAME);
    let silent = levels(1, -200.0, -200.0, -200.0);
    assert!(!bars.advance(&silent, LONG), "at rest");
    let floor = level(FLOOR);
    assert_eq!(first(&bars), Bar { rms: floor, peak: floor, held: floor });
}

#[test]
fn the_same_time_in_more_frames_moves_a_bar_as_far() {
    let (loud, quiet) = (levels(1, 0.0, -3.0, 0.0), levels(1, -60.0, -60.0, -60.0));
    let (mut few, mut many) = (Bars::default(), Bars::default());
    few.advance(&loud, FRAME);
    many.advance(&loud, FRAME);
    few.advance(&quiet, FRAME * 4);
    for _ in 0..4 {
        many.advance(&quiet, FRAME);
    }
    let (few, many) = (first(&few), first(&many));
    assert!((few.peak.get() - many.peak.get()).abs() < 0.001, "{few:?} {many:?}");
    assert!((few.rms.get() - many.rms.get()).abs() < 0.001, "{few:?} {many:?}");
}

#[test]
fn another_number_of_channels_starts_at_its_levels() {
    let mut bars = Bars::default();
    bars.advance(&levels(1, 0.0, -3.0, 0.0), FRAME);
    assert!(!bars.advance(&levels(2, -20.0, -30.0, -20.0), FRAME));
    assert_eq!(bars.channels().len(), 2);
    assert_eq!(first(&bars).peak, level(-20.0));
}

//! The delay of a source from samples and frames whose times the test gives.

use super::*;

/// The track of the metered source.
const TRACK: TrackId = TrackId(7);

/// The tick `ms` after the session began.
fn ms(ms: i64) -> Tick {
    Tick(ms * 1_000_000)
}

/// `ms` milliseconds.
fn millis(ms: i64) -> Nanos<i64> {
    Nanos::new(ms * 1_000_000)
}

/// Both numbers of a time that is always the same.
fn always(ms: i64) -> Spread {
    Spread { median: millis(ms), most: millis(ms) }
}

/// A meter of the current of `pw0`, and what reads it.
fn meter(delays: &Delays) -> (Meter, Reader) {
    let meter = delays.meter("pw0", "plug.current", TRACK);
    let reader = delays.readers().pop().expect("it is metered");
    (meter, reader)
}

/// An item that came at `arrived` milliseconds, 1 ms before the store had it; the device took it `way` before, where it
/// tells.
fn sample(arrived: i64, way: Option<i64>) -> Sample {
    let taken = way.map(|way| Taken { at: ms(arrived - way), error: Ticks(500_000) });
    Sample {
        taken,
        arrived: ms(arrived),
        stored: ms(arrived + 1),
        at: taken.map_or(ms(arrived), |taken| taken.at),
    }
}

/// A frame of the last 10 s, begun at `begun` milliseconds and drawn 2 ms later.
fn frame(begun: i64) -> Frame {
    Frame {
        begun: ms(begun),
        done: ms(begun + 2),
        span: TickSpan::new(ms(begun - 10_000), ms(begun + 1)).expect("a span"),
    }
}

/// Draws `frame` with every track.
fn draw(delays: &Delays, frame: Frame) {
    delays.drawn(frame, |track| track == TRACK);
}

#[test]
fn the_parts_add_up_to_how_far_it_is_behind() {
    let delays = Delays::default();
    let (mut meter, reader) = meter(&delays);
    assert_eq!(reader.delay(ms(0)), None, "nothing came");
    for at in [100, 200, 300] {
        meter.take(sample(at, Some(4)));
        draw(&delays, frame(at + 5));
    }
    let delay = reader.delay(ms(310)).expect("three samples");
    // 4 ms to the PC, 1 ms to the store, 4 ms until the frame begins and 2 ms until it is drawn
    assert_eq!(delay.behind, always(11));
    assert_eq!((delay.to_pc, delay.to_store, delay.to_frame), (Some(always(4)), always(1), Some(always(6))));
    assert_eq!(delay.error, Some(Nanos::new(500_000)));
    assert!(!delay.grows);
}

#[test]
fn a_part_that_is_not_known_is_told_so() {
    let delays = Delays::default();
    let (mut meter, reader) = meter(&delays);
    meter.take(sample(100, None));
    let delay = reader.delay(ms(110)).expect("a sample");
    assert_eq!((delay.to_pc, delay.error, delay.to_frame), (None, None, None));
    assert_eq!(delay.behind, always(1), "the way to the store alone");

    // the device's clock is read: what came before it says nothing of the way to the PC
    meter.take(sample(200, Some(4)));
    let delay = reader.delay(ms(210)).expect("two samples");
    assert_eq!((delay.to_pc, delay.behind), (Some(always(4)), always(5)));

    // and once it is away again, the way is no longer known
    meter.take(sample(300, None));
    let delay = reader.delay(ms(310)).expect("three samples");
    assert_eq!((delay.to_pc, delay.error, delay.behind), (None, None, always(1)));
}

#[test]
fn a_device_time_after_the_arrival_is_no_way_at_all() {
    let delays = Delays::default();
    let (mut meter, reader) = meter(&delays);
    meter.take(sample(100, Some(-1)));
    let delay = reader.delay(ms(110)).expect("a sample");
    assert_eq!((delay.to_pc, delay.behind), (Some(always(0)), always(0)), "within the error of the map");
}

#[test]
fn the_first_frame_that_began_after_the_store_had_it_counts() {
    let delays = Delays::default();
    let (mut meter, reader) = meter(&delays);
    meter.take(sample(100, None));
    let to_frame = || reader.delay(ms(500)).expect("a sample").to_frame;
    draw(&delays, frame(100));
    assert_eq!(to_frame(), None, "it had read the store before");
    draw(&delays, frame(110));
    draw(&delays, frame(300));
    assert_eq!(to_frame(), Some(always(11)), "a later frame changes nothing");
}

#[test]
fn a_frame_of_another_time_or_without_the_lane_draws_nothing() {
    let delays = Delays::default();
    let (mut meter, reader) = meter(&delays);
    meter.take(sample(100, None));
    let to_frame = || reader.delay(ms(5_000)).expect("a sample").to_frame;
    let earlier = Frame {
        span: TickSpan::new(ms(0), ms(50)).expect("a span"),
        ..frame(110)
    };
    draw(&delays, earlier);
    delays.drawn(frame(120), |_| false);
    assert_eq!(to_frame(), None);
    draw(&delays, frame(4_000));
    assert_eq!(to_frame(), None, "the person went back to it seconds later");

    meter.take(sample(4_100, None));
    draw(&delays, Frame { span: earlier.span, ..frame(4_110) });
    draw(&delays, frame(4_120));
    assert_eq!(to_frame(), Some(always(21)), "a second view shows it a moment later");
}

#[test]
fn the_middle_and_the_95_percent_are_told() {
    let hundred = spread((1..=100).map(|ms| Ticks(ms * 1_000_000)));
    assert_eq!(hundred, Some(Spread { median: millis(50), most: millis(95) }));
    assert_eq!(spread([Ticks(1_000_000)].into_iter()), Some(always(1)));
    assert_eq!(spread(core::iter::empty()), None);
}

#[test]
fn only_the_last_seconds_count_and_the_samples_are_bounded() {
    let delays = Delays::default();
    let (mut meter, reader) = meter(&delays);
    meter.take(sample(0, Some(500)));
    meter.take(sample(9_000, Some(4)));
    assert_eq!(reader.delay(ms(10_500)).and_then(|delay| delay.to_pc), Some(always(4)));
    assert_eq!(reader.delay(ms(30_000)), None, "nothing came lately");
    for at in 0..2_000 {
        meter.take(sample(9_001 + at, None));
    }
    assert_eq!(locked(&reader.0.seen).len(), usize::from(SAMPLES_MAX.get()));
}

#[test]
fn a_sample_is_due_once_in_a_while() {
    let delays = Delays::default();
    let (mut meter, _) = meter(&delays);
    assert!(meter.is_due(ms(100)));
    meter.take(sample(100, None));
    assert!(!meter.is_due(ms(119)));
    assert!(meter.is_due(ms(120)));
}

/// Whether the delay grows whose way to the PC at each 50 ms of 10 s is what `way` gives for that time.
fn grows_with(way: impl Fn(i64) -> i64) -> bool {
    let delays = Delays::default();
    let (mut meter, reader) = meter(&delays);
    for at in (0..=10_000).step_by(50) {
        meter.take(sample(at, Some(way(at))));
    }
    reader.delay(ms(10_001)).expect("samples").grows
}

#[test]
fn a_delay_that_grows_steadily_is_told() {
    assert!(grows_with(|at| 5 + at / 100), "100 ms more in 10 s");
    assert!(!grows_with(|at| 5 + at / 2_000), "5 ms more is no trouble");
    assert!(!grows_with(|at| 5 + (at / 50 % 7) * 10), "it goes up and down");
    assert!(!grows_with(|at| if at < 5_000 { 5 } else { 80 }), "one step is not steady");
    assert!(!grows_with(|at| 200 - at / 100), "it catches up");
}

#[test]
fn a_track_of_the_delay_gets_what_ended_since_its_last_value() {
    let delays = Delays::default();
    let (mut meter, reader) = meter(&delays);
    meter.take(sample(100, Some(4)));
    draw(&delays, frame(105));
    meter.take(sample(150, Some(8)));
    draw(&delays, frame(155));
    assert_eq!(reader.since(ms(0), ms(110)), Some(millis(11)));
    assert_eq!(reader.since(ms(110), ms(200)), Some(millis(15)));
    assert_eq!(reader.since(ms(200), ms(300)), None, "nothing new was drawn");
}

#[test]
fn a_source_is_told_as_long_as_it_is_written() {
    let delays = Delays::default();
    let (meter, reader) = meter(&delays);
    assert_eq!((reader.role(), reader.name()), ("pw0", "plug.current"));
    drop(meter);
    assert!(reader.is_over());
    assert!(delays.readers().is_empty());
}

#[test]
fn a_track_of_a_delay_is_told_from_a_source() {
    assert_eq!(track_name("plug.current"), "plug.current (how far behind)");
    assert!(is_track(&track_name("uart[0].received")));
    assert!(!is_track("i2c[0].0x08.SCD Delay"), "a register may be called so");
}

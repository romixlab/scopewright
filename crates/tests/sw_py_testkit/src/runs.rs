//! The runs of the made projects: samples with a gap, pairs of numbers, frames of a bus with one that came late.

use crate::Failed;
use core::num::{NonZeroU16, NonZeroU32};
use sw_api_types::SessionTime;
use sw_can::{BUS_DIMENSION, frame_track};
use sw_capture::{Capture, Captures, SeriesTrack, Tick, TickSpan, TrackHints};
use sw_session::{Joins, Tapes};
use ww_api::prelude::{MaxLen, U11};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_can_bus::{CanId, FrameKind, FrameOwned, RxFrameOwned};
use ww_si::{Magnitude, Nanos};
use ww_tape::Element;

/// Nanoseconds a second.
pub(crate) const SECOND: i64 = 1_000_000_000;
/// When the first run starts, in nanoseconds since 1970: 1 Dec 2026, 12:00 UTC.
pub const STARTED: i64 = 1_796_126_400 * SECOND;
/// Samples a second.
pub const RATE: u32 = 1_000;
/// From a sample to the next.
const PERIOD: Nanos<i64> = Nanos::new(SECOND / RATE as i64);
/// How many samples the track `ADC` has.
// spirit-level: allow(exact-units-plain-number) the length of a list the tests make, compared with its len
pub const SAMPLES: usize = 30_000;
/// How many of them come before the gap.
// spirit-level: allow(exact-units-plain-number) a place in that list
pub const FIRST_SAMPLES: usize = 10_000;
/// Where the gap starts, in nanoseconds from the start of the run.
pub const GAP_START: i64 = FIRST_SAMPLES as i64 * PERIOD.get();
/// Where it ends.
pub const GAP_END: i64 = GAP_START + SECOND / 2;
/// A stored number of `ADC` is worth 2 to the power of minus this.
pub const SCALE_SHIFT: i8 = 10;
/// How many frames the bus got in time.
// spirit-level: allow(exact-units-plain-number) a bound on a loop
const FRAMES: u8 = 20;
/// When the frame that came late starts.
pub const LATE: i64 = 250_000_000;
/// The end of an item that has none yet.
const NO_END: i64 = i64::MAX / 2 + 1;

/// Sample `at` of the track `ADC`, as stored: a hash of `at`, so its file is about as long as its numbers.
pub fn number(at: usize) -> i16 {
    let mixed = (at as u32).wrapping_mul(2_654_435_761);
    let high = (mixed ^ (mixed >> 15)) >> 16;
    i16::try_from(i64::from(high) - 32_768).unwrap_or_default()
}

/// When frame `nth` starts.
pub fn frame_start(nth: u8) -> i64 {
    i64::from(nth) * SECOND / 10
}

/// Adds the runs `first.csv`, on a tape of its own, and two named `again.csv`, which show on its track after it.
pub(crate) fn file_runs(tapes: &mut Tapes) -> Result<(), Failed> {
    first(tapes)?;
    (0..2).try_for_each(|nth| again(tapes, nth))
}

/// Adds the run `first.csv`: every kind of track.
fn first(tapes: &mut Tapes) -> Result<(), Failed> {
    let mut first = tapes.begin_file(&Joins::Own(Some(name("morning")?)), None, at(Nanos::new(SECOND)))?;
    first.name(name("first.csv")?);
    series(first.capture())?;
    pairs(first.capture())?;
    frames(first.capture())?;
    let span = TickSpan::new(Tick(0), Tick(31 * SECOND)).ok_or("a span in order")?;
    tapes.add_file(first, Joins::Own(Some(name("morning")?)), span)?;
    Ok(())
}

/// Adds a run `again.csv`, the one `nth`, of a few samples.
fn again(tapes: &mut Tapes, nth: i16) -> Result<(), Failed> {
    let mut again = tapes.begin_file(&Joins::Own(None), None, at(Nanos::new((40 + 10 * i64::from(nth)) * SECOND)))?;
    again.name(name("again.csv")?);
    let (track, mut writer) = again.capture().add_series(&shape("ADC", 1, Element::I16), Tick(0), TrackHints::default())?;
    writer.push_samples(&[nth; 100])?;
    drop(writer);
    // as the app adds a file to an earlier one's track: without this, it would hide the runs before it
    again.layer_of(track);
    let span = TickSpan::new(Tick(0), Tick(100 * PERIOD.get())).ok_or("a span in order")?;
    tapes.add_file(again, Joins::Own(None), span)?;
    Ok(())
}

/// Begins a run in `captures` that has samples and frames on disk and is not closed.
pub(crate) fn going_on(captures: &Captures) -> Result<Capture, Failed> {
    let mut capture = captures.begin(1)?;
    let start = STARTED_IN_SESSION;
    let (_, mut writer) = capture.add_series(&shape("ADC", 1, Element::I16), start, TrackHints::default())?;
    writer.push_samples(&(0..FIRST_SAMPLES).map(number).collect::<Vec<_>>())?;
    writer.seal()?;
    capture.seal()?;
    Ok(capture)
}

/// When the run of [going_on] starts on the session's clock.
const STARTED_IN_SESSION: Tick = Tick(SECOND);

fn name<const MAX: usize>(text: &str) -> Result<MaxLen<String, MAX>, Failed> {
    MaxLen::new(text.to_owned()).map_err(|error| format!("the name {text:?}: {error:?}").into())
}

fn at(time: Nanos<i64>) -> SessionTime {
    SessionTime::new(time)
}

fn shape(label: &str, channels: u16, element: Element) -> SeriesTrack<'_> {
    SeriesTrack {
        label,
        dimensions: &[],
        channels: NonZeroU16::new(channels).unwrap_or(NonZeroU16::MIN),
        element,
        rate: NonZeroU32::new(RATE).unwrap_or(NonZeroU32::MIN),
        scale: Magnitude::new(1, 1, 0, -SCALE_SHIFT, 0),
    }
}

/// The track `ADC`: 16-bit numbers with a gap of half a second.
fn series(capture: &mut Capture) -> Result<(), Failed> {
    let (_, mut writer) = capture.add_series(&shape("ADC", 1, Element::I16), Tick(0), TrackHints::default())?;
    let all: Vec<i16> = (0..SAMPLES).map(number).collect();
    let (before, after) = all.split_at(FIRST_SAMPLES);
    writer.push_samples(before)?;
    writer.gap(Tick(GAP_END))?;
    writer.push_samples(after)?;
    Ok(())
}

/// The track `Stereo`: floats of two channels, the second the first with its sign turned.
fn pairs(capture: &mut Capture) -> Result<(), Failed> {
    let shape = SeriesTrack { scale: Magnitude::ONE, ..shape("Stereo", 2, Element::F32) };
    let (_, mut writer) = capture.add_series(&shape, Tick(0), TrackHints::default())?;
    let all: Vec<f32> = (0..1_000_u16).flat_map(|at| [f32::from(at), -f32::from(at)]).collect();
    writer.push_samples(&all)?;
    Ok(())
}

/// The frames of a bus: one every 100 ms, frame n with n bytes up to 8, the last still open, and one that came late.
fn frames(capture: &mut Capture) -> Result<(), Failed> {
    let (_, mut writer) = capture.add_events(&frame_track(&[(BUS_DIMENSION, "can0")]), TrackHints::default())?;
    for nth in 0..FRAMES {
        let start = frame_start(nth);
        let end = if nth + 1 == FRAMES { NO_END } else { start + 100_000 };
        writer.push(Tick(start), Tick(end), 0, &frame(nth.into(), nth.min(8))?)?;
    }
    writer.seal()?;
    writer.push(Tick(LATE), Tick(LATE + 100_000), 0, &frame(0x7ff, 1)?)?;
    Ok(())
}

/// A frame of the identifier `id` with the bytes 0 to `len`.
fn frame(id: u16, len: u8) -> Result<Vec<u8>, Failed> {
    let frame = FrameOwned {
        id: CanId::Standard(U11::new(id).ok_or("an identifier of 11 bits")?),
        kind: FrameKind::Data,
        data: MaxLen::new((0..len).collect()).map_err(|error| format!("a frame of {len} bytes: {error:?}"))?,
    };
    let bytes = RxFrameOwned { frame, filter: None }.to_ww_bytes_owned();
    bytes.map_err(|error| format!("a frame does not encode: {error:?}").into())
}

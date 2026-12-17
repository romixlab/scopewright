//! A sound file written on a series track of a capture, its samples as the file stores them.

use crate::SoundError;
use core::ops::ControlFlow;
use eventfull_core::TrackHints;
use eventfull_core::TrackId;
use eventfull_sound::AudioInfo;
use eventfull_store::SeriesWriter;
use eventfull_symphonia::{Encoding, FileSample, SoundFile};
use eventfull_time::{Tick, TickSpan};
use sw_capture::{Capture, SeriesTrack};
use ww_si::units::{Byte, Sample};
use ww_si::{Count, Magnitude};
use ww_tape::Element;
use ww_tape::samples::Scalar;

/// The label of a sound file's track; its dimension [FILE] names the file.
pub const LABEL: &str = "Sound";

/// The dimension of a sound file's track that names the file.
pub const FILE: &str = "file";
/// Most samples a file may hold, each with every channel: 2^32, over six hours at 192 kHz.
pub const SAMPLES_MAX: Count<Sample, u64> = Count::new(1 << 32);
/// Most values of silence pushed at once over a gap between two of a file's blocks.
const SILENCE_MAX: usize = 1 << 12;

/// A sound file written on a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opened {
    /// The track that holds its samples.
    pub track: TrackId,
    /// Where they stand on the host clock: from the first sample to just after the last.
    pub span: TickSpan,
    /// Its rate, channels and length.
    pub info: AudioInfo,
    /// How the file stores its samples, and so the track.
    pub encoding: Encoding,
}

/// Writes the samples of `file`, from its start, on a new series track of `capture` named after `name`, the first
/// sample at `start`. A gap between two of the file's blocks is written as silence.
///
/// # Errors
///
/// [SoundError::File] when the file does not decode; [SoundError::TooLong] past [SAMPLES_MAX] samples;
/// [SoundError::Capture] when the capture refuses the track or its samples. The track keeps what was written before.
pub fn write(capture: &mut Capture, file: &mut SoundFile, name: &str, start: Tick) -> Result<Opened, SoundError> {
    write_paced(capture, file, (name, start), &mut |_| ControlFlow::Continue(()))
}

/// What a paced write is told after each block of a file: the samples written so far, each with every channel. It
/// breaks to stop the write.
pub type Pace<'a> = dyn FnMut(Count<Sample, u64>) -> ControlFlow<()> + 'a;

/// [write], telling `pace` after each block how far it got; a `pace` that breaks stops it with [SoundError::Stopped].
///
/// # Errors
///
/// As [write]; [SoundError::Stopped] when `pace` broke. The track keeps what was written before.
pub fn write_paced(
    capture: &mut Capture,
    file: &mut SoundFile,
    (name, start): (&str, Tick),
    pace: &mut Pace<'_>,
) -> Result<Opened, SoundError> {
    let info = *file.info();
    let encoding = file.encoding();
    let (element, scale) = stored(encoding);
    let dimensions = [(FILE, name)];
    let shape = SeriesTrack {
        label: LABEL,
        dimensions: &dimensions,
        channels: info.channels,
        element,
        rate: info.rate,
        scale,
    };
    let (track, mut series) = capture.add_series(&shape, start, TrackHints::default())?;
    file.rewind()?;
    let channels = usize::from(info.channels.get());
    let samples = match encoding {
        Encoding::Int8 | Encoding::Int16 => pump::<i16>(file, &mut series, channels, pace)?,
        Encoding::Int24 | Encoding::Int32 => pump::<i32>(file, &mut series, channels, pace)?,
        Encoding::Float32 | Encoding::Float64 => pump::<f32>(file, &mut series, channels, pace)?,
    };
    let shape = info.shape();
    let end = i64::try_from(samples.get()).ok().and_then(|n| shape.tick_of(start, n));
    let span = end.and_then(|end| TickSpan::new(start, end)).ok_or(SoundError::TooLong { max: SAMPLES_MAX })?;
    Ok(Opened { track, span, info, encoding })
}

/// The samples `file` holds, each with every channel, as its header counts them; `None` where it does not say.
pub fn samples(file: &SoundFile) -> Option<Count<Sample, u64>> {
    let info = file.info();
    let ticks = u128::try_from(info.length?.0).ok()?;
    let ticks_per_second = u128::try_from(eventfull_sound::TICKS_PER_SECOND).ok()?;
    let samples = (ticks * u128::from(info.rate.get())).div_ceil(ticks_per_second);
    u64::try_from(samples).ok().map(Count::new)
}

/// Bytes the samples of `file` take on its track, as its header counts them; `None` where it does not say.
pub fn stored_bytes(file: &SoundFile) -> Option<Count<Byte, u64>> {
    let width: u64 = match file.encoding() {
        Encoding::Int8 | Encoding::Int16 => 2,
        Encoding::Int24 | Encoding::Int32 | Encoding::Float32 | Encoding::Float64 => 4,
    };
    let values = samples(file)?.get().checked_mul(u64::from(file.info().channels.get()))?;
    values.checked_mul(width).map(Count::new)
}

/// The element and scale a track stores samples of `encoding` with: the scale makes full scale 1.
fn stored(encoding: Encoding) -> (Element, Magnitude) {
    match encoding {
        Encoding::Int8 | Encoding::Int16 => (Element::of_scalar(Scalar::I16), Magnitude::new(1, 1, 0, -15, 0)),
        Encoding::Int24 | Encoding::Int32 => (Element::of_scalar(Scalar::I32), Magnitude::new(1, 1, 0, -31, 0)),
        Encoding::Float32 | Encoding::Float64 => (Element::of_scalar(Scalar::F32), Magnitude::ONE),
    }
}

/// Pushes every block of `file` on `series`, as `T`; returns the samples written, each with its `channels` values.
fn pump<T: FileSample + ww_tape::Sample>(
    file: &mut SoundFile,
    series: &mut SeriesWriter,
    channels: usize,
    pace: &mut Pace<'_>,
) -> Result<Count<Sample, u64>, SoundError> {
    let mut block = Vec::new();
    let mut written = 0u64;
    let wide = u64::try_from(channels).unwrap_or(u64::MAX);
    while let Some(first) = file.next_block::<T>(&mut block)? {
        if first > SAMPLES_MAX.get() {
            return Err(SoundError::TooLong { max: SAMPLES_MAX });
        }
        if first > written {
            silence::<T>(series, (first - written).saturating_mul(wide))?;
            written = first;
        }
        // A block that starts before the samples written repeats them: only what is new goes on.
        let repeated = usize::try_from(written - first).unwrap_or(usize::MAX).saturating_mul(channels);
        let fresh = block.get(repeated..).unwrap_or_default();
        series.push_samples(fresh)?;
        written = written.saturating_add(u64::try_from(fresh.len() / channels).unwrap_or(u64::MAX));
        if written > SAMPLES_MAX.get() {
            return Err(SoundError::TooLong { max: SAMPLES_MAX });
        }
        if pace(Count::new(written)).is_break() {
            return Err(SoundError::Stopped);
        }
    }
    Ok(Count::new(written))
}

/// Pushes `values` zeros on `series`, at most [SILENCE_MAX] at a time.
fn silence<T: FileSample + ww_tape::Sample>(series: &mut SeriesWriter, values: u64) -> Result<(), SoundError> {
    let zeros = [T::default(); SILENCE_MAX];
    let mut left = values;
    while left > 0 {
        let now = usize::try_from(left).map_or(SILENCE_MAX, |left| left.min(SILENCE_MAX));
        series.push_samples(zeros.get(..now).unwrap_or_default())?;
        left -= u64::try_from(now).expect("at most SILENCE_MAX, which fits u64");
    }
    Ok(())
}

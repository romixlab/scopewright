//! A sound file written on a series track of a capture, its samples as the file stores them or as the track it joins
//! stores its own.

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
    /// How the file stores its samples.
    pub encoding: Encoding,
    /// How the track stores them.
    pub stored: Stored,
}

/// How a sound track stores a sample: a 16 or 32-bit integer or a 32-bit float, the track's scale making each full
/// scale 1. Every run on one track stores the same: the store shows a run of another element as missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    /// 16-bit integers.
    I16,
    /// 32-bit integers.
    I32,
    /// 32-bit floats.
    F32,
}

impl Stored {
    /// How a track stores the samples of a file that holds them as `encoding`: 8 and 16-bit integers as `i16`, 24
    /// and 32-bit as `i32`, floats as `f32`.
    pub const fn of(encoding: Encoding) -> Self {
        match encoding {
            Encoding::Int8 | Encoding::Int16 => Self::I16,
            Encoding::Int24 | Encoding::Int32 => Self::I32,
            Encoding::Float32 | Encoding::Float64 => Self::F32,
        }
    }

    /// The scalar of a stored sample.
    pub(crate) const fn scalar(self) -> Scalar {
        match self {
            Self::I16 => Scalar::I16,
            Self::I32 => Scalar::I32,
            Self::F32 => Scalar::F32,
        }
    }

    /// Bytes a stored sample of one channel takes.
    const fn width(self) -> u64 {
        match self {
            Self::I16 => 2,
            Self::I32 | Self::F32 => 4,
        }
    }

    /// The element and scale of a track that stores so: the scale makes full scale 1.
    fn layout(self) -> (Element, Magnitude) {
        let scale = match self {
            Self::I16 => Magnitude::new(1, 1, 0, -15, 0),
            Self::I32 => Magnitude::new(1, 1, 0, -31, 0),
            Self::F32 => Magnitude::ONE,
        };
        (Element::of_scalar(self.scalar()), scale)
    }
}

/// Writes the samples of `file`, from its start, on a new series track of `capture` named after `name`, the first
/// sample at `start`, as the file stores them ([Stored::of]). A gap between two of the file's blocks is written as
/// silence.
///
/// # Errors
///
/// [SoundError::File] when the file does not decode; [SoundError::TooLong] past [SAMPLES_MAX] samples;
/// [SoundError::Capture] when the capture refuses the track or its samples. The track keeps what was written before.
pub fn write(capture: &mut Capture, file: &mut SoundFile, name: &str, start: Tick) -> Result<Opened, SoundError> {
    let stored = Stored::of(file.encoding());
    write_paced(capture, file, (name, start, stored), &mut |_| ControlFlow::Continue(()))
}

/// What a paced write is told after each block of a file: the samples written so far, each with every channel. It
/// breaks to stop the write.
pub type Pace<'a> = dyn FnMut(Count<Sample, u64>) -> ControlFlow<()> + 'a;

/// [`write()`], its samples converted to `stored` where the file holds another (FILE-4: a file placed onto the track of
/// another stores as that track does), telling `pace` after each block how far it got; a `pace` that breaks stops it
/// with [SoundError::Stopped]. A conversion to fewer bits rounds each sample to them.
///
/// # Errors
///
/// As [`write()`]; [SoundError::Stopped] when `pace` broke. The track keeps what was written before.
pub fn write_paced(
    capture: &mut Capture,
    file: &mut SoundFile,
    (name, start, stored): (&str, Tick, Stored),
    pace: &mut Pace<'_>,
) -> Result<Opened, SoundError> {
    let info = *file.info();
    let encoding = file.encoding();
    let (element, scale) = stored.layout();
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
    let samples = match stored {
        Stored::I16 => pump::<i16>(file, &mut series, channels, pace)?,
        Stored::I32 => pump::<i32>(file, &mut series, channels, pace)?,
        Stored::F32 => pump::<f32>(file, &mut series, channels, pace)?,
    };
    let shape = info.shape();
    let end = i64::try_from(samples.get()).ok().and_then(|n| shape.tick_of(start, n));
    let span = end.and_then(|end| TickSpan::new(start, end)).ok_or(SoundError::TooLong { max: SAMPLES_MAX })?;
    Ok(Opened { track, span, info, encoding, stored })
}

/// The samples `file` holds, each with every channel, as its header counts them; `None` where it does not say.
pub fn samples(file: &SoundFile) -> Option<Count<Sample, u64>> {
    let info = file.info();
    let length = u128::try_from(info.length?.0).ok()?;
    let rate = u128::from(info.rate.get());
    let whole = (length * rate).div_ceil(u128::try_from(eventfull_sound::TICKS_PER_SECOND).ok()?);
    u64::try_from(whole).ok().map(Count::new)
}

/// Bytes the samples of `file` take on a track that stores them as `stored`, as its header counts them; `None` where
/// it does not say.
pub fn stored_bytes(file: &SoundFile, stored: Stored) -> Option<Count<Byte, u64>> {
    let values = samples(file)?.get().checked_mul(u64::from(file.info().channels.get()))?;
    values.checked_mul(stored.width()).map(Count::new)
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

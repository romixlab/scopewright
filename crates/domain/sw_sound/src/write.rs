//! A sound file written on a series track of a capture, its samples as the file stores them or as the track it joins
//! stores its own; a stored track written anew as a wider type (FILE-10).

use crate::widen::{Blocks, Value, Widen};
use crate::{SoundError, TrackSound};
use core::ops::ControlFlow;
use eventfull_core::TrackHints;
use eventfull_core::TrackId;
use eventfull_sound::AudioInfo;
use eventfull_sound::SoundRead as _;
use eventfull_store::SeriesWriter;
use eventfull_time::{Tick, TickSpan, Ticks};
use sw_capture::{Capture, SeriesTrack};
#[cfg(not(target_arch = "wasm32"))]
use sw_sound_files::SoundFileError;
use sw_sound_files::{Encoding, Head, SoundFile};
use ww_si::units::{Byte, Sample};
use ww_si::{Count, Magnitude};
use ww_tape::samples::Scalar;
use ww_tape::{Element, ElementDesc, TrackDefOwned};

/// The label of a sound file's track; its dimension [FILE] names the file.
pub const LABEL: &str = "Sound";

/// Whether `def` is a track of sound: a file's, or one of a sound card's take, whose label tells its channels (TL-296).
pub fn is_sound(def: &TrackDefOwned) -> bool {
    def.label == LABEL || eventfull_audio_record::is_samples(def)
}

/// The dimension of a sound file's track that names the file.
pub const FILE: &str = "file";
/// Most samples a file may hold, each with every channel: 2^32, over six hours at 192 kHz.
pub const SAMPLES_MAX: Count<Sample, u64> = Count::new(1 << 32);
/// Most values of silence pushed at once over a gap between two of a file's blocks.
pub(crate) const SILENCE_MAX: usize = 1 << 12;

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

/// How a sound track stores a sample: a 16 or 32-bit integer or a 32 or 64-bit float, the track's scale making each
/// full scale 1. Every run on one track stores the same: the store shows a run of another element as missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    /// 16-bit integers.
    I16,
    /// 32-bit integers.
    I32,
    /// 32-bit floats.
    F32,
    /// 64-bit floats: what holds both 32-bit integers and 32-bit floats (FILE-10).
    F64,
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

    /// The narrowest way to store that holds every sample stored as `self` or as `other` exactly (FILE-10): 16 and
    /// 32-bit integers as 32-bit integers, 16-bit integers and 32-bit floats as 32-bit floats, 32-bit integers and
    /// floats as 64-bit floats.
    pub const fn holding(self, other: Self) -> Self {
        match (self, other) {
            (Self::F64, _) | (_, Self::F64) | (Self::I32, Self::F32) | (Self::F32, Self::I32) => Self::F64,
            (Self::F32, _) | (_, Self::F32) => Self::F32,
            (Self::I32, _) | (_, Self::I32) => Self::I32,
            (Self::I16, Self::I16) => Self::I16,
        }
    }

    /// How a track of `element` stores a sample.
    ///
    /// # Errors
    ///
    /// [SoundError::NotSound] for numbers of any other kind.
    pub(crate) fn of_element(element: &ElementDesc) -> Result<Self, SoundError> {
        [Self::I16, Self::I32, Self::F32, Self::F64]
            .into_iter()
            .find(|stored| ElementDesc::of(Element::of_scalar(stored.scalar())) == *element)
            .ok_or(SoundError::NotSound("its samples are neither 16 nor 32-bit integers nor 32 or 64-bit floats"))
    }

    /// The scalar of a stored sample.
    pub(crate) const fn scalar(self) -> Scalar {
        match self {
            Self::I16 => Scalar::I16,
            Self::I32 => Scalar::I32,
            Self::F32 => Scalar::F32,
            Self::F64 => Scalar::F64,
        }
    }

    /// Bytes a stored sample of one channel takes.
    pub(crate) const fn width(self) -> u64 {
        match self {
            Self::I16 => 2,
            Self::I32 | Self::F32 => 4,
            Self::F64 => 8,
        }
    }

    /// The element and scale of a track that stores so: the scale makes full scale 1.
    pub(crate) fn layout(self) -> (Element, Magnitude) {
        let scale = match self {
            Self::I16 => Magnitude::new(1, 1, 0, -15, 0),
            Self::I32 => Magnitude::new(1, 1, 0, -31, 0),
            Self::F32 | Self::F64 => Magnitude::ONE,
        };
        (Element::of_scalar(self.scalar()), scale)
    }
}

/// Opens the sound file at `path`; its extension helps tell the format.
///
/// # Errors
///
/// [SoundError::File] for a file that does not open or holds no sound that is read.
#[cfg(not(target_arch = "wasm32"))]
pub fn open_path(path: &std::path::Path) -> Result<SoundFile, SoundError> {
    let file = std::fs::File::open(path).map_err(SoundFileError::Read)?;
    Ok(SoundFile::open(Box::new(file), path.extension().and_then(|e| e.to_str()))?)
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
    let stored = Stored::of(file.head().encoding);
    write_paced(capture, file, (name, start, stored), &mut |_| ControlFlow::Continue(()))
}

/// What a paced write is told after each block of a file: the samples written so far, each with every channel. It
/// breaks to stop the write.
pub type Pace<'a> = dyn FnMut(Count<Sample, u64>) -> ControlFlow<()> + 'a;

/// [`write()`], its samples stored as `stored` where that is wider than the file's own (FILE-4: a file placed onto the
/// track of another stores as that track does), telling `pace` after each block how far it got; a `pace` that breaks
/// stops it with [SoundError::Stopped].
///
/// # Errors
///
/// As [`write()`]; [SoundError::Stopped] when `pace` broke. The track keeps what was written before.
///
/// # Panics
///
/// `stored` cannot hold every sample of the file exactly ([Stored::holding], FILE-10).
pub fn write_paced(
    capture: &mut Capture,
    file: &mut SoundFile,
    (name, start, stored): (&str, Tick, Stored),
    pace: &mut Pace<'_>,
) -> Result<Opened, SoundError> {
    let (info, encoding) = (info(file.head()), file.head().encoding);
    let own = Stored::of(encoding);
    assert!(own.holding(stored) == stored, "{own:?} samples would lose bits stored as {stored:?}");
    let (track, mut series) = add_track(capture, info, (name, start, stored))?;
    file.rewind()?;
    let channels = usize::from(info.channels.get());
    let samples = pour(file, Sink { series: &mut series, channels, pace }, (own, stored))?;
    let span = span_of(info, start, samples)?;
    Ok(Opened { track, span, info, encoding, stored })
}

/// Writes the samples of `sound`, the track of another run, on a new series track of `capture` named after `name`, its
/// first sample at tick 0 of the run's clock, a file's own (FILE-13), stored as `stored` (FILE-10): a track widened
/// for a file placed onto it keeps every sample of its older runs. A sample the store lacks is written as 0. It tells
/// `pace` after each block how far it got; a `pace` that breaks stops it with [SoundError::Stopped]. Answers where the
/// samples stand on that clock.
///
/// # Errors
///
/// [SoundError::Store] when the store refuses a read; [SoundError::Capture] when the capture refuses the track or its
/// samples; [SoundError::Stopped] when `pace` broke.
///
/// # Panics
///
/// `stored` cannot hold every sample of `sound` exactly ([Stored::holding]).
pub fn rewrite(
    capture: &mut Capture,
    sound: &TrackSound,
    (name, stored): (&str, Stored),
    pace: &mut Pace<'_>,
) -> Result<TickSpan, SoundError> {
    let start = Tick(0);
    let own = sound.stored();
    assert!(own.holding(stored) == stored, "{own:?} samples would lose bits stored as {stored:?}");
    let info = *sound.info();
    let (_, mut series) = add_track(capture, info, (name, start, stored))?;
    let channels = usize::from(info.channels.get());
    let samples = pour(&mut sound.blocks()?, Sink { series: &mut series, channels, pace }, (own, stored))?;
    span_of(info, start, samples)
}

/// The rate, channels and length `head` tells of.
fn info(head: &Head) -> AudioInfo {
    let samples = head.samples.and_then(|samples| i64::try_from(samples.get()).ok());
    let end = samples.and_then(|samples| head.shape.tick_of(Tick(0), samples));
    AudioInfo {
        rate: head.shape.rate,
        channels: head.shape.channels,
        length: end.map(|end| Ticks(end.0)),
    }
}

/// A new series track of `capture` for sound of `info`, named after `name`, its first sample at `start`, stored as
/// `stored`.
fn add_track(
    capture: &mut Capture,
    info: AudioInfo,
    (name, start, stored): (&str, Tick, Stored),
) -> Result<(TrackId, SeriesWriter), SoundError> {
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
    Ok(capture.add_series(&shape, start, TrackHints::default())?)
}

/// Where `samples` of sound of `info` stand from `start`: from the first to just after the last.
pub(crate) fn span_of(info: AudioInfo, start: Tick, samples: Count<Sample, u64>) -> Result<TickSpan, SoundError> {
    let end = i64::try_from(samples.get()).ok().and_then(|n| info.shape().tick_of(start, n));
    end.and_then(|end| TickSpan::new(start, end)).ok_or(SoundError::TooLong { max: SAMPLES_MAX })
}

/// Bytes the samples of `file` take on a track that stores them as `stored`, as its header counts them, or about as many
/// for an MP3 file that does not say; `None` where nothing tells.
pub fn stored_bytes(file: &SoundFile, stored: Stored) -> Option<Count<Byte, u64>> {
    let values = file.samples_about()?.get().checked_mul(u64::from(file.head().shape.channels.get()))?;
    values.checked_mul(stored.width()).map(Count::new)
}

/// Where a write puts the samples it takes: a series, its samples each of `channels` values, and whom it tells after
/// each block.
struct Sink<'s, 'p> {
    series: &'s mut SeriesWriter,
    channels: usize,
    pace: &'s mut Pace<'p>,
}

/// Pushes every block of `source`, which holds samples stored as `from`, on the sink's series as `to`; returns the
/// samples written, each with every channel.
fn pour<B>(source: &mut B, sink: Sink<'_, '_>, (from, to): (Stored, Stored)) -> Result<Count<Sample, u64>, SoundError>
where
    B: Blocks<i16> + Blocks<i32> + Blocks<f32>,
{
    match (from, to) {
        (Stored::I16, Stored::I16) => pump::<i16, i16, B>(source, sink),
        (Stored::I16, Stored::I32) => pump::<i16, i32, B>(source, sink),
        (Stored::I16, Stored::F32) => pump::<i16, f32, B>(source, sink),
        (Stored::I16, Stored::F64) => pump::<i16, f64, B>(source, sink),
        (Stored::I32, Stored::I32) => pump::<i32, i32, B>(source, sink),
        (Stored::I32, Stored::F64) => pump::<i32, f64, B>(source, sink),
        (Stored::F32, Stored::F32) => pump::<f32, f32, B>(source, sink),
        (Stored::F32, Stored::F64) => pump::<f32, f64, B>(source, sink),
        (from, to) => unreachable!("its callers assert that {to:?} holds {from:?}"),
    }
}

/// Pushes every block of `source`, as `T`, on the sink's series as `U`; returns the samples written, each with every
/// channel.
fn pump<T: Widen<U>, U: Value, B: Blocks<T>>(source: &mut B, sink: Sink<'_, '_>) -> Result<Count<Sample, u64>, SoundError> {
    let Sink { series, channels, pace } = sink;
    let mut block = Vec::new();
    let mut wide_block: Vec<U> = Vec::new();
    let mut written = 0u64;
    let wide = u64::try_from(channels).unwrap_or(u64::MAX);
    while let Some(first) = source.next_block(&mut block)? {
        if first > SAMPLES_MAX.get() {
            return Err(SoundError::TooLong { max: SAMPLES_MAX });
        }
        if first > written {
            silence::<U>(series, (first - written).saturating_mul(wide))?;
            written = first;
        }
        // A block that starts before the samples written repeats them: only what is new goes on.
        let repeated = usize::try_from(written - first).unwrap_or(usize::MAX).saturating_mul(channels);
        let fresh = block.get(repeated..).unwrap_or_default();
        wide_block.clear();
        wide_block.extend(fresh.iter().map(|value| value.to_wide()));
        // a step of a reader that only passed damage gives no samples
        if !wide_block.is_empty() {
            series.push_samples(&wide_block)?;
        }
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
fn silence<T: Value>(series: &mut SeriesWriter, values: u64) -> Result<(), SoundError> {
    let zeros = [T::default(); SILENCE_MAX];
    let mut left = values;
    while left > 0 {
        let now = usize::try_from(left).map_or(SILENCE_MAX, |left| left.min(SILENCE_MAX));
        series.push_samples(zeros.get(..now).unwrap_or_default())?;
        left -= u64::try_from(now).expect("at most SILENCE_MAX, which fits u64");
    }
    Ok(())
}

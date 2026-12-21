//! The spectrum of a span of a sound track (TL-291): the power of each frequency bin, averaged over the span (Welch's
//! method), computed by the same engine and windows as the spectrogram (TL-10).
//!
//! [spectrum] reads the span's samples through [TrackSound], feeds each channel to an `eventfull_spectrogram`
//! [Stepper] of one frame a time step and averages the time steps' powers per bin. A bin's power is a mean square at
//! full scale 1, as a spectrogram's cell is, so a full-scale sine reads 1/2 summed over its bins.

use crate::{SoundError, TrackSound};
use eventfull_core::{RunId, TrackId};
use eventfull_sound::{SoundRead, SoundShape, SoundStream};
use eventfull_spectrogram::{EngineKind, Settings, Stepper, Threads, WindowKind};
use eventfull_time::{TickSpan, Ticks};
use std::num::NonZeroU32;
use sw_capture::Captures;
use ww_si::Count;
use ww_si::units::Sample;

/// Most samples of one channel a spectrum reads, unless asked for fewer: about 87 s at 192 kHz. A longer span is read
/// in pieces spread evenly over it.
pub const SPECTRUM_SAMPLES_MAX: Count<Sample, u64> = Count::new(1 << 24);
/// Most channels a spectrum computes; a sound with more gets its first ones.
pub const SPECTRUM_CHANNELS_MAX: usize = 8;
/// The fewest points of an FFT: a span shorter than this has no spectrum.
pub const FFT_MIN: Count<Sample, u32> = Count::new(16);
/// Samples of every channel one read takes.
const READ_BLOCK: usize = 1 << 14;

/// What a spectrum is computed with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpectrumSettings {
    /// Points of the FFT, a power of two: a span shorter than this takes the largest power of two it holds.
    pub fft: Count<Sample, u32>,
    /// The window each frame is weighed by.
    pub window: WindowKind,
    /// Most samples of each channel to read: a longer span is read in pieces spread evenly over it.
    pub samples_max: Count<Sample, u64>,
}

impl Default for SpectrumSettings {
    /// 4096 points, Hann, the spectrogram's defaults, of at most [SPECTRUM_SAMPLES_MAX].
    fn default() -> Self {
        Self {
            fft: Count::new(4096),
            window: WindowKind::Hann,
            samples_max: SPECTRUM_SAMPLES_MAX,
        }
    }
}

/// The spectrum of a span of a sound track.
#[derive(Clone, Debug, PartialEq)]
pub struct Spectrum {
    /// The sound's samples a second.
    pub rate: NonZeroU32,
    /// Points of the FFT used: fewer than asked over a short span.
    pub fft: Count<Sample, u32>,
    /// Frames averaged, each `fft` samples, half of each shared with the next.
    pub frames: Count<Sample, u64>,
    /// The samples read, of each channel.
    pub samples: Count<Sample, u64>,
    /// The samples `span` holds, of each channel: more than `samples` when it was read in pieces.
    pub held: Count<Sample, u64>,
    /// The span read on the session's clock: the asked one, cut to the sound.
    pub span: TickSpan,
    /// Per channel, the power of each bin from 0 Hz to half the rate, `fft / 2 + 1` of them.
    pub channels: Vec<Vec<f32>>,
}

impl Spectrum {
    /// Hertz from one bin to the next: the rate over the FFT's points.
    pub fn bin_width(&self) -> f64 {
        f64::from(self.rate.get()) / f64::from(self.fft.get())
    }

    /// The frequency of bin `bin`, in hertz.
    pub fn frequency(&self, bin: usize) -> f64 {
        #[expect(clippy::cast_precision_loss, reason = "a bin index is far below 2^52")]
        let bin = bin as f64;
        bin * self.bin_width()
    }

    /// The strongest bin of `channel` past 0 Hz and its power; `None` for a channel it lacks.
    pub fn peak(&self, channel: usize) -> Option<(usize, f32)> {
        let powers = self.channels.get(channel)?;
        powers.iter().copied().enumerate().skip(1).max_by(|a, b| a.1.total_cmp(&b.1))
    }
}

/// The level of `power` in dB at full scale: `10·log10(power)`; minus infinity for none.
pub fn level(power: f32) -> f64 {
    10.0 * libm::log10(f64::from(power))
}

/// The spectrum of sound track `track` of run `run` in `captures` over `span` of the session's clock, cut to the
/// sound, with `settings`. A span of more samples than `settings` allow is read in pieces spread evenly over it.
///
/// # Errors
///
/// [SoundError::NotSound] for a track that is no sound, [SoundError::Short] for a span that holds fewer than
/// [FFT_MIN] samples of it, [SoundError::Store] when the store refuses a read, [SoundError::Spectrogram] for settings
/// the engine refuses.
pub fn spectrum(
    captures: &Captures,
    (run, track): (RunId, TrackId),
    span: TickSpan,
    settings: SpectrumSettings,
) -> Result<Spectrum, SoundError> {
    let mut sound = TrackSound::open(captures, run, track)?;
    let span = sound.span().intersect(span).ok_or(SoundError::Short { min: FFT_MIN })?;
    let shape = sound.info().shape();
    let held = samples_in(span, shape.rate);
    let fft = fft_for(settings.fft, held).ok_or(SoundError::Short { min: FFT_MIN })?;
    let channels = usize::from(shape.channels.get()).min(SPECTRUM_CHANNELS_MAX);
    let mut averages = Averages::new(fft.get(), settings.window, channels)?;
    let mut read = Count::new(0);
    for (piece, samples) in pieces(span, shape.rate, (fft, settings.samples_max)).ok_or(SoundError::Span)? {
        averages.restart();
        read += feed_piece(&mut averages, sound.sound(piece, shape)?, (shape, samples))?;
    }
    let (frames, powers) = averages.finish();
    Ok(Spectrum {
        rate: shape.rate,
        fft,
        frames,
        samples: read,
        held,
        span,
        channels: powers,
    })
}

/// Feeds `averages` the first `samples` samples of `stream`, whose shape is `shape`; how many it held of them. A
/// piece's ends are rounded outward to whole samples: what is past its count stays unread.
fn feed_piece(
    averages: &mut Averages,
    mut stream: impl SoundStream<Error = SoundError>,
    (shape, samples): (SoundShape, Count<Sample, u64>),
) -> Result<Count<Sample, u64>, SoundError> {
    let channels = usize::from(shape.channels.get());
    let mut block = vec![0.0f32; READ_BLOCK * channels];
    let mut left = usize::try_from(samples.get()).unwrap_or(usize::MAX);
    let mut read = 0;
    while left > 0 {
        let taken = (stream.read(&mut block)? / channels).min(left);
        if taken == 0 {
            break;
        }
        averages.feed(block.get(..taken * channels).unwrap_or_default(), channels);
        left -= taken;
        read += taken;
    }
    Ok(Count::new(u64::try_from(read).unwrap_or(u64::MAX)))
}

/// What of `span` is read: all of it when it holds at most `max` samples at `rate`, else pieces of `max` samples in
/// all, each with its samples: the first at its start, the last at its end and the others spaced evenly. A piece
/// holds a frame of `fft` samples, or as many as one read takes when that is more, so a small FFT does not seek for
/// each frame. `None` past the clock's ticks.
fn pieces(
    span: TickSpan,
    rate: NonZeroU32,
    (fft, max): (Count<Sample, u32>, Count<Sample, u64>),
) -> Option<Vec<(TickSpan, Count<Sample, u64>)>> {
    let held = samples_in(span, rate);
    if held <= max {
        return Some(vec![(span, held)]);
    }
    let piece = u64::from(fft.get()).max(READ_BLOCK as u64).min(held.get());
    let count = max.checked_div(piece)?.get().max(1);
    // One sample less: a piece's start is rounded to a sample, and the last still holds whole frames.
    let room = held.get().saturating_sub(piece).saturating_sub(1);
    let tick = |sample: u64| span.start().checked_add(ticks_of(Count::new(sample), rate)?);
    (0..count)
        .map(|i| {
            let from = u128::from(room) * u128::from(i) / u128::from((count - 1).max(1));
            let from = u64::try_from(from).ok()?;
            Some((TickSpan::new(tick(from)?, tick(from + piece)?)?, Count::new(piece)))
        })
        .collect()
}

/// How long `samples` last at `rate` a second, rounded up to a tick; `None` past the clock's ticks.
fn ticks_of(samples: Count<Sample, u64>, rate: NonZeroU32) -> Option<Ticks> {
    let ticks = (u128::from(samples.get()) * u128::from(eventfull_sound::TICKS_PER_SECOND.unsigned_abs())).div_ceil(u128::from(rate.get()));
    i64::try_from(ticks).ok().map(Ticks)
}

/// Samples at `rate` a second over `span`, rounded down.
fn samples_in(span: TickSpan, rate: NonZeroU32) -> Count<Sample, u64> {
    let ticks = span.len().map_or(0, |len| len.0.unsigned_abs());
    let held = u128::from(ticks) * u128::from(rate.get()) / u128::from(eventfull_sound::TICKS_PER_SECOND.unsigned_abs());
    Count::new(u64::try_from(held).unwrap_or(u64::MAX))
}

/// The FFT's points over `samples`: `asked`, or the largest power of two `samples` holds when fewer; `None` under
/// [FFT_MIN].
fn fft_for(asked: Count<Sample, u32>, samples: Count<Sample, u64>) -> Option<Count<Sample, u32>> {
    let held = u32::try_from(samples.get()).unwrap_or(u32::MAX);
    let fft = if held >= asked.get() {
        asked
    } else {
        Count::new(1 << held.checked_ilog2()?)
    };
    (fft >= FFT_MIN).then_some(fft)
}

/// The powers of each channel's frames summed per bin as the samples come.
struct Averages {
    steppers: Vec<Stepper>,
    sums: Vec<Vec<f64>>,
    /// One channel's samples of the block fed, taken out of the interleaved ones.
    one: Vec<f32>,
    /// The powers of the time steps computed, before they are summed.
    out: Vec<f32>,
    frames: Count<Sample, u64>,
}

impl Averages {
    /// Sums over `channels` channels of frames of `fft` points weighed by `window`, half of each shared with the next.
    fn new(fft: u32, window: WindowKind, channels: usize) -> Result<Self, SoundError> {
        let mut settings = Settings::stft(fft, fft / 2);
        settings.window = window;
        settings.engine = EngineKind::RustFft;
        settings.check().map_err(eventfull_spectrogram::Error::Settings)?;
        let stepper = || Stepper::new(settings, false, Threads::caller()).map_err(eventfull_spectrogram::Error::Settings);
        let steppers = (0..channels).map(|_| stepper()).collect::<Result<Vec<_>, _>>()?;
        let bins = steppers.first().map_or(0, Stepper::bins);
        Ok(Self {
            steppers,
            sums: vec![vec![0.0; bins]; channels],
            one: Vec::new(),
            out: Vec::new(),
            frames: Count::new(0),
        })
    }

    /// Starts a new stretch: no frame spans the samples fed before and those fed next.
    fn restart(&mut self) {
        for stepper in &mut self.steppers {
            stepper.restart(0);
        }
    }

    /// Feeds `values`, the samples of `channels` channels interleaved, and sums the frames they complete.
    fn feed(&mut self, values: &[f32], channels: usize) {
        let mut steps = 0;
        for (channel, (stepper, sums)) in self.steppers.iter_mut().zip(&mut self.sums).enumerate() {
            self.one.clear();
            self.one.extend(values.iter().skip(channel).step_by(channels));
            stepper.feed_real(self.one.iter().copied());
            self.out.clear();
            steps = stepper.compute(u64::MAX, &mut self.out);
            for step in self.out.chunks_exact(sums.len()) {
                for (sum, power) in sums.iter_mut().zip(step) {
                    *sum += f64::from(*power);
                }
            }
        }
        self.frames += Count::new(steps);
    }

    /// The frames summed and the mean power of each bin per channel.
    fn finish(self) -> (Count<Sample, u64>, Vec<Vec<f32>>) {
        #[expect(clippy::cast_precision_loss, reason = "frames of a bounded span, far below 2^52")]
        let frames = self.frames.get().max(1) as f64;
        #[expect(clippy::cast_possible_truncation, reason = "a mean power as the spectrogram keeps it, an f32")]
        let mean = |sum: &f64| (sum / frames) as f32;
        (self.frames, self.sums.iter().map(|sums| sums.iter().map(mean).collect()).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_span_takes_the_largest_power_of_two_it_holds() {
        let fft = |samples| fft_for(Count::new(4096), Count::new(samples)).map(Count::get);
        assert_eq!(fft(100_000), Some(4096));
        assert_eq!(fft(3000), Some(2048));
        assert_eq!(fft(16), Some(16));
        assert_eq!(fft(15), None);
        assert_eq!(fft(0), None);
    }

    #[test]
    fn a_span_past_the_budget_is_read_in_pieces_from_its_start_to_its_end() {
        let rate = NonZeroU32::new(48_000).expect("not 0");
        let second = |s: i64| eventfull_time::Tick(s * 1_000_000_000);
        let span = TickSpan::new(second(5), second(3_605)).expect("in order");
        let budget = Count::new(1 << 20);
        let read = pieces(span, rate, (Count::new(4096), budget)).expect("in range");
        assert_eq!(read.len(), 64, "the budget over a read's samples");
        assert_eq!(read[0].0.start(), span.start());
        let last = read[63].0.end();
        assert!(last <= span.end() && span.end().0 - last.0 < 100_000, "to the end: {last:?}");
        let gaps: Vec<i64> = read.windows(2).map(|two| two[1].0.start().0 - two[0].0.start().0).collect();
        let (least, most) = (gaps.iter().min().expect("gaps"), gaps.iter().max().expect("gaps"));
        assert!(most - least < 100_000, "spaced evenly: {least} to {most} ns");
        assert_eq!(
            pieces(span, rate, (Count::new(4096), Count::new(u64::MAX))),
            Some(vec![(span, Count::new(48_000 * 3600))]),
            "whole within the budget"
        );
        let largest = pieces(span, rate, (Count::new(1 << 23), SPECTRUM_SAMPLES_MAX)).expect("in range");
        assert_eq!(largest.len(), 2, "a frame of the largest FFT at each end");
    }
}

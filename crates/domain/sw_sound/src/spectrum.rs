//! The spectrum of a span of a series track (TL-291): the power of each frequency bin, averaged over the span (Welch's
//! method), computed by the same engine and windows as the spectrogram (TL-10).
//!
//! [spectrum] reads any series of numbers (TL-307), a sound, a split channel or an ADC, over the runs its track shows
//! in the span. It feeds each channel to an `eventfull_spectrogram` [Stepper] of one frame a time step and averages the
//! time steps' powers per bin; no frame spans two runs, or samples lost. A bin's power is a mean square at full scale
//! 1, as a spectrogram's cell is, so a full-scale sine reads 1/2 summed over its bins.

use crate::SoundError;
use crate::track::chain;
use core::ops::Range;
use eventfull_core::{RunId, TrackId, TrackKindOwned};
use eventfull_follow::{SeriesInput, ValueBufs, pairs, within};
use eventfull_spectrogram::{EngineKind, Settings, Stepper, Threads, WindowKind};
use eventfull_store::{ChainReader, HeldRun, ProjectPieces};
use eventfull_time::{Tick, TickSpan, Ticks};
use exact_units::Ratio64;
use sw_capture::{CaptureError, Captures, ClockPlace};
use ww_si::Count;
use ww_si::units::Sample;
use ww_tape::{ItemNum, SeriesStretch, SeriesTimeline};

/// Most samples of one channel a spectrum reads, unless asked for fewer: about 87 s at 192 kHz. A longer span is read
/// in pieces spread evenly over it.
pub const SPECTRUM_SAMPLES_MAX: Count<Sample, u64> = Count::new(1 << 24);
/// Most channels a spectrum computes; a track with more gets its first ones.
pub const SPECTRUM_CHANNELS_MAX: usize = 8;
/// The fewest points of an FFT: a span shorter than this has no spectrum.
pub const FFT_MIN: Count<Sample, u32> = Count::new(16);
/// Samples one read takes.
const READ_BLOCK: u64 = 1 << 14;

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

/// The spectrum of a span of a series track.
#[derive(Clone, Debug, PartialEq)]
pub struct Spectrum {
    /// The track's samples a second.
    pub rate: Ratio64,
    /// Whether its samples are complex: the bins then go from minus half the rate up to half of it.
    pub complex: bool,
    /// Points of the FFT used: fewer than asked over a short span.
    pub fft: Count<Sample, u32>,
    /// Frames averaged, each `fft` samples, half of each shared with the next.
    pub frames: Count<Sample, u64>,
    /// The samples read, of each channel.
    pub samples: Count<Sample, u64>,
    /// The samples `span` holds, of each channel: more than `samples` when it was read in pieces.
    pub held: Count<Sample, u64>,
    /// The span read on the session's clock: the asked one, cut to the samples the track holds.
    pub span: TickSpan,
    /// Per channel, the power of each bin: `fft / 2 + 1` of them from 0 Hz to half the rate, or `fft` of complex
    /// samples.
    pub channels: Vec<Vec<f32>>,
    /// Per channel, the highest power each bin had in one frame.
    pub highest: Vec<Vec<f32>>,
}

impl Spectrum {
    /// The samples a second, in hertz.
    pub fn hertz(&self) -> f64 {
        let (num, den) = self.rate.parts();
        #[expect(clippy::cast_precision_loss, reason = "a rate for reading and drawing, to an f64's digits")]
        let hertz = num as f64 / den as f64;
        hertz
    }

    /// Hertz from one bin to the next: the rate over the FFT's points.
    pub fn bin_width(&self) -> f64 {
        self.hertz() / f64::from(self.fft.get())
    }

    /// The bin at 0 Hz: the first, or the middle one of complex samples.
    pub fn zero_bin(&self) -> usize {
        if self.complex { self.fft.get() as usize / 2 } else { 0 }
    }

    /// The frequency of bin `bin`, in hertz.
    pub fn frequency(&self, bin: usize) -> f64 {
        #[expect(clippy::cast_precision_loss, reason = "a bin index is far below 2^52")]
        let bins = bin as f64 - self.zero_bin() as f64;
        bins * self.bin_width()
    }

    /// The strongest bin of `channel` but the one at 0 Hz, and its power; `None` for a channel it lacks.
    pub fn peak(&self, channel: usize) -> Option<(usize, f32)> {
        let powers = self.channels.get(channel)?.iter().copied().enumerate();
        powers.filter(|(bin, _)| *bin != self.zero_bin()).max_by(|a, b| a.1.total_cmp(&b.1))
    }
}

/// The level of `power` in dB at full scale: `10·log10(power)`; minus infinity for none.
pub fn level(power: f32) -> f64 {
    10.0 * libm::log10(f64::from(power))
}

/// The names of the channels of a stereo sound.
const STEREO: [&str; 2] = ["Left", "Right"];

/// The name of channel `channel` of `channels`: Left and Right of a stereo `sound`, else its number from 1.
pub fn channel_name(channel: usize, (channels, sound): (usize, bool)) -> String {
    match (channels, STEREO.get(channel)) {
        (2, Some(name)) if sound => (*name).to_owned(),
        (1, _) => "Level".to_owned(),
        _ => format!("Channel {}", channel + 1),
    }
}

/// The names of the channels of series `track` in `captures`; none where it is no series or its run does not open.
pub fn channel_names(captures: &Captures, (run, track): (RunId, TrackId)) -> Vec<String> {
    let Ok(described) = captures.store().described(run) else {
        return Vec::new();
    };
    let Some(def) = described.track_by_id(track) else {
        return Vec::new();
    };
    let TrackKindOwned::Series(grid) = &def.kind else {
        return Vec::new();
    };
    let count = u16::try_from(grid.channels.0).map_or(0, usize::from);
    let is_sound = crate::is_sound(def);
    (0..count).map(|channel| channel_name(channel, (count, is_sound))).collect()
}

/// The spectrum of series track `track` in `captures` over `parts`, the runs it is read from and the span of the
/// session's clock each is read over, cut to the samples it holds, with `settings`. Parts of more samples than
/// `settings` allow are read in pieces spread evenly over them.
///
/// # Errors
///
/// [SoundError::Series] for a track that is no series of numbers, [SoundError::Rates] for runs of different sample
/// rates or of real and complex samples, [SoundError::Short] for parts that hold no [FFT_MIN] samples in a row,
/// [SoundError::Store] when the store refuses a read, [SoundError::Spectrogram] for settings the engine refuses.
pub fn spectrum(
    captures: &Captures,
    track: TrackId,
    parts: &[(RunId, TickSpan)],
    settings: SpectrumSettings,
) -> Result<Spectrum, SoundError> {
    let short = SoundError::Short { min: FFT_MIN };
    let mut sources = Vec::with_capacity(parts.len());
    for (run, span) in parts {
        sources.extend(Source::open(captures, (*run, track), *span)?);
    }
    let Some(first) = sources.first().and_then(|source| source.inputs.first()) else {
        return Err(short);
    };
    let (rate, complex) = (first.rate, first.complex);
    if let Some(other) = sources
        .iter()
        .filter_map(|source| source.inputs.first())
        .find(|i| (i.rate, i.complex) != (rate, complex))
    {
        return Err(SoundError::Rates { one: rate, other: other.rate });
    }
    let channels = sources.iter().map(|source| source.inputs.len()).min().unwrap_or(0);
    let span = sources.iter().map(|source| source.span).reduce(around).ok_or(SoundError::Span)?;
    let ranges: Vec<(usize, Range<u64>)> =
        sources.iter().enumerate().flat_map(|(i, s)| s.ranges.iter().map(move |r| (i, r.clone()))).collect();
    let lengths: Vec<u64> = ranges.iter().map(|(_, range)| range.end - range.start).collect();
    let longest = Count::new(lengths.iter().copied().max().unwrap_or(0));
    let fft = fft_for(settings.fft, longest).ok_or(short)?;
    let mut averages = Averages::new(fft.get(), settings.window, (channels, complex))?;
    let mut read = Count::new(0);
    for (at, piece) in pieces(&lengths, (fft, settings.samples_max)) {
        let Some((source, range)) = ranges.get(at).and_then(|(i, range)| Some((sources.get(*i)?, range))) else {
            continue;
        };
        read += source.feed(&mut averages, range.start + piece.start..range.start + piece.end)?;
    }
    let Mean { frames, channels, highest } = averages.finish();
    Ok(Spectrum {
        rate,
        complex,
        fft,
        frames,
        samples: read,
        held: Count::new(lengths.iter().sum()),
        span,
        channels,
        highest,
    })
}

/// The last `length` samples of series `track` that run `run` holds, as the span of the session's clock they stand on, or
/// all of them where it holds fewer; `None` where it holds none yet. What a view of a series that is written now shows.
///
/// # Errors
///
/// [SoundError::Series] for a track that is no series of numbers, [SoundError::Store] when the store refuses a read,
/// [SoundError::Span] for samples past the session's clock.
pub fn newest(captures: &Captures, (run, track): (RunId, TrackId), length: Count<Sample, u64>) -> Result<Option<TickSpan>, SoundError> {
    let place = captures.place_of(run)?.ok_or(SoundError::Span)?;
    let held = captures.store().read_run(run)?;
    let reader = chain(&held, track);
    let period = SeriesInput::of(reader, track, 0)?.period;
    let (timeline, _) = reader.series_timeline(track)?;
    let Some(last) = timeline.stretches().iter().rfind(|stretch| stretch.end_item > stretch.first_item) else {
        return Ok(None);
    };
    let own = end_of(&timeline, (last, period), length).ok_or(SoundError::Span)?;
    Ok(Some(on_session(place.at, own).ok_or(SoundError::Span)?))
}

/// The span of the last `length` samples of `stretch`, which holds some, or of all of them; `None` past the clock.
fn end_of(timeline: &SeriesTimeline, (stretch, period): (&SeriesStretch, Ratio64), length: Count<Sample, u64>) -> Option<TickSpan> {
    let end = stretch.end_item.get();
    let from = end.saturating_sub(length.get()).max(stretch.first_item.get());
    let tick = |sample| timeline.tick(ItemNum::new(sample)).map(Tick);
    let after = tick(end.checked_sub(1)?)?.checked_add(whole_ticks(period))?;
    TickSpan::new(tick(from)?, after)
}

/// What a spectrum reads of one run.
struct Source {
    held: HeldRun,
    track: TrackId,
    /// Its channels, at most [SPECTRUM_CHANNELS_MAX].
    inputs: Vec<SeriesInput>,
    /// The samples read, each range unbroken.
    ranges: Vec<Range<u64>>,
    /// Where those stand on the session's clock.
    span: TickSpan,
}

impl Source {
    /// The samples of the series `track` of run `run` over `span` of the session's clock; `None` where it holds none
    /// there.
    fn open(captures: &Captures, (run, track): (RunId, TrackId), span: TickSpan) -> Result<Option<Self>, SoundError> {
        let place = captures.place_of(run)?.ok_or(SoundError::Span)?;
        // TODO(FILE-38): S7 takes the spectrum of a series in other steps
        let place = place.at.of_nanoseconds("a spectrum").map_err(CaptureError::Steps)?;
        let Some(own) = place.ticks(span) else { return Ok(None) };
        let held = captures.store().read_run(run)?;
        let reader = chain(&held, track);
        let (inputs, period) = channels_of(reader, track)?;
        let (timeline, _) = reader.series_timeline(track)?;
        let (ranges, read) = read_in(&timeline, period, own).ok_or(SoundError::Span)?;
        let Some(span) = read else { return Ok(None) };
        let span = on_session(place, span).ok_or(SoundError::Span)?;
        Ok(Some(Self { held, track, inputs, ranges, span }))
    }

    /// Feeds `averages` the samples `range` of each channel; how many it held of them.
    fn feed(&self, averages: &mut Averages, range: Range<u64>) -> Result<Count<Sample, u64>, SoundError> {
        let reader = chain(&self.held, self.track);
        let mut bufs = ValueBufs::default();
        let mut read = 0;
        for (channel, input) in self.inputs.iter().enumerate().take(averages.channels()) {
            averages.restart(channel);
            let (mut at, mut next) = (range.start, range.start);
            read = 0;
            while at < range.end {
                // a long span lets the other jobs of the compute pool have their turns (PLAT-88)
                sw_compute::give_way();
                let to = range.end.min(at.saturating_add(READ_BLOCK));
                input.visit(reader, at..to, &mut bufs, |first, values| {
                    if first != next {
                        averages.restart(channel);
                    }
                    let samples = (values.len() / input.parts()) as u64;
                    next = first + samples;
                    read += samples;
                    averages.feed(channel, values);
                })?;
                at = to;
            }
        }
        Ok(Count::new(read))
    }
}

/// The channels of the series `track` that a spectrum reads, at most [SPECTRUM_CHANNELS_MAX], and the ticks from a
/// sample to the next.
fn channels_of(reader: &ChainReader<ProjectPieces>, track: TrackId) -> Result<(Vec<SeriesInput>, Ratio64), SoundError> {
    let first = SeriesInput::of(reader, track, 0)?;
    let channels = match &first.def.kind {
        TrackKindOwned::Series(series) => series.channels.0,
        _ => 1,
    };
    let period = first.period;
    let mut inputs = vec![first];
    for channel in (1..channels).take(SPECTRUM_CHANNELS_MAX - 1) {
        inputs.push(SeriesInput::of(reader, track, channel)?);
    }
    Ok((inputs, period))
}

/// The samples of `timeline`, one each `period`, that lie in `own`, each range unbroken, and the span they cover, if
/// there are any; `None` for a span past the clock's ticks.
fn read_in(timeline: &SeriesTimeline, period: Ratio64, own: TickSpan) -> Option<(Vec<Range<u64>>, Option<TickSpan>)> {
    let (mut ranges, mut read) = (Vec::new(), None::<TickSpan>);
    for stretch in timeline.stretches() {
        let (from, to) = within(stretch, period, Some(own));
        if from >= to {
            continue;
        }
        let part = span_of(timeline, (stretch, period), from..to, own)?;
        read = Some(read.map_or(part, |read| around(read, part)));
        ranges.push(from..to);
    }
    Some((ranges, read))
}

/// Where the samples `read` of `stretch`, one each `period`, stand within `own`: from the stretch's first tick to the
/// end of its last sample, or to `own`'s edge where that cuts the stretch.
fn span_of(timeline: &SeriesTimeline, (stretch, period): (&SeriesStretch, Ratio64), read: Range<u64>, own: TickSpan) -> Option<TickSpan> {
    let tick = |sample| timeline.tick(ItemNum::new(sample)).map(Tick);
    let first = tick(read.start).filter(|_| read.start == stretch.first_item.get());
    let last = tick(read.end.saturating_sub(1)).filter(|_| read.end == stretch.end_item.get());
    let start = first.map_or(own.start(), |tick| tick.max(own.start()));
    let after = last.and_then(|tick| tick.checked_add(whole_ticks(period)));
    let end = after.map_or(own.end(), |tick| tick.min(own.end()));
    TickSpan::new(start, end.max(start))
}

/// The span from the first tick of `a` and `b` to their last.
fn around(a: TickSpan, b: TickSpan) -> TickSpan {
    TickSpan::new(a.start().min(b.start()), a.end().max(b.end())).unwrap_or(a)
}

/// `span` of a clock at `place` on the session's; `None` past the session's ticks.
fn on_session(place: ClockPlace, span: TickSpan) -> Option<TickSpan> {
    TickSpan::new(place.checked_to_session(span.start())?, place.checked_to_session(span.end())?)
}

/// The ticks a sample lasts at `period`, rounded up.
fn whole_ticks(period: Ratio64) -> Ticks {
    let (num, den) = period.parts();
    Ticks(i64::try_from(num.div_ceil(den)).unwrap_or(i64::MAX))
}

/// What is read of ranges of `lengths` samples, each piece as its range's place and the samples of it: all of them
/// when they hold at most `max` samples together, else pieces of `max` samples in all, spaced evenly over the ranges
/// laid end to end, the first at their start and the last at their end. A piece holds a frame of `fft` samples, or as
/// many as one read takes when that is more, so a small FFT does not seek for each frame; one past its range's end is
/// moved into it, and none overlap. A range shorter than a frame is left out.
fn pieces(lengths: &[u64], (fft, max): (Count<Sample, u32>, Count<Sample, u64>)) -> Vec<(usize, Range<u64>)> {
    let (fft, max) = (u64::from(fft.get()), max.get());
    let held: u64 = lengths.iter().sum();
    let whole = lengths.iter().enumerate().filter(|(_, length)| **length >= fft);
    if held <= max {
        return whole.map(|(at, length)| (at, 0..*length)).collect();
    }
    let piece = fft.max(READ_BLOCK).min(held);
    let count = (max / piece).max(1);
    let mut out: Vec<(usize, Range<u64>)> = Vec::new();
    // the ranges in order beside the pieces in order: where the range at hand starts, laid end to end
    let mut ranges = lengths.iter().copied().enumerate();
    let (mut now, mut before) = (ranges.next(), 0u64);
    for i in 0..count {
        let from = u128::from(held - piece) * u128::from(i) / u128::from((count - 1).max(1));
        let from = u64::try_from(from).unwrap_or(u64::MAX);
        while let Some((_, length)) = now.filter(|(_, length)| from >= before + length) {
            before += length;
            now = ranges.next();
        }
        let Some((at, length)) = now else { break };
        let read = out.last().filter(|(last, _)| *last == at).map_or(0, |(_, last)| last.end);
        let start = (from - before).min(length.saturating_sub(piece)).max(read);
        let end = length.min(start + piece);
        if end >= start + fft {
            out.push((at, start..end));
        }
    }
    out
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
    /// The highest power of each bin per channel.
    highest: Vec<Vec<f32>>,
    /// Whether the samples fed are complex, I and Q in turn.
    complex: bool,
    /// The powers of the time steps computed, before they are summed.
    out: Vec<f32>,
    frames: Count<Sample, u64>,
}

impl Averages {
    /// Sums over `channels` channels of frames of `fft` points weighed by `window`, half of each shared with the next,
    /// of `complex` or real samples.
    fn new(fft: u32, window: WindowKind, (channels, complex): (usize, bool)) -> Result<Self, SoundError> {
        let mut settings = Settings::stft(fft, fft / 2);
        settings.window = window;
        settings.engine = EngineKind::RustFft;
        settings.check().map_err(eventfull_spectrogram::Error::Settings)?;
        let stepper = || Stepper::new(settings, complex, Threads::caller()).map_err(eventfull_spectrogram::Error::Settings);
        let steppers = (0..channels).map(|_| stepper()).collect::<Result<Vec<_>, _>>()?;
        let bins = steppers.first().map_or(0, Stepper::bins);
        Ok(Self {
            steppers,
            sums: vec![vec![0.0; bins]; channels],
            highest: vec![vec![0.0; bins]; channels],
            complex,
            out: Vec::new(),
            frames: Count::new(0),
        })
    }

    /// The channels it sums.
    fn channels(&self) -> usize {
        self.steppers.len()
    }

    /// Starts a new stretch of `channel`: no frame spans the samples fed before and those fed next.
    fn restart(&mut self, channel: usize) {
        if let Some(stepper) = self.steppers.get_mut(channel) {
            stepper.restart(0);
        }
    }

    /// Feeds `values`, samples of `channel` alone, and sums the frames they complete. The first channel's are counted.
    fn feed(&mut self, channel: usize, values: &[f32]) {
        let (Some(stepper), Some(sums)) = (self.steppers.get_mut(channel), self.sums.get_mut(channel)) else {
            return;
        };
        let Some(highest) = self.highest.get_mut(channel) else { return };
        if self.complex {
            stepper.feed_complex(pairs(values));
        } else {
            stepper.feed_real(values.iter().copied());
        }
        self.out.clear();
        let steps = stepper.compute(u64::MAX, &mut self.out);
        for step in self.out.chunks_exact(sums.len()) {
            for ((sum, highest), power) in sums.iter_mut().zip(highest.iter_mut()).zip(step) {
                *sum += f64::from(*power);
                *highest = highest.max(*power);
            }
        }
        if channel == 0 {
            self.frames += Count::new(steps);
        }
    }

    /// What was summed, over its frames.
    fn finish(self) -> Mean {
        #[expect(clippy::cast_precision_loss, reason = "frames of a bounded span, far below 2^52")]
        let frames = self.frames.get().max(1) as f64;
        #[expect(clippy::cast_possible_truncation, reason = "a mean power as the spectrogram keeps it, an f32")]
        let mean = |sum: &f64| (sum / frames) as f32;
        Mean {
            frames: self.frames,
            channels: self.sums.iter().map(|sums| sums.iter().map(mean).collect()).collect(),
            highest: self.highest,
        }
    }
}

/// What the frames of a span came to.
struct Mean {
    frames: Count<Sample, u64>,
    /// The mean power of each bin per channel.
    channels: Vec<Vec<f32>>,
    /// The highest power of each bin per channel.
    highest: Vec<Vec<f32>>,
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
    fn ranges_past_the_budget_are_read_in_pieces_from_the_first_start_to_the_last_end() {
        let hour = 48_000 * 3600;
        let read = pieces(&[hour], (Count::new(4096), Count::new(1 << 20)));
        assert_eq!(read.len(), 64, "the budget over a read's samples");
        assert_eq!((read[0].1.start, read[63].1.end), (0, hour));
        let gaps: Vec<u64> = read.windows(2).map(|two| two[1].1.start - two[0].1.start).collect();
        let (least, most) = (gaps.iter().min().expect("gaps"), gaps.iter().max().expect("gaps"));
        assert!(most - least <= 1, "spaced evenly: {least} to {most}");
        assert_eq!(pieces(&[hour, 100, 5000], (Count::new(4096), Count::new(u64::MAX))), [(0, 0..hour), (2, 0..5000)]);
        assert_eq!(pieces(&[hour], (Count::new(1 << 23), SPECTRUM_SAMPLES_MAX)).len(), 2, "a frame at each end");
    }

    #[test]
    fn pieces_stay_inside_their_range_and_apart() {
        let lengths = [20_000, 100_000, 3000, 40_000];
        let read = pieces(&lengths, (Count::new(4096), Count::new(120_000)));
        assert!(
            read.iter().all(|(at, piece)| piece.end <= lengths[*at] && piece.end - piece.start >= 4096),
            "{read:?}"
        );
        assert!(read.windows(2).all(|two| two[0].0 < two[1].0 || two[0].1.end <= two[1].1.start), "{read:?}");
        assert_eq!(read.iter().map(|(at, _)| *at).collect::<std::collections::BTreeSet<_>>(), [0, 1, 3].into());
    }
}

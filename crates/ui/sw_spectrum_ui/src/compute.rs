//! What the Spectrum view computes on the session's pool for blocking work: the spectrum of a span or of the newest
//! samples, the average and the highest level over those shown live, and the lines a chart draws of them, so a frame
//! of the UI reads only what is ready.

use super::look::{Limit, Reference};
use super::{TASK, Target};
use std::sync::Arc;
use sw_api_types::TrackRef;
use sw_api_types::ww_si::Count;
use sw_api_types::ww_si::units::{Frame, Sample};
use sw_capture::{Captures, Tick, TickSpan};
use sw_commands::Commands;
use sw_panels::{Api, Failed};
use sw_sound::{Frequency, SoundError, Spectrum, SpectrumSettings, Tones};
use ve_basics::calls::im_promise::Promise;
use ve_chart::{Column, DataError, Series};

/// The lowest level drawn, in dB at full scale: a bin of no power, digital silence, sits on it.
pub(super) const FLOOR_DB: f64 = -160.0;
/// FFT frames the newest samples hold, laid end to end.
const LIVE_FRAMES: Count<Frame, u64> = Count::new(2);
/// How far under the noise floor the axis goes, in dB: the bins of one frame scatter that far.
const UNDER_FLOOR_DB: f64 = 20.0;
/// What the ends of the axis are rounded to, in dB.
const RANGE_STEP_DB: f64 = 10.0;
/// How much more than needed an axis may show before it closes in, in dB: a live one does not jump.
const RANGE_SPARE_DB: f64 = 30.0;

/// What a spectrum is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Of {
    /// A span of a series.
    Span(Target),
    /// The newest samples of a series.
    Newest(TrackRef),
}

impl Of {
    /// The series.
    pub(super) const fn track(self) -> TrackRef {
        match self {
            Self::Span(target) => target.track,
            Self::Newest(track) => track,
        }
    }
}

/// A spectrum asked: of what, with which settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Ask {
    pub(super) of: Of,
    pub(super) settings: SpectrumSettings,
}

/// How the lines are made of it.
#[derive(Clone, Debug)]
pub(super) struct Drawing {
    pub(super) reference: Reference,
    /// The channel whose tones are found.
    pub(super) channel: usize,
    pub(super) fundamental: Option<Frequency>,
    pub(super) limits: Vec<Limit>,
    /// The trace kept to compare with.
    pub(super) kept: Option<Arc<Kept>>,
    /// Whether the average over what was shown live and the highest are drawn: tones and limits are of those then.
    pub(super) average: bool,
    pub(super) highest: bool,
}

impl PartialEq for Drawing {
    fn eq(&self, other: &Self) -> bool {
        // a frequency has no equality of its own: it may be no number
        let hertz = |drawing: &Self| drawing.fundamental.map(Frequency::get);
        let what = |drawing: &Self| (drawing.reference, drawing.channel, drawing.average, drawing.highest);
        what(self) == what(other) && hertz(self) == hertz(other) && self.limits == other.limits && self.kept == other.kept
    }
}

/// A trace kept to compare others with.
#[derive(Debug)]
pub(super) struct Kept {
    /// What it is, in words.
    pub(super) name: String,
    pub(super) read: Arc<Read>,
}

impl PartialEq for Kept {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.read, &other.read)
    }
}

/// A spectrum computed, and of what.
#[derive(Debug)]
pub(super) struct Read {
    pub(super) ask: Ask,
    pub(super) spectrum: Spectrum,
}

impl Read {
    /// The span it is of, in the shape of a selection.
    pub(super) fn target(&self) -> Target {
        match self.ask.of {
            Of::Span(target) => target,
            Of::Newest(track) => Target { track, span: self.spectrum.span },
        }
    }
}

/// What the spectra shown live came to so far.
#[derive(Clone, Debug)]
pub(super) struct Held {
    /// Frames averaged.
    frames: Count<Sample, u64>,
    average: Vec<Vec<f32>>,
    highest: Vec<Vec<f32>>,
}

impl Held {
    /// That of `spectrum` alone.
    fn of(spectrum: &Spectrum) -> Self {
        Self {
            frames: frames_of(spectrum),
            average: spectrum.channels.clone(),
            highest: spectrum.highest.clone(),
        }
    }

    /// Takes `spectrum` in, each of its frames as much as each before; starts anew where it has other bins.
    fn and(&self, spectrum: &Spectrum) -> Self {
        let bins = |channels: &[Vec<f32>]| channels.iter().map(Vec::len).collect::<Vec<_>>();
        if bins(&self.average) != bins(&spectrum.channels) {
            return Self::of(spectrum);
        }
        let mut all = self.clone();
        all.frames = all.frames.saturating_add(frames_of(spectrum));
        let share = share_of(frames_of(spectrum), all.frames);
        let each = |held: &mut [Vec<f32>], new: &[Vec<f32>], join: &dyn Fn(f32, f32) -> f32| {
            for (held, new) in held.iter_mut().flatten().zip(new.iter().flatten()) {
                *held = join(*held, *new);
            }
        };
        each(&mut all.average, &spectrum.channels, &|held, new| held + (new - held) * share);
        each(&mut all.highest, &spectrum.highest, &f32::max);
        all
    }
}

/// The frames `spectrum` averages.
fn frames_of(spectrum: &Spectrum) -> Count<Sample, u64> {
    spectrum.frames.max(Count::new(1))
}

/// How much of `all` the frames `some` are; `all` is not 0.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "a share, of frames of bounded spans, far below 2^52"
)]
fn share_of(some: Count<Sample, u64>, all: Count<Sample, u64>) -> f32 {
    (some.get() as f64 / all.get() as f64) as f32
}

/// Where the level passes a limit the most.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Excess {
    /// The place of the limit.
    pub(super) limit: usize,
    /// The frequency, in hertz.
    pub(super) at: f64,
    /// How far, in dB.
    pub(super) by: f64,
}

/// The lines of a chart, ready to draw. A level is in dB of [Self::reference].
#[derive(Clone, Debug)]
pub(super) struct Lines {
    pub(super) reference: Reference,
    pub(super) of_tones: f64,
    /// Per channel.
    pub(super) level: Vec<Series>,
    pub(super) average: Vec<Series>,
    pub(super) highest: Vec<Series>,
    pub(super) kept: Vec<Series>,
    /// The noise floor under the channel whose tones are listed.
    pub(super) floor: Option<Series>,
    pub(super) tones: Tones,
    /// The limits passed, each at its worst.
    pub(super) passed: Vec<Excess>,
    /// The ends of the frequency axis, in hertz, and its lowest above 0.
    pub(super) across: [f64; 2],
    pub(super) least: f64,
    /// The ends of the level axis.
    pub(super) up: [f64; 2],
}

/// A computation's answer, with the name of its series.
pub(super) struct Shown {
    /// The spectrum; `None` where the span holds too little of the series for one.
    pub(super) read: Option<Arc<Read>>,
    pub(super) held: Option<Arc<Held>>,
    pub(super) lines: Option<Lines>,
    pub(super) name: String,
    /// Whether the series is a sound, whose two channels are left and right.
    pub(super) sound: bool,
    pub(super) ask: Ask,
}

/// What a computation starts from.
pub(super) struct Job {
    pub(super) ask: Ask,
    pub(super) drawing: Drawing,
    pub(super) name: String,
    /// The spectrum shown, which is drawn anew where it is the one asked for, and what was held with it.
    pub(super) before: Option<(Arc<Read>, Option<Arc<Held>>)>,
    /// The ends of the level axis shown.
    pub(super) up: Option<[f64; 2]>,
}

/// Runs `job` on `captures` on the pool for blocking work of `commands`, waited for on `api`'s runtime.
pub(super) fn compute(api: &Api, commands: Commands, captures: Captures, job: Job) -> Promise<Shown, Failed> {
    sw_panels::spawn(api, TASK, move |_caller| async move {
        let work = move || run(&captures, job);
        commands.blocking(TASK, work).await?.map_err(Failed::new)
    })
}

/// Reads what `job` asks, unless it is what was shown before, and makes its lines.
fn run(captures: &Captures, job: Job) -> Result<Shown, String> {
    let Job { ask, drawing, name, before, up } = job;
    let same = before.filter(|(read, _)| read.ask == ask);
    let (read, held) = match (ask.of, same) {
        (Of::Span(_), Some(same)) => (Some(same.0), None),
        (Of::Span(target), None) => {
            let parts = sw_jobs::series::shown_over(captures, target.track.track, target.span).map_err(|e| e.to_string())?;
            (read(captures, ask, &parts)?, None)
        }
        (Of::Newest(track), same) => {
            let shown = same.as_ref().map(|(read, _)| read.spectrum.span);
            match newest(captures, track, ask.settings)? {
                Some(part) if shown != Some(part.1) => {
                    let read = read(captures, ask, &[part])?;
                    let held = read.as_ref().map(|read| match same.and_then(|(_, held)| held) {
                        Some(held) => held.and(&read.spectrum),
                        None => Held::of(&read.spectrum),
                    });
                    (read, held.map(Arc::new))
                }
                _ => same.map_or((None, None), |(read, held)| (Some(read), held)),
            }
        }
    };
    let lines = read.as_ref().map(|read| Lines::of(read, held.as_deref(), (&drawing, up))).transpose();
    Ok(Shown {
        lines: lines.map_err(|e| e.to_string())?,
        read,
        held,
        name,
        sound: sw_jobs::spectrogram::sound_of(captures.store(), ask.of.track().track).is_some(),
        ask,
    })
}

/// A run and the span of the session's clock read of it.
type Part = (sw_api_types::RunId, TickSpan);

/// The spectrum `ask` names over `parts`; `None` where they hold too little.
fn read(captures: &Captures, ask: Ask, parts: &[Part]) -> Result<Option<Arc<Read>>, String> {
    match sw_sound::spectrum(captures, ask.of.track().track, parts, ask.settings) {
        Ok(spectrum) => Ok(Some(Arc::new(Read { ask, spectrum }))),
        Err(SoundError::Short { .. }) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// The run on the lane of `track` that holds the newest samples, and the span of the last of them: enough for
/// [LIVE_FRAMES] frames of `settings`. `None` where there are none yet.
fn newest(captures: &Captures, track: TrackRef, settings: SpectrumSettings) -> Result<Option<Part>, String> {
    let samples = Count::<Sample, u64>::new(u64::from(settings.fft.get())).saturating_mul(LIVE_FRAMES.get());
    let mut last: Option<Part> = None;
    for run in sw_jobs::series::runs_of(captures.store(), track.track) {
        let span = sw_sound::newest(captures, (run, track.track), samples).map_err(|e| e.to_string())?;
        let end = last.map_or(Tick(i64::MIN), |(_, span)| span.end());
        last = span.filter(|span| span.end() >= end).map(|span| (run, span)).or(last);
    }
    Ok(last)
}

impl Lines {
    /// The lines of `read`, and of what was `held` with it, as `drawing` asks; `up` is what the level axis shows now.
    fn of(read: &Read, held: Option<&Held>, (drawing, up): (&Drawing, Option<[f64; 2]>)) -> Result<Self, DataError> {
        let spectrum = &read.spectrum;
        let average = held.filter(|_| drawing.average).map(|held| &held.average);
        let highest = Some(held.map_or(&spectrum.highest, |held| &held.highest)).filter(|_| drawing.highest);
        let listed = average.unwrap_or(&spectrum.channels).get(drawing.channel).map_or(&[][..], Vec::as_slice);
        let tones = Tones::of(spectrum, listed, (read.ask.settings, drawing.fundamental));
        #[expect(clippy::cast_possible_truncation, reason = "a power, as a bin holds it")]
        let carrier = tones.fundamental().map(|tone| sw_sound::level(tone.power.get() as f32));
        let offset = drawing.reference.offset(spectrum.bin_width(), carrier);
        let series =
            |channels: &[Vec<f32>]| channels.iter().map(|powers| series_of(spectrum, powers, offset)).collect::<Result<Vec<_>, _>>();
        let kept = drawing.kept.as_ref().map_or(Ok(Vec::new()), |kept| {
            let of = &kept.read.spectrum;
            // at the level it had: only the density depends on its own bins
            let offset = drawing.reference.offset(of.bin_width(), carrier);
            of.channels.iter().map(|powers| series_of(of, powers, offset)).collect()
        })?;
        let floor: Vec<[f64; 2]> = tones
            .floor
            .iter()
            .map(|(at, power)| [at.get(), (10.0 * power.get().log10()).max(FLOOR_DB) + offset])
            .collect();
        let tested = highest.or(average).unwrap_or(&spectrum.channels);
        let half = spectrum.hertz() / 2.0;
        Ok(Self {
            reference: drawing.reference,
            of_tones: drawing.reference.of_tones().offset(spectrum.bin_width(), carrier),
            level: series(&spectrum.channels)?,
            average: average.map_or(Ok(Vec::new()), |held| series(held))?,
            highest: highest.map_or(Ok(Vec::new()), |held| series(held))?,
            kept,
            passed: passed(spectrum, tested, (&drawing.limits, offset)),
            across: [if spectrum.complex { -half } else { 0.0 }, half],
            least: spectrum.bin_width(),
            up: range((spectrum, offset), (&floor, &drawing.limits), up),
            floor: (!floor.is_empty())
                .then(|| Series::new(floor.iter().map(|at| at[0]).collect::<Column>(), floor.iter().map(|at| at[1]).collect::<Column>()))
                .transpose()?,
            tones,
        })
    }
}

/// The level of each bin of `powers`, a channel of `spectrum`, with `offset` added, against its frequency.
fn series_of(spectrum: &Spectrum, powers: &[f32], offset: f64) -> Result<Series, DataError> {
    let across = Column::Even {
        start: spectrum.frequency(0),
        step: spectrum.bin_width(),
        len: powers.len(),
    };
    let level = |power: &f32| sw_sound::level(*power).max(FLOOR_DB) + offset;
    Series::new(across, powers.iter().map(level).collect::<Column>())
}

/// The limits that a channel of `channels` passes, each where it does so the most.
fn passed(spectrum: &Spectrum, channels: &[Vec<f32>], (limits, offset): (&[Limit], f64)) -> Vec<Excess> {
    let worst = |(nth, limit): (usize, &Limit)| {
        let [from, to] = limit.between.map(|at| at / spectrum.bin_width() + spectrum.zero_bin() as f64);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a float cast saturates; cut to the bins"
        )]
        let bins = from.ceil() as usize..(to.floor() as usize).saturating_add(1);
        let within = channels.iter().flat_map(|powers| {
            let bins = bins.start.min(powers.len())..bins.end.min(powers.len());
            let first = bins.start;
            powers
                .get(bins)
                .unwrap_or_default()
                .iter()
                .enumerate()
                .map(move |(nth, power)| (first + nth, *power))
        });
        let (bin, power) = within.max_by(|a, b| a.1.total_cmp(&b.1))?;
        let by = sw_sound::level(power) + offset - limit.level;
        (by > 0.0).then(|| Excess { limit: nth, at: spectrum.frequency(bin), by })
    };
    limits.iter().enumerate().filter_map(worst).collect()
}

/// The ends of the level axis: from below the noise `floor` to full scale or the strongest bin, the `limits` in it. The
/// axis shown `before` stays while it fits.
fn range((spectrum, offset): (&Spectrum, f64), (floor, limits): (&[[f64; 2]], &[Limit]), before: Option<[f64; 2]>) -> [f64; 2] {
    let limits = || limits.iter().map(|limit| limit.level);
    let strongest = spectrum.highest.iter().flatten().copied().fold(0.0, f32::max);
    let low = floor
        .iter()
        .map(|at| at[1] - UNDER_FLOOR_DB)
        .chain(limits())
        .fold(offset, f64::min)
        .max(FLOOR_DB + offset);
    let high = limits().fold((sw_sound::level(strongest) + offset).max(offset), f64::max);
    let ends = [
        (low / RANGE_STEP_DB).floor() * RANGE_STEP_DB,
        (high / RANGE_STEP_DB).ceil() * RANGE_STEP_DB,
    ];
    let ends = [ends[0].min(ends[1] - RANGE_STEP_DB), ends[1]];
    let fits = |old: &[f64; 2]| old[0] <= ends[0] && old[1] >= ends[1] && old[1] - old[0] <= ends[1] - ends[0] + RANGE_SPARE_DB;
    before.filter(fits).unwrap_or(ends)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::ww_si::exact_units::Ratio64;

    /// A spectrum of `powers` at 48 kHz, each bin once as high as twice its mean.
    fn spectrum(powers: Vec<f32>) -> Spectrum {
        let fft = u32::try_from((powers.len() - 1) * 2).expect("small");
        Spectrum {
            rate: Ratio64::int(48_000).expect("a rate"),
            complex: false,
            fft: Count::new(fft),
            frames: Count::new(1),
            samples: Count::new(u64::from(fft)),
            held: Count::new(u64::from(fft)),
            span: TickSpan::new(Tick(0), Tick(1)).expect("in order"),
            highest: vec![powers.iter().map(|power| power * 2.0).collect()],
            channels: vec![powers],
        }
    }

    #[test]
    fn the_average_weighs_each_frame_alike_and_the_highest_stays() {
        let first = Held::of(&spectrum(vec![1.0, 4.0, 1.0]));
        let mut second = spectrum(vec![4.0, 1.0, 1.0]);
        second.frames = Count::new(3);
        let both = first.and(&second);
        assert_eq!(both.average, [[3.25, 1.75, 1.0]]);
        assert_eq!(both.highest, [[8.0, 8.0, 2.0]]);
        let other = both.and(&spectrum(vec![1.0; 5]));
        assert_eq!(other.average, [[1.0; 5]], "another FFT starts anew");
    }

    #[test]
    fn a_limit_passed_tells_where_and_by_how_much() {
        let mut powers = vec![1e-6; 25];
        powers[10] = 1e-2;
        let of = spectrum(powers);
        let limit = |between, level| Limit { between, level };
        let limits = [limit([5_000.0, 24_000.0], -30.0), limit([0.0, 5_000.0], -30.0)];
        let passed = passed(&of, &of.channels, (&limits, 0.0));
        assert_eq!(passed.len(), 1, "{passed:?}");
        assert_eq!((passed[0].limit, passed[0].at), (0, 10_000.0));
        assert!((passed[0].by - 10.0).abs() < 1e-4, "{}", passed[0].by);
    }

    #[test]
    fn the_level_axis_holds_still_while_what_it_shows_changes_a_little() {
        let of = spectrum(vec![1e-6; 25]);
        let ends = |floor: f64, before| range((&of, 0.0), (&[[0.0, floor]], &[]), before);
        let first = ends(-91.0, None);
        assert_eq!(first, [-120.0, 0.0]);
        assert_eq!(ends(-85.0, Some(first)), first);
        assert_eq!(ends(-101.0, Some(first)), [-130.0, 0.0], "more is shown at once");
        assert_eq!(ends(-50.0, Some(first)), [-70.0, 0.0], "much less closes in");
    }

    #[test]
    fn millions_of_bins_are_a_line_of_their_levels() {
        let mut powers = vec![1e-6f32; (1 << 20) + 1];
        powers[123_456] = 1.0;
        let of = spectrum(powers);
        let line = series_of(&of, &of.channels[0], 3.0).expect("a line");
        assert_eq!(line.point(123_456), [of.frequency(123_456), 3.0]);
        assert_eq!(line.len(), (1 << 20) + 1);
    }
}

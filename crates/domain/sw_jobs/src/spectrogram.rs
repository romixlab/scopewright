//! `session.analyses.start` of a spectrogram: the spectrogram of a series track as a job (TL-10): a sound, an
//! ADC, any numbers at a steady rate.
//!
//! The job is one of the analyses (module `analysis`): a spectrogram per run of the track, a part of its lane read in
//! batches, its time steps shown over its grid track as they come, which the timeline draws as a heat-map lane. Over a
//! run still recorded it goes on to the newest sample until the run ends (TL-315). A project saved with one lists it
//! again when opened (TL-13): its run's record names the input and the settings.

use crate::analysis::{self, Entry, Found, Kind, Stepped};
use crate::offer::{Offer, choice};
use crate::work::{Host, Reply, settings_refused};
use eventfull_core::{ClockSpan, TrackKindOwned};
use std::num::NonZeroUsize;
use std::sync::{Arc, LazyLock};
use sw_api_types::{ActorId, RunId, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::{Store, describe};
use sw_capture::{Captures, TickSpan};
use sw_producers::recorded;
use sw_session_api::{
    JobId, ResultLane, SPECTROGRAMS_MAX, SessionError, SpectrogramInfo, SpectrogramSettings, SpectrumEngine, SpectrumWindow,
};
use sw_sound::{EngineKind, SoundError, Spectrogram, SpectrogramThreads, SpectrogramThreadsError, WindowKind};
use wire_weaver::call::{CallError, Error};
use ww_si::Count;
use ww_si::exact_units::format::{Digits, Format};
use ww_si::exact_units::units::{Hertz, Second};
use ww_si::exact_units::{Fraction, Ratio64, Unit as _};
use ww_si::units::Sample;

/// The name of a spectrogram job's task.
pub const TASK: &str = "sw-spectrogram";
/// The id of Analyse ▸ Spectrogram.
pub const SPECTROGRAM: &str = "analyse.spectrogram";
/// The id of Compute on a spectrogram's lane: the parts of the runs that wait (TL-244).
pub const COMPUTE: &str = "spectrogram.compute";
/// The id of Remove on a spectrogram's lane.
pub const REMOVE: &str = "spectrogram.remove";
/// Samples of the input a job reads between two looks at its stop flag: about a second at 192 kHz.
const BATCH: Count<Sample, u64> = Count::new(1 << 18);
/// Most threads the spectrograms compute on; they take at most half the machine's.
const THREADS_MAX: usize = 8;
/// The threads every spectrogram of the process computes on, started with the first and kept: one pool, so
/// spectrograms side by side share the machine's half instead of each taking it.
static THREADS: LazyLock<Result<SpectrogramThreads, SpectrogramThreadsError>> = LazyLock::new(|| SpectrogramThreads::new(threads().get()));
/// The FFT sizes offered wherever one is chosen, in points: a spectrogram's menu and the Spectrum view (TL-291).
pub const FFT_SIZES: [Count<Sample, u32>; 16] = [
    Count::new(256),
    Count::new(512),
    Count::new(1024),
    Count::new(2048),
    Count::new(4096),
    Count::new(8192),
    Count::new(16_384),
    Count::new(32_768),
    Count::new(65_536),
    Count::new(131_072),
    Count::new(262_144),
    Count::new(524_288),
    Count::new(1_048_576),
    Count::new(2_097_152),
    Count::new(4_194_304),
    Count::new(8_388_608),
];
/// Most channels a spectrogram's Channel submenu, and the switch in its lane's head, lists.
pub const CHANNELS_MAX: u32 = 64;
/// Significant digits of a frame's length in an FFT size's hover.
const FRAME_DIGITS: u8 = 3;
/// Significant digits of a rate that is no whole number of hertz there.
const RATE_DIGITS: u8 = 6;
/// The overlaps a spectrogram's menu offers, in eighths of its FFT, with their names.
pub(crate) const OVERLAPS: [(u32, &str); 4] = [(0, "None"), (4, "50 %"), (6, "75 %"), (7, "87.5 %")];
/// The windows a spectrogram's menu offers, with their names and what they do.
pub(crate) const WINDOWS: [(SpectrumWindow, &str, &str); 3] = [
    (SpectrumWindow::Rectangular, "Rectangular", "No weighing: the narrowest peaks, sidelobes at -13 dB"),
    (SpectrumWindow::Hann, "Hann", "Sidelobes at -31 dB: the usual choice"),
    (
        SpectrumWindow::BlackmanHarris,
        "Blackman-Harris",
        "Wider peaks, sidelobes under -92 dB: faint tones beside loud ones",
    ),
];
/// The engines a spectrogram's menu offers, with their names and what they do.
pub(crate) const ENGINES: [(SpectrumEngine, &str, &str); 2] = [
    (
        SpectrumEngine::RustFft,
        "rustfft",
        "Fast, with SIMD; its last bits depend on the CPU. The default for display",
    ),
    (SpectrumEngine::Exact, "Exact", "The same bits on every machine, slower: for results to compare"),
];

/// The spectrogram analysis.
pub(crate) static KIND: Kind<SpectrogramSettings> = Kind {
    path: "session.analyses.start",
    phase: "computing",
    task: TASK,
    producer: sw_sound::SPECTROGRAM_PRODUCER,
    max: SPECTROGRAMS_MAX,
    results: |work| &work.spectrograms,
    found,
    save: |settings| settings.spectrogram.save,
    added: |settings| settings.spectrogram.added,
    reads,
    live: true,
};

/// A spectrogram being computed, and the time steps it wrote.
struct Computing {
    spectrogram: Spectrogram,
    steps: u64,
}

impl analysis::Producer for Computing {
    type Error = SoundError;

    fn run(&self) -> RunId {
        self.spectrogram.run()
    }

    fn written(&self) -> u64 {
        self.steps
    }

    fn step(&mut self) -> Result<Stepped, SoundError> {
        let read = self.spectrogram.step(BATCH)?;
        self.steps = read.steps;
        Ok(Stepped::of(read.read, read.total))
    }

    fn show_over(&mut self, ranges: &[ClockSpan]) -> Result<(), SoundError> {
        self.spectrogram.show_over(ranges)
    }

    fn finish(self) -> Result<u64, SoundError> {
        self.spectrogram.finish().map(|()| self.steps)
    }
}

/// The spectrogram run `run` of the captures' store holds; `None` for another run or settings the wire cannot say.
fn found(captures: &Captures, run: RunId) -> Option<Found<SpectrogramSettings>> {
    let store = captures.store();
    let (input, settings) = recorded::input_of::<sw_sound::SpectrogramSettings>(store, run, sw_sound::SPECTROGRAM_PRODUCER)?;
    let described = store.described(run).ok()?;
    let track = described.tracks.values().next().map(describe::track_def_id)?;
    let held = store.read_run(run).ok()?;
    let steps = held.chain_of(track).grid_index(track).map_or(0, |index| index.items().end);
    Found::of((input, settings.span), wire(settings)?, (track, steps), captures)
}

/// Computes the spectrogram of lane `lane` of `input`'s track with `settings` as jobs of `actor`, a part per run on
/// it (TL-244): the parts it lacks with its own settings, else every part anew. No lane: a new one beside those the
/// track has (TL-249), over `span` alone where one is given (TL-255). The job of `input`'s part.
pub fn start<H: Host>(
    session: (&Arc<H>, ActorId),
    (input, lane, span): (TrackRef, Option<ResultLane>, Option<TimeRange>),
    settings: SpectrogramSettings,
) -> Reply<JobId> {
    analysis::lane::start(&KIND, session, (input, (lane, span), settings), part)
}

/// Computes the spectrogram of `input`'s run alone, a part of lane `lane` over `span`, in place of one computed
/// before.
pub(crate) fn part<H: Host>(
    (session, actor): (&Arc<H>, ActorId),
    input: TrackRef,
    (lane, span, settings): (ResultLane, Option<TimeRange>, SpectrogramSettings),
) -> Reply<JobId> {
    if let Some(why) = settings.refused() {
        return Err(settings_refused(why));
    }
    let captures = session.tapes().captures().clone();
    let channels = channels_of(captures.store(), input);
    if channels.is_some_and(|channels| settings.channel >= channels) {
        return Err(settings_refused("the track has no such channel"));
    }
    analysis::start(&KIND, (session, actor), (input, (lane, span), settings), |captures, options, window| {
        let input = (input.run, input.track);
        let settings = (producer(settings, (lane, window.read)), options);
        let threads = THREADS.as_ref().map_err(threads_refused)?.clone();
        let begun = Spectrogram::begin(captures, input, settings, (window.range, threads));
        let spectrogram = begun.map_err(|error| refused(&error))?;
        let track = spectrogram.output();
        Ok((Computing { spectrogram, steps: 0 }, track))
    })
}

/// Computes again the part of a lane a project's recipe names: its producer's `settings` in shrink_wrap bytes, over
/// `input`, on the lane they name.
// spirit-level: allow(near-duplicate-fns) a kind's own entry point: one call into span::of_recipe_settings, as bursts'
pub(crate) fn again<H: Host>(session: (&Arc<H>, ActorId), input: TrackRef, settings: &[u8]) -> Reply<JobId> {
    let read = |settings: &sw_sound::SpectrogramSettings| settings.span;
    let (lane, span, settings) = analysis::span::of_recipe_settings(&**session.0, (input.run, settings), (read, wire))?;
    part(session, input, (lane, span, settings))
}

/// The session's spectrograms, of its store now.
pub fn list<H: Host>(session: &H) -> Vec<SpectrogramInfo> {
    analysis::list(&KIND, session, info)
}

/// What `session.analyses.list` says of `entry`.
// spirit-level: allow(near-duplicate-fns) a struct literal of SpectrogramInfo, whose count of steps bursts::info lacks
fn info(entry: &Entry<SpectrogramSettings>) -> SpectrogramInfo {
    SpectrogramInfo {
        input: entry.input,
        lane: entry.lane,
        settings: entry.settings,
        job: entry.job,
        steps: Count::new(entry.written),
        span: entry.span,
        output: entry.output,
    }
}

/// Drops lane `lane` of the spectrograms of `input`'s track, every part: their jobs are cancelled and their runs
/// hidden.
pub fn drop_one<H: Host>(session: &H, (input, lane): (TrackRef, ResultLane)) -> Reply<()> {
    analysis::drop_one(&KIND, session, (input, lane))
}

/// Drops the spectrograms of the tracks of `runs`, the runs of a tape removed.
pub(crate) fn drop_of_runs<H: Host>(session: &H, runs: &[RunId]) {
    analysis::drop_of_runs(&KIND, session, runs);
}

/// The sound track `track` of a run the store shows; `None` for a track that holds no sound file's samples.
pub fn sound_of(store: &Store, track: TrackId) -> Option<TrackRef> {
    let runs = crate::analysis::runs_over(store, track).into_iter();
    runs.map(|run| TrackRef { run, track }).find(|input| is_sound(store, *input))
}

/// The series track `track` of a run the store shows; `None` for a track that is no series a spectrogram reads.
pub fn series_of(store: &Store, track: TrackId) -> Option<TrackRef> {
    let runs = crate::analysis::runs_over(store, track).into_iter();
    runs.map(|run| TrackRef { run, track }).find(|input| reads(store, *input))
}

/// Whether `input` is a series a spectrogram reads in `store`.
fn reads(store: &Store, input: TrackRef) -> bool {
    let described = store.described(input.run);
    described.is_ok_and(|described| described.track_by_id(input.track).is_some_and(sw_sound::reads_spectrogram))
}

/// The channels of series track `input` in `store`; `None` where its run cannot be read.
pub(crate) fn channels_of(store: &Store, input: TrackRef) -> Option<u32> {
    sw_producers::bursts::Bursts::channels_of(store, (input.run, input.track))
}

/// Whether `input` holds a sound file's samples in `store`.
fn is_sound(store: &Store, input: TrackRef) -> bool {
    let Ok(described) = store.described(input.run) else { return false };
    let mut tracks = described.tracks.values();
    tracks.any(|def| sw_sound::is_sound(def) && describe::track_def_id(def) == input.track)
}

/// A series lane's Analyse ▸ Spectrogram; one more beside those it has is a lane of its own (TL-249).
pub fn analyse_entry() -> Offer {
    Offer {
        id: SPECTROGRAM.to_owned(),
        label: "Spectrogram".to_owned(),
        hover: "Computes this track's spectrogram in the background, as a heat-map lane right under it: FFT of 4096 \
                points, Hann window, 75 % overlap. A track still recorded is followed live. Its settings are in that lane's menu. Another beside one it has is \
                a lane of its own, with its own settings to compare."
            .to_owned(),
        off: None,
        menu: vec![crate::offer::ANALYSE.to_owned()],
        checked: None,
    }
}

/// A spectrogram lane's entries: its settings, ticked where they hold, and Remove. An FFT size's hover gives its
/// frame's length at `rate`, the input's in samples a second, where it is known; the Channel submenu lists the input's
/// `channels` where it has several (TL-284).
pub fn settings_entries(spectrogram: &SpectrogramInfo, running: bool, (rate, channels): (Option<Ratio64>, Option<u32>)) -> Vec<Offer> {
    let now = spectrogram.settings;
    let again = if running {
        "It is being computed: a change starts it again."
    } else {
        "A change computes it again."
    };
    let mut entries = Vec::new();
    for points in FFT_SIZES.map(Count::get) {
        let frame = rate
            .and_then(|rate| frame_words(Count::new(points), rate))
            .map_or_else(String::new, |at| format!(", {at}"));
        entries.push(choice(
            format!("spectrogram.fft.{points}"),
            format!("{points} points"),
            format!(
                "Frames of {points} samples{frame}: {} frequency bins, finer in frequency and coarser in time as it grows. \
                 {again}",
                points / 2 + 1
            ),
            ("FFT size", now.fft.get() == points),
        ));
    }
    for (eighths, name) in OVERLAPS {
        let hover = format!("Each frame shares {name} of its samples with the one before: more steps in time. {again}");
        let holds = now.overlap.get() == overlap_of(now.fft.get(), eighths);
        entries.push(choice(format!("spectrogram.overlap.{eighths}"), name.to_owned(), hover, ("Overlap", holds)));
    }
    for (window, name, does) in WINDOWS {
        let id = format!("spectrogram.window.{}", window_key(window));
        entries.push(choice(id, name.to_owned(), format!("{does}. {again}"), ("Window", now.window == window)));
    }
    for (engine, name, does) in ENGINES {
        let id = format!("spectrogram.engine.{}", engine_key(engine));
        entries.push(choice(id, name.to_owned(), format!("{does}. {again}"), ("Engine", now.engine == engine)));
    }
    for channel in channels_listed(channels, now.channel) {
        let hover = format!("Reads channel {} of the track alone. {again}", channel + 1);
        entries.push(choice(
            channel_id(channel),
            format!("Channel {}", channel + 1),
            hover,
            ("Channel", now.channel == channel),
        ));
    }
    entries.push(Offer {
        id: REMOVE.to_owned(),
        label: "Remove spectrogram".to_owned(),
        hover: "Stops computing it and takes its lane off the timeline; Analyse ▸ Spectrogram on the track makes it again".to_owned(),
        off: None,
        menu: Vec::new(),
        checked: None,
    });
    entries
}

/// The channels a spectrogram reading `now` of a sound of `channels` offers, from 0: none for a sound of one, at most
/// [CHANNELS_MAX] and `now` past them.
pub(crate) fn channels_listed(channels: Option<u32>, now: u32) -> impl Iterator<Item = u32> {
    let listed = channels.filter(|channels| *channels > 1).unwrap_or(0).min(CHANNELS_MAX);
    (0..listed).chain((listed > 0 && now >= listed).then_some(now))
}

/// The id of the entry that has a spectrogram read `channel` of its sound, from 0 ([changed]).
pub(crate) fn channel_id(channel: u32) -> String {
    format!("spectrogram.channel.{channel}")
}

/// How long a frame of `points` lasts at `rate` samples a second, and that rate: `85.3 ms at 48 kHz`.
fn frame_words(points: Count<Sample, u32>, rate: Ratio64) -> Option<String> {
    let (samples, seconds) = rate.parts();
    let length = Fraction::checked_new(i128::from(points.get()) * i128::from(seconds), u128::from(samples))?;
    let length = Format::new().digits(Digits::significant(FRAME_DIGITS)).value(length, &Second::EXPR);
    let digits = if seconds == 1 {
        Digits::All
    } else {
        Digits::significant(RATE_DIGITS)
    };
    let rate = Format::new()
        .digits(digits)
        .value(Fraction::checked_new(i128::from(samples), u128::from(seconds))?, &Hertz::EXPR);
    Some(format!("{length} at {rate}"))
}

/// The rate of series track `input` in `store`, in samples a second; `None` where its run cannot be read.
pub(crate) fn rate_of(store: &Store, input: TrackRef) -> Option<Ratio64> {
    let described = store.described(input.run).ok()?;
    let def = described.track_by_id(input.track)?;
    let TrackKindOwned::Series(series) = &def.kind else { return None };
    let clock = described.clocks.get(&def.clock.get())?;
    clock.ticks_per_second().checked_div(series.period)
}

/// `settings` with the change of entry `id`; `None` for an id of no setting.
pub fn changed(settings: SpectrogramSettings, id: &str) -> Option<SpectrogramSettings> {
    let (kind, value) = id.strip_prefix("spectrogram.")?.split_once('.')?;
    match kind {
        "fft" => with_fft(settings, value),
        "overlap" => with_overlap(settings, value),
        "window" => window_of(value).map(|window| SpectrogramSettings { window, ..settings }),
        "engine" => engine_of(value).map(|engine| SpectrogramSettings { engine, ..settings }),
        "channel" => value.parse().ok().map(|channel| SpectrogramSettings { channel, ..settings }),
        _ => None,
    }
}

/// `settings` with an FFT of `points`, the overlap keeping its share of the frame.
fn with_fft(settings: SpectrogramSettings, points: &str) -> Option<SpectrogramSettings> {
    let points: u32 = points.parse().ok()?;
    let eighths = (settings.overlap.get().saturating_mul(8) / settings.fft.get().max(1)).min(7);
    Some(SpectrogramSettings {
        fft: Count::new(points),
        overlap: Count::new(overlap_of(points, eighths)),
        ..settings
    })
}

/// `settings` with an overlap of `eighths` of the FFT.
fn with_overlap(settings: SpectrogramSettings, eighths: &str) -> Option<SpectrogramSettings> {
    let overlap = Count::new(overlap_of(settings.fft.get(), eighths.parse().ok()?));
    Some(SpectrogramSettings { overlap, ..settings })
}

/// The window of key `key`.
fn window_of(key: &str) -> Option<SpectrumWindow> {
    WINDOWS.iter().map(|w| w.0).find(|w| window_key(*w) == key)
}

/// The engine of key `key`.
fn engine_of(key: &str) -> Option<SpectrumEngine> {
    ENGINES.iter().map(|e| e.0).find(|e| engine_key(*e) == key)
}

/// Samples of overlap that are `eighths` of an FFT of `points`.
const fn overlap_of(points: u32, eighths: u32) -> u32 {
    points / 8 * eighths
}

/// A window's key in an entry's id.
fn window_key(window: SpectrumWindow) -> &'static str {
    match window {
        SpectrumWindow::Rectangular => "rectangular",
        SpectrumWindow::BlackmanHarris => "blackman-harris",
        SpectrumWindow::Hann | SpectrumWindow::Unknown(_) => "hann",
    }
}

/// An engine's key in an entry's id.
fn engine_key(engine: SpectrumEngine) -> &'static str {
    match engine {
        SpectrumEngine::Exact => "exact",
        SpectrumEngine::RustFft | SpectrumEngine::Unknown(_) => "rustfft",
    }
}

/// The producer's settings for those of the wire, of the result on lane `lane` that reads `span` of its input alone.
fn producer(settings: SpectrogramSettings, (lane, span): (ResultLane, Option<TickSpan>)) -> sw_sound::SpectrogramSettings {
    let window = match settings.window {
        SpectrumWindow::Rectangular => WindowKind::Rectangular,
        SpectrumWindow::BlackmanHarris => WindowKind::BlackmanHarris,
        SpectrumWindow::Hann | SpectrumWindow::Unknown(_) => WindowKind::Hann,
    };
    let engine = match settings.engine {
        SpectrumEngine::Exact => EngineKind::Exact,
        SpectrumEngine::RustFft | SpectrumEngine::Unknown(_) => EngineKind::RustFft,
    };
    sw_sound::SpectrogramSettings {
        window,
        engine,
        instance: lane.0,
        span,
        channel: settings.channel,
        ..sw_sound::SpectrogramSettings::stft(settings.fft.get(), settings.overlap.get())
    }
}

/// The wire's settings for those of the producer and the result lane their instance names; `None` for those
/// [producer] does not make or the wire refuses. How
/// the grid stores its cells (tiles, precision, overviews) is left aside: a project saved before eventfull's compact
/// form (its AX-26) keeps its recipe.
fn wire(settings: sw_sound::SpectrogramSettings) -> Option<(ResultLane, SpectrogramSettings)> {
    let window = match settings.window {
        WindowKind::Rectangular => SpectrumWindow::Rectangular,
        WindowKind::Hann => SpectrumWindow::Hann,
        WindowKind::BlackmanHarris => SpectrumWindow::BlackmanHarris,
        WindowKind::Unknown(_) => return None,
    };
    let engine = match settings.engine {
        EngineKind::Exact => SpectrumEngine::Exact,
        EngineKind::RustFft => SpectrumEngine::RustFft,
        EngineKind::Unknown(_) => return None,
    };
    let stft = settings.overlap == 0;
    let overlap = settings.fft.checked_sub(settings.step).filter(|_| stft && settings.step > 0)?;
    let wire = SpectrogramSettings {
        fft: Count::new(settings.fft),
        window,
        overlap: Count::new(overlap),
        engine,
        channel: settings.channel,
    };
    wire.refused().is_none().then_some((ResultLane(settings.instance), wire))
}

/// Threads of the spectrograms' pool: half the machine's, at least one, at most [THREADS_MAX].
fn threads() -> NonZeroUsize {
    let machine = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);
    NonZeroUsize::new((machine / 2).clamp(1, THREADS_MAX)).unwrap_or(NonZeroUsize::MIN)
}

/// The answer to a spectrogram whose threads did not start.
fn threads_refused(error: &SpectrogramThreadsError) -> CallError<SessionError> {
    analysis::failed(&KIND, error);
    Error::internal(error.to_string()).into()
}

/// The answer to a spectrogram that did not begin.
fn refused(error: &SoundError) -> CallError<SessionError> {
    analysis::failed(&KIND, error);
    match error {
        SoundError::Spectrogram(sw_sound::SpectrogramError::Input(_)) => CallError::Api(SessionError::NotSeries),
        SoundError::Spectrogram(sw_sound::SpectrogramError::Settings(_)) => settings_refused("settings the producer refuses"),
        other => Error::internal(other.to_string()).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wire_reads_back_the_settings_it_gave_the_producer() {
        let settings = SpectrogramSettings {
            fft: Count::new(1024),
            window: SpectrumWindow::BlackmanHarris,
            overlap: Count::new(768),
            engine: SpectrumEngine::Exact,
            channel: 1,
        };
        assert_eq!(
            wire(producer(settings, (ResultLane(3), None))),
            Some((ResultLane(3), settings)),
            "the same settings and lane"
        );
        assert_eq!(
            wire(producer(SpectrogramSettings::DEFAULT, (ResultLane(0), None))),
            Some((ResultLane(0), SpectrogramSettings::DEFAULT)),
            "the default"
        );
        let saved_before = sw_sound::SpectrogramSettings {
            tile_bins: 4,
            overviews: true,
            ..producer(SpectrogramSettings::DEFAULT, (ResultLane(0), None))
        };
        assert_eq!(
            wire(saved_before),
            Some((ResultLane(0), SpectrogramSettings::DEFAULT)),
            "a grid of the form before, same recipe"
        );
        let welch = sw_sound::SpectrogramSettings::averaged(1024, 4096, 512);
        assert_eq!(wire(welch), None, "an average the wire cannot say");
    }

    #[test]
    fn a_new_fft_size_keeps_the_overlaps_share() {
        let at = SpectrogramSettings::DEFAULT;
        let next = changed(at, "spectrogram.fft.1024").expect("a setting");
        assert_eq!((next.fft.get(), next.overlap.get()), (1024, 768), "three quarters still");
        let none = changed(at, "spectrogram.overlap.0").expect("a setting");
        assert_eq!(none.overlap.get(), 0, "no overlap");
        let window = changed(at, "spectrogram.window.blackman-harris").expect("a setting");
        assert_eq!(window.window, SpectrumWindow::BlackmanHarris);
        let engine = changed(at, "spectrogram.engine.exact").expect("a setting");
        assert_eq!(engine.engine, SpectrumEngine::Exact);
        assert!(changed(at, "spectrogram.window.square").is_none(), "no such window");
        assert!(changed(at, "analyse.spectrogram").is_none(), "no setting");
    }

    #[test]
    fn every_offered_setting_is_taken_and_ticked_once_per_menu() {
        let info = SpectrogramInfo {
            span: None,
            input: TrackRef { run: RunId { record: [1; 16], nonce: 1 }, track: TrackId(1) },
            lane: ResultLane(0),
            settings: SpectrogramSettings::DEFAULT,
            job: Some(JobId(0)),
            steps: Count::new(0),
            output: TrackRef { run: RunId { record: [2; 16], nonce: 2 }, track: TrackId(1) },
        };
        let entries = settings_entries(&info, false, (Ratio64::int(48_000), Some(2)));
        for menu in ["FFT size", "Overlap", "Window", "Engine", "Channel"] {
            let ticked = entries.iter().filter(|e| e.menu == [menu] && e.checked == Some(true)).count();
            assert_eq!(ticked, 1, "{menu}");
        }
        for entry in entries.iter().filter(|e| e.id != REMOVE) {
            let next = changed(info.settings, &entry.id).expect("a setting");
            assert_eq!(next.refused(), None, "{}", entry.id);
        }
    }

    #[test]
    fn the_fft_sizes_reach_8m_points_each_hover_giving_its_frame_at_the_sound_rate() {
        let info = SpectrogramInfo {
            span: None,
            input: TrackRef { run: RunId { record: [1; 16], nonce: 1 }, track: TrackId(1) },
            lane: ResultLane(0),
            settings: SpectrogramSettings::DEFAULT,
            job: None,
            steps: Count::new(0),
            output: TrackRef { run: RunId { record: [2; 16], nonce: 2 }, track: TrackId(1) },
        };
        let entries = settings_entries(&info, false, (Ratio64::int(48_000), Some(2)));
        let hover = |points: u32| {
            let id = format!("spectrogram.fft.{points}");
            entries.iter().find(|e| e.id == id).map(|e| e.hover.clone()).expect("an FFT size")
        };
        assert!(
            hover(4096).starts_with("Frames of 4096 samples, 85.3 ms at 48 kHz: 2049 frequency bins"),
            "{}",
            hover(4096)
        );
        assert!(
            hover(8_388_608).starts_with("Frames of 8388608 samples, 175 s at 48 kHz: 4194305"),
            "{}",
            hover(8_388_608)
        );
        assert_eq!(FFT_SIZES.last().copied(), Some(sw_session_api::FFT_MAX), "the menu reaches the most points");
        let unknown = settings_entries(&info, false, (None, None));
        let plain = unknown.iter().find(|e| e.id == "spectrogram.fft.4096").expect("an FFT size");
        assert!(plain.hover.starts_with("Frames of 4096 samples: 2049"), "{}", plain.hover);
    }
}

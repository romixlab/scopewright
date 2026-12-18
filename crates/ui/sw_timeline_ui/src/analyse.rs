//! Analyses of a track from its lane's menu (TL-10). A sound lane's menu offers Analyse ▸ Spectrogram; the spectrogram
//! then shows as a heat-map lane right under its sound, and its own menu holds its settings: FFT size, window, overlap
//! and engine, each ticked where it holds, and Remove. A change of settings computes it again. Any series lane's menu
//! offers Analyse ▸ Bursts too (TL-15, module `bursts`), and any events lane's Analyse ▸ Rate (TL-17, module `rate`),
//! Table (TL-18) and Histogram (TL-19): those two open a widget of the layout bound to the track, with
//! `layouts.open_widget`.
//!
//! Every entry runs a command of the session through the gate, as the person at the window, so an agent can do the
//! same (AI-1); the lanes show what the store holds. The panel reads the spectrograms, the bursts, their presets and
//! the rates when the session's change feed tells of a job, never blocking a frame.

use crate::{bursts, rate};
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api::sw_session_api::{
    BurstsInfo, BurstsPresetOwned, ChangeKind, JobId, JobStateOwned, RateInfoOwned, SpectrogramInfo, SpectrogramSettings, SpectrumEngine,
    SpectrumWindow,
};
use sw_api_types::ww_si::prefix::Micro;
use sw_api_types::ww_si::{Count, Nanos};
use sw_api_types::{RunId, TrackId, TrackRef};
use sw_capture::eventfull_store::{Store, describe};
use sw_jobs::Bursts;
use sw_panels::{Api, Changes};
use ve_basics::calls::Feed;
use ww_api::prelude::MaxLen;

/// The id of Analyse ▸ Spectrogram.
const SPECTROGRAM: &str = "analyse.spectrogram";
/// The id of Remove on a spectrogram's lane.
const REMOVE: &str = "spectrogram.remove";
/// The id of Analyse ▸ Table.
const TABLE: &str = "analyse.table";
/// The id of Analyse ▸ Histogram.
const HISTOGRAM: &str = "analyse.histogram";
/// The submenu of analyses on a track's lane.
pub(crate) const ANALYSE: &str = "Analyse";
/// The FFT sizes a spectrogram's menu offers, in points.
const FFT_SIZES: [u32; 9] = [256, 512, 1024, 2048, 4096, 8192, 16_384, 32_768, 65_536];
/// The overlaps a spectrogram's menu offers, in eighths of its FFT, with their names.
const OVERLAPS: [(u32, &str); 4] = [(0, "None"), (4, "50 %"), (6, "75 %"), (7, "87.5 %")];
/// The windows a spectrogram's menu offers, with their names and what they do.
const WINDOWS: [(SpectrumWindow, &str, &str); 3] = [
    (SpectrumWindow::Rectangular, "Rectangular", "No weighing: the narrowest peaks, sidelobes at -13 dB"),
    (SpectrumWindow::Hann, "Hann", "Sidelobes at -31 dB: the usual choice"),
    (
        SpectrumWindow::BlackmanHarris,
        "Blackman-Harris",
        "Wider peaks, sidelobes under -92 dB: faint tones beside loud ones",
    ),
];
/// The engines a spectrogram's menu offers, with their names and what they do.
const ENGINES: [(SpectrumEngine, &str, &str); 2] = [
    (
        SpectrumEngine::RustFft,
        "rustfft",
        "Fast, with SIMD; its last bits depend on the CPU. The default for display",
    ),
    (SpectrumEngine::Exact, "Exact", "The same bits on every machine, slower: for results to compare"),
];

/// What the menus know of the session's analyses, from the last read.
#[derive(Debug, Default)]
pub(crate) struct Known {
    spectrograms: Vec<SpectrogramInfo>,
    bursts: Vec<BurstsInfo>,
    /// The presets of the bursts' settings.
    presets: Vec<BurstsPresetOwned>,
    rates: Vec<RateInfoOwned>,
    /// The jobs that run.
    running: Vec<JobId>,
}

/// What a finished call gives the panel.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the analyses and the jobs, or why it failed.
    Read(Result<Known, String>),
    /// A command ended; `what` says it in words.
    Sent { what: String, result: Result<(), String> },
}

/// The lane menus' analyses, and the commands they sent.
pub(crate) struct Analyses {
    api: Api,
    feed: Feed<Done, Changes>,
    /// Shared with the menus the timeline draws.
    known: Arc<Mutex<Known>>,
    /// What the last command that failed, or the last read, came to; shown until the next one succeeds.
    failed: Option<String>,
}

impl Analyses {
    /// The analyses through `api`, the command API behind its gate.
    pub(crate) fn new(api: Api) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), |what| matches!(what, ChangeKind::Jobs)),
            api,
            known: Arc::default(),
            failed: None,
        }
    }

    /// The entries of a lane's menu over `store`, for [eventfull_timeline::widget::Timeline::set_lane_actions].
    pub(crate) fn actions(&self, store: Arc<Store>) -> LaneActions {
        let known = Arc::clone(&self.known);
        Box::new(move |lane| {
            let known = known.lock().unwrap_or_else(PoisonError::into_inner);
            let mut entries = own_entries(&known, &store, lane.track);
            entries.extend(analyse_entries(&known, &store, lane.track));
            entries
        })
    }

    /// Takes the answers of finished calls; reads again when a job moved. Never blocks.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        let api = &self.api;
        for done in self.feed.poll(ctx, || read(api.clone())) {
            match done {
                Done::Read(Ok(known)) => *self.known.lock().unwrap_or_else(PoisonError::into_inner) = known,
                Done::Read(Err(error)) => self.failed = Some(format!("The analyses could not be read: {error}")),
                Done::Sent { what, result } => self.failed = result.err().map(|error| format!("{what} failed: {error}")),
            }
        }
    }

    /// Whether a spectrogram is being computed or bursts are being found: its lane grows.
    pub(crate) fn computing(&self) -> bool {
        !self.known.lock().unwrap_or_else(PoisonError::into_inner).running.is_empty()
    }

    /// What the last command or read that failed came to.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// Runs the command of the entry `chosen` in a lane's menu over `store`.
    pub(crate) fn choose(&mut self, chosen: &LaneActionChosen, store: &Store) {
        let Some((what, call)) = self.command(chosen, store) else { return };
        if self.feed.send(call).is_err() {
            self.failed = Some(format!("{what} was not sent: too many commands wait"));
        }
    }

    /// The command of `chosen`, said in words, as a call to send.
    fn command(&self, chosen: &LaneActionChosen, store: &Store) -> Option<(String, Call)> {
        let api = self.api.clone();
        let track = chosen.track.track;
        match chosen.id.as_str() {
            SPECTROGRAM => {
                let what = "Spectrogram".to_owned();
                let call = compute(api, sound_of(store, track)?, SpectrogramSettings::DEFAULT, what.clone());
                Some((what, Box::pin(call)))
            }
            bursts::BURSTS => Some(bursts::begin(api, bursts::series_of(store, track)?)),
            rate::RATE => Some(rate::begin(api, rate::events_of(store, track)?)),
            TABLE | HISTOGRAM => widget_call(api, &chosen.id, rate::events_of(store, track)?),
            _ => self.of_result(api, chosen),
        }
    }

    /// The command of `chosen` on a result the session already holds: a burst, a rate or a spectrogram.
    fn of_result(&self, api: Api, chosen: &LaneActionChosen) -> Option<(String, Call)> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let track = chosen.track.track;
        if chosen.id.starts_with(bursts::PREFIX) {
            let found = known.bursts.iter().find(|b| b.output.track == track)?;
            return bursts::command(api, found, &known.presets, &chosen.id);
        }
        if chosen.id.starts_with(rate::PREFIX) {
            let found = known.rates.iter().find(|r| r.output.track == track)?;
            return rate::command(api, found, &chosen.id);
        }
        let spectrogram = known.spectrograms.iter().find(|s| s.output.track == track)?;
        let input = spectrogram.input;
        if chosen.id == REMOVE {
            let what = "Remove spectrogram".to_owned();
            return Some((what.clone(), Box::pin(remove(api, input, what))));
        }
        let settings = changed(spectrogram.settings, &chosen.id)?;
        let what = "New spectrogram settings".to_owned();
        Some((what.clone(), Box::pin(compute(api, input, settings, what))))
    }
}

/// The call that opens the table or the histogram `id` on the events of `input`.
fn widget_call(api: Api, id: &str, input: TrackRef) -> Option<(String, Call)> {
    let (kind, what) = match id {
        TABLE => (crate::EVENT_TABLE, "Table"),
        HISTOGRAM => (crate::EVENT_HISTOGRAM, "Histogram"),
        _ => return None,
    };
    Some((what.to_owned(), Box::pin(open(api, kind, input, what.to_owned()))))
}

/// A command sent from a lane's menu.
pub(crate) type Call = std::pin::Pin<Box<dyn std::future::Future<Output = Done> + Send>>;

/// Reads the spectrograms, the bursts, their presets, the rates and the jobs that run.
async fn read(api: Api) -> Done {
    let cx = api.cx();
    let read = async {
        let session = api.session();
        let spectrograms = session.spectrograms(&cx).await.map_err(|e| e.to_string())?.into_inner();
        let bursts = session.bursts(&cx).await.map_err(|e| e.to_string())?.into_inner();
        let presets = session.bursts_presets(&cx).await.map_err(|e| e.to_string())?.into_inner();
        let rates = session.rates(&cx).await.map_err(|e| e.to_string())?.into_inner();
        let jobs = session.jobs(&cx).await.map_err(|e| e.to_string())?.into_inner();
        let running = jobs.iter().filter(|job| job.state == JobStateOwned::Running).map(|job| job.id).collect();
        Ok(Known { spectrograms, bursts, presets, rates, running })
    };
    Done::Read(read.await)
}

/// Computes the spectrogram of `input` with `settings`.
async fn compute(api: Api, input: TrackRef, settings: SpectrogramSettings, what: String) -> Done {
    let result = api.session().spectrogram(&api.cx(), input, settings).await;
    Done::Sent { what, result: result.map(drop).map_err(|e| e.to_string()) }
}

/// Opens a widget of kind `kind` on the events of `input` in the layout.
async fn open(api: Api, kind: &'static str, input: TrackRef, what: String) -> Done {
    let result = match MaxLen::new(kind.to_owned()) {
        Ok(kind) => {
            let opened = api.layouts().open_widget(&api.cx(), kind, Some(WidgetSourceOwned::Track(input))).await;
            opened.map(drop).map_err(|e| e.to_string())
        }
        Err(e) => Err(e.to_string()),
    };
    Done::Sent { what, result }
}

/// Drops the spectrogram of `input`.
async fn remove(api: Api, input: TrackRef, what: String) -> Done {
    let result = api.session().drop_spectrogram(&api.cx(), input).await;
    Done::Sent { what, result: result.map_err(|e| e.to_string()) }
}

/// The runs that draw on the lane of `track` in `store`: those its puts show, then those this process writes that
/// hold it, such as a recording that runs.
pub(crate) fn runs_over(store: &Store, track: TrackId) -> Vec<RunId> {
    let Ok(shown) = store.snapshot() else { return Vec::new() };
    let put: BTreeSet<_> = shown.layers(track).iter().map(|layer| layer.run).collect();
    let written = shown.runs.iter().filter(|(run, written)| !put.contains(run) && written.tracks.contains_key(&track));
    let written: Vec<RunId> = written.map(|(run, _)| *run).collect();
    put.into_iter().chain(written).collect()
}

/// The sound track `track` of a run the store shows; `None` for a track that holds no sound file's samples.
pub(crate) fn sound_of(store: &Store, track: TrackId) -> Option<TrackRef> {
    runs_over(store, track).into_iter().find_map(|run| {
        let described = store.described(run).ok()?;
        let sound = described
            .tracks
            .values()
            .any(|def| def.label == sw_sound::LABEL && describe::track_def_id(def) == track);
        sound.then_some(TrackRef { run, track })
    })
}

/// The entries of the lane of `track` that is an analysis' result: its settings and Remove. None for another lane.
fn own_entries(known: &Known, store: &Store, track: TrackId) -> Vec<LaneAction> {
    let running = |job: Option<JobId>| job.is_some_and(|job| known.running.contains(&job));
    if let Some(spectrogram) = known.spectrograms.iter().find(|s| s.output.track == track) {
        return settings_entries(spectrogram, running(spectrogram.job));
    }
    if let Some(found) = known.bursts.iter().find(|b| b.output.track == track) {
        let channels = Bursts::channels_of(store, (found.input.run, found.input.track));
        return bursts::settings_entries(found, &known.presets, running(found.job), channels);
    }
    if let Some(found) = known.rates.iter().find(|r| r.output.track == track) {
        return rate::settings_entries(found, running(found.job));
    }
    Vec::new()
}

/// The Analyse entries of the lane of `track`: Spectrogram of a sound, Bursts of a series, Rate of events; each off
/// once the track has one.
fn analyse_entries(known: &Known, store: &Store, track: TrackId) -> Vec<LaneAction> {
    let mut entries = Vec::new();
    if let Some(sound) = sound_of(store, track) {
        entries.push(spectrogram_entry(known, sound));
    }
    if let Some(input) = bursts::series_of(store, track) {
        entries.push(bursts::analyse_entry(known.bursts.iter().any(|b| b.input == input)));
    }
    if let Some(input) = rate::events_of(store, track) {
        entries.push(rate::analyse_entry(known.rates.iter().any(|r| r.input == input)));
        entries.extend(view_entries());
    }
    entries
}

/// An events lane's Analyse ▸ Table and Histogram: each opens a widget bound to the track.
fn view_entries() -> [LaneAction; 2] {
    let entry = |id: &str, label: &str, hover: &str| LaneAction {
        id: id.to_owned(),
        label: label.to_owned(),
        hover: hover.to_owned(),
        off: None,
        menu: vec![ANALYSE.to_owned()],
        checked: None,
    };
    [
        entry(
            TABLE,
            "Table",
            "Opens this lane's events as a table, a row each with its fields. A click on a row selects its event here,              and the event under the pointer marks its row.",
        ),
        entry(
            HISTOGRAM,
            "Histogram",
            "Opens the distribution of a number of this lane's events, of their durations or of the gaps between them,              with log-log axes on a tick. A drag across the bars highlights their events here.",
        ),
    ]
}

/// A sound lane's Analyse ▸ Spectrogram, off once it has one.
fn spectrogram_entry(known: &Known, sound: TrackRef) -> LaneAction {
    let has = known.spectrograms.iter().any(|s| s.input == sound);
    LaneAction {
        id: SPECTROGRAM.to_owned(),
        label: "Spectrogram".to_owned(),
        hover: "Computes this sound's spectrogram in the background, as a heat-map lane right under it: FFT of 4096 \
                points, Hann window, 75 % overlap. Its settings are in that lane's menu."
            .to_owned(),
        off: has.then(|| "It has one: the lane under it. Its menu holds the settings and Remove.".to_owned()),
        menu: vec![ANALYSE.to_owned()],
        checked: None,
    }
}

/// A spectrogram lane's entries: its settings, ticked where they hold, and Remove.
fn settings_entries(spectrogram: &SpectrogramInfo, running: bool) -> Vec<LaneAction> {
    let now = spectrogram.settings;
    let again = if running {
        "It is being computed: a change starts it again."
    } else {
        "A change computes it again."
    };
    let mut entries = Vec::new();
    for points in FFT_SIZES {
        entries.push(choice(
            format!("spectrogram.fft.{points}"),
            format!("{points} points"),
            format!(
                "Frames of {points} samples: {} frequency bins, finer in frequency and coarser in time as it grows. {again}",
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
    entries.push(LaneAction {
        id: REMOVE.to_owned(),
        label: "Remove spectrogram".to_owned(),
        hover: "Stops computing it and takes its lane off the timeline; Analyse ▸ Spectrogram on the sound makes it again".to_owned(),
        ..LaneAction::default()
    });
    entries
}

/// `time` in words: "250 µs", "5 ms", "1.5 s", "10 min", "1 h"; a time of no whole microsecond in nanoseconds.
pub(crate) fn time_words(time: Nanos<u64>) -> String {
    let Some(micros) = time.to::<Micro, u64>() else {
        return format!("{} ns", time.get());
    };
    let micros = micros.get();
    for (unit, scale) in [("h", 3_600_000_000), ("min", 60_000_000)] {
        if micros >= scale && micros.is_multiple_of(scale) {
            return format!("{} {unit}", micros / scale);
        }
    }
    let (unit, scale) = match micros {
        1_000_000.. => ("s", 1_000_000),
        1_000.. => ("ms", 1_000),
        _ => return format!("{micros} µs"),
    };
    let whole = micros / scale;
    let rest = micros % scale;
    if rest == 0 {
        return format!("{whole} {unit}");
    }
    let fraction = format!("{:0width$}", rest, width = if scale == 1_000 { 3 } else { 6 });
    format!("{whole}.{} {unit}", fraction.trim_end_matches('0'))
}

/// An entry of submenu `menu` that is ticked when `holds`.
pub(crate) fn choice(id: String, label: String, hover: String, (menu, holds): (&str, bool)) -> LaneAction {
    LaneAction {
        id,
        label,
        hover,
        off: None,
        menu: vec![menu.to_owned()],
        checked: Some(holds),
    }
}

/// `settings` with the change of entry `id`; `None` for an id of no setting.
fn changed(settings: SpectrogramSettings, id: &str) -> Option<SpectrogramSettings> {
    let (kind, value) = id.strip_prefix("spectrogram.")?.split_once('.')?;
    match kind {
        "fft" => with_fft(settings, value),
        "overlap" => with_overlap(settings, value),
        "window" => window_of(value).map(|window| SpectrogramSettings { window, ..settings }),
        "engine" => engine_of(value).map(|engine| SpectrogramSettings { engine, ..settings }),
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

#[cfg(test)]
mod tests {
    use super::*;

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
            input: TrackRef {
                run: sw_api_types::RunId { record: [1; 16], nonce: 1 },
                track: TrackId(1),
            },
            settings: SpectrogramSettings::DEFAULT,
            job: Some(JobId(0)),
            steps: Count::new(0),
            output: TrackRef {
                run: sw_api_types::RunId { record: [2; 16], nonce: 2 },
                track: TrackId(1),
            },
        };
        let entries = settings_entries(&info, false);
        for menu in ["FFT size", "Overlap", "Window", "Engine"] {
            let ticked = entries.iter().filter(|e| e.menu == [menu] && e.checked == Some(true)).count();
            assert_eq!(ticked, 1, "{menu}");
        }
        for entry in entries.iter().filter(|e| e.id != REMOVE) {
            let next = changed(info.settings, &entry.id).expect("a setting");
            assert_eq!(next.refused(), None, "{}", entry.id);
        }
    }
}

//! What a track's lane offers to analyse (TL-10, TL-15, TL-17): the Analyse submenu's entries, also for a track that
//! has a result of that kind already (TL-249), and a result's own entries — its settings, ticked where they hold,
//! Compute for the runs that wait (TL-244) and Remove — for a track that is one.
//!
//! [of] answers the same for a lane's menu and for `session.analyses.offers` (AI-1): the window maps each [Offer] to
//! its menu widget, an agent reads them as they are.
//!
//! A selection's menu offers Analyse span (TL-255): [span_offers] lists, per track the selection covers, the analyses
//! its lane offers, each to run over the selected span alone with `session.analyses.start_span`.

use crate::analysis::{Kind, lane};
use crate::{bursts, rate};
use std::collections::BTreeSet;
use sw_api_types::{RunId, TimeRange, TrackId, TrackRef};
use sw_capture::Captures;
use sw_capture::eventfull_store::Store;
use sw_session_api::{
    AnalysisPresetOwned, BurstsInfo, FilterInfoOwned, HeatMapInfoOwned, JobId, RateInfoOwned, ResultLane, SpectrogramInfo,
};
use ww_si::Nanos;
use ww_si::exact_units::prefix::Micro;

/// The submenu of analyses on a track's lane.
pub const ANALYSE: &str = "Analyse";
/// The submenu of a selection's analyses (TL-255).
pub const ANALYSE_SPAN: &str = "Analyse span";
/// What begins the id of an Analyse span entry; the track's id and the analysis' own id follow: `span/<track>/<id>`.
pub const SPAN_PREFIX: &str = "span/";
/// The id of Analyse ▸ Table.
pub const TABLE: &str = "analyse.table";
/// The id of Analyse ▸ Histogram.
pub const HISTOGRAM: &str = "analyse.histogram";

/// One entry a track's lane offers: a command of the session, or a result's own setting, ticked where it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The host's name of the command, reported back when it is chosen.
    pub id: String,
    /// What the entry says, a verb first.
    pub label: String,
    /// What it does, shown on hover.
    pub hover: String,
    /// Why it does nothing now and what would let it; `None`: it can be chosen.
    pub off: Option<String>,
    /// The submenus it sits in, outermost first (`["Analyse"]`); empty: the menu itself.
    pub menu: Vec<String>,
    /// For a choice among others, whether it holds now: shown ticked; `None`: a command.
    pub checked: Option<bool>,
}

/// What the session's analyses are, for a lane's menu and `session.analyses.offers` alike.
#[derive(Debug, Default, Clone)]
pub struct Known {
    /// The session's spectrograms.
    pub spectrograms: Vec<SpectrogramInfo>,
    /// The session's bursts.
    pub bursts: Vec<BurstsInfo>,
    /// The presets of the analyses' settings.
    pub presets: Vec<AnalysisPresetOwned>,
    /// The session's rates.
    pub rates: Vec<RateInfoOwned>,
    /// The session's filter tracks.
    pub filters: Vec<FilterInfoOwned>,
    /// The session's heat maps.
    pub heat_maps: Vec<HeatMapInfoOwned>,
    /// The jobs that run.
    pub running: Vec<JobId>,
}

/// The entries the lane of `track` offers, of `store`: a result's own settings and Remove where `track` is one, and
/// the Analyse submenu's entries where `track` is a sound, a series or an events track.
pub fn of(store: &Store, track: TrackId, known: &Known) -> Vec<Offer> {
    let mut entries = own_entries(known, store, track);
    entries.extend(analyse_entries(store, track));
    entries
}

/// The Analyse span entries of a selection's menu over `span` (TL-255): per track of `named`, with the name its
/// submenu takes, the spectrogram, bursts or rate its lane offers, each over the selected span alone. The entries of
/// one track sit in Analyse span itself. One whose span holds no run of its track is off.
pub fn span_offers(captures: &Captures, span: TimeRange, named: &[(TrackId, String)]) -> Vec<Offer> {
    let store = captures.store();
    let mut entries = Vec::new();
    for (track, name) in named {
        let mut menu = vec![ANALYSE_SPAN.to_owned()];
        if named.len() > 1 {
            menu.push(name.clone());
        }
        let covered = runs_over(store, *track)
            .into_iter()
            .any(|run| crate::analysis::span::shown_covers(captures, TrackRef { run, track: *track }, span));
        let analyses = analyse_entries(store, *track).into_iter().filter_map(|entry| span_entry(entry, span, *track));
        entries.extend(analyses.map(|entry| {
            Offer {
                menu: menu.clone(),
                off: (!covered)
                    .then(|| "The selection holds no run of this track: select a span over one of its files or recordings.".to_owned()),
                ..entry
            }
        }));
    }
    entries
}

/// The track and the analysis' own id an Analyse span entry's `id` names (TL-255); `None` for another entry's id.
pub fn span_chosen(id: &str) -> Option<(TrackId, &str)> {
    let (track, analysis) = id.strip_prefix(SPAN_PREFIX)?.split_once('/')?;
    Some((TrackId(track.parse().ok()?), analysis))
}

/// The Analyse span entry over `span` of `track` that stands for its lane's Analyse `entry`; `None` for an entry that
/// opens a view, such as a table.
fn span_entry(entry: Offer, span: TimeRange, track: TrackId) -> Option<Offer> {
    let what = match entry.id.as_str() {
        #[cfg(not(target_arch = "wasm32"))]
        crate::spectrogram::SPECTROGRAM => "spectrogram",
        bursts::BURSTS => "bursts",
        rate::RATE => "rate",
        _ => return None,
    };
    let over = crate::heads::span_words(span);
    Some(Offer {
        id: format!("{SPAN_PREFIX}{}/{}", track.0, entry.id),
        hover: format!(
            "Computes this track's {what} over the selected span alone, {over}, as a new lane whose head names the span. \
             Its settings are in that lane's menu; hovering its i dims the track outside the span."
        ),
        ..entry
    })
}

/// The runs that draw on the lane of `track` in `store`: those its puts show, then those this process writes that
/// hold it, such as a recording that runs.
pub fn runs_over(store: &Store, track: TrackId) -> Vec<RunId> {
    let Ok(shown) = store.snapshot() else { return Vec::new() };
    let put: BTreeSet<_> = shown.layers(track).iter().map(|layer| layer.run).collect();
    let written = shown.runs.iter().filter(|(run, written)| !put.contains(run) && written.tracks.contains_key(&track));
    let written: Vec<RunId> = written.map(|(run, _)| *run).collect();
    put.into_iter().chain(written).collect()
}

/// The entries of the lane of `track` that is an analysis' result: its settings, Compute and Remove. None for another
/// lane.
fn own_entries(known: &Known, store: &Store, track: TrackId) -> Vec<Offer> {
    let running = |job: Option<JobId>| job.is_some_and(|job| known.running.contains(&job));
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(spectrogram) = known.spectrograms.iter().find(|s| s.output.track == track) {
        let parts = parts(known.spectrograms.iter().map(|s| (s.input, s.lane)), (spectrogram.input.track, spectrogram.lane));
        let rate = crate::spectrogram::rate_of(store, spectrogram.input);
        let mut entries = crate::spectrogram::settings_entries(spectrogram, running(spectrogram.job), rate);
        let compute = (crate::spectrogram::COMPUTE, &crate::spectrogram::KIND);
        entries.push(compute_entry(compute, (store, spectrogram.input.track), &parts));
        return entries;
    }
    if let Some(found) = known.bursts.iter().find(|b| b.output.track == track) {
        let channels = crate::Bursts::channels_of(store, (found.input.run, found.input.track));
        let parts = parts(known.bursts.iter().map(|b| (b.input, b.lane)), (found.input.track, found.lane));
        let mut entries = bursts::settings_entries(found, &known.presets, running(found.job), channels);
        entries.push(compute_entry((bursts::COMPUTE, &bursts::KIND), (store, found.input.track), &parts));
        return entries;
    }
    if let Some(found) = known.rates.iter().find(|r| r.output.track == track) {
        let parts = parts(known.rates.iter().map(|r| (r.input, r.lane)), (found.input.track, found.lane));
        let mut entries = rate::settings_entries(found, running(found.job));
        entries.push(compute_entry((rate::COMPUTE, &rate::KIND), (store, found.input.track), &parts));
        return entries;
    }
    if let Some(found) = known.filters.iter().find(|f| f.output.track == track) {
        let parts = parts(known.filters.iter().map(|f| (f.input, f.lane)), (found.input.track, found.lane));
        let mut entries = crate::filter::settings_entries(found);
        entries.push(compute_entry((crate::filter::COMPUTE, &crate::filter::KIND), (store, found.input.track), &parts));
        return entries;
    }
    if let Some(found) = known.heat_maps.iter().find(|h| h.output.track == track) {
        let parts = parts(known.heat_maps.iter().map(|h| (h.input, h.lane)), (found.input.track, found.lane));
        let mut entries = crate::heat_map::settings_entries(found);
        let compute = (crate::heat_map::COMPUTE, &crate::heat_map::KIND);
        entries.push(compute_entry(compute, (store, found.input.track), &parts));
        return entries;
    }
    Vec::new()
}

/// The runs of the parts among `inputs` of result lane `lane` over `track`.
fn parts(inputs: impl Iterator<Item = (TrackRef, ResultLane)>, (track, lane): (TrackId, ResultLane)) -> Vec<RunId> {
    inputs
        .filter(|(input, on)| (input.track, *on) == (track, lane))
        .map(|(input, _)| input.run)
        .collect()
}

/// The entry `id` of a result lane of `kind` over `track` of `store` that computes the parts of the runs that wait,
/// those without one among `parts` (TL-244); off while none waits.
fn compute_entry<S>((id, kind): (&str, &Kind<S>), (store, track): (&Store, TrackId), parts: &[RunId]) -> Offer {
    // TODO(TL-245): show the lane's status light at stale while a run waits, once eventfull has one (its TL-243).
    let waiting = lane::waiting(kind, store, track, parts).len();
    Offer {
        id: id.to_owned(),
        label: match waiting {
            1 => "Compute 1 waiting run".to_owned(),
            n => format!("Compute {n} waiting runs"),
        },
        hover: "Computes this lane over the runs placed on its track that have no result yet, such as a file dropped \
                onto it, with the lane's settings. The parts it holds stay as they are."
            .to_owned(),
        off: (waiting == 0).then(|| {
            "No run waits: each run on the track has its part. A run placed later waits where the analysis setting \
             `added` is `wait`."
                .to_owned()
        }),
        menu: Vec::new(),
        checked: None,
    }
}

/// The Analyse entries of the lane of `track`: Spectrogram of a sound, Bursts and XY with of a series, Rate, Filter and Heat map of
/// events. One the lane
/// has already is offered again: another result lane beside it (TL-249).
fn analyse_entries(store: &Store, track: TrackId) -> Vec<Offer> {
    let mut entries = Vec::new();
    #[cfg(not(target_arch = "wasm32"))]
    if crate::spectrogram::sound_of(store, track).is_some() {
        entries.push(crate::spectrogram::analyse_entry());
    }
    if bursts::series_of(store, track).is_some() {
        entries.push(bursts::analyse_entry());
    }
    entries.extend(crate::xy::analyse_entries(store, track));
    if rate::events_of(store, track).is_some() {
        entries.push(rate::analyse_entry());
        entries.push(crate::filter::analyse_entry());
        entries.push(crate::heat_map::analyse_entry());
        entries.extend(view_entries());
    }
    entries
}

/// An events lane's Analyse ▸ Table and Histogram: each opens a widget bound to the track.
fn view_entries() -> [Offer; 2] {
    let entry = |id: &str, label: &str, hover: &str| Offer {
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
            "Opens this lane's events as a table, a row each with its fields. A click on a row selects its event here, \
             and the event under the pointer marks its row.",
        ),
        entry(
            HISTOGRAM,
            "Histogram",
            "Opens the distribution of a number of this lane's events, of their durations or of the gaps between them, \
             with log-log axes on a tick. A drag across the bars highlights their events here.",
        ),
    ]
}

/// An entry of submenu `menu` that is ticked when `holds`.
pub(crate) fn choice(id: String, label: String, hover: String, (menu, holds): (&str, bool)) -> Offer {
    Offer {
        id,
        label,
        hover,
        off: None,
        menu: vec![menu.to_owned()],
        checked: Some(holds),
    }
}

/// `time` in words: "250 µs", "5 ms", "1.5 s", "10 min", "1 h"; a time of no whole microsecond in nanoseconds.
pub fn time_words(time: Nanos<u64>) -> String {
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

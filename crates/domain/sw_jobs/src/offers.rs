//! What a track's lane offers to analyse (TL-10, TL-15, TL-17): the Analyse submenu's entries and a series lane's
//! Operators (TL-283), also for a track that
//! has a result of that kind already (TL-249), and a result's own entries — its settings, ticked where they hold,
//! Compute for the runs that wait (TL-244), Compute again where what it reads changed (TL-330) and Remove — for a track that is one.
//!
//! [of] answers the same for a lane's menu and for `session.analyses.offers` (AI-1): the window maps each [Offer] to
//! its menu widget, an agent reads them as they are.
//!
//! A selection's menu offers Analyse span (TL-255): [span_offers] lists, per track the selection covers, the analyses
//! its lane offers, each to run over the selected span alone with `session.analyses.start_span`.

use crate::analysis::{Kind, lane, runs_over};
use crate::offer::{ANALYSE, Offer};
use crate::program::ProgramSource;
use crate::{burst_groups, bursts, rate};
use eventfull_core::TrackKindOwned;
use sw_analyses_api::{
    AnalysisPresetOwned, BurstGroupsInfo, BurstsInfo, FilterInfoOwned, HeatMapInfoOwned, OperatorInfoOwned, PacketsInfoOwned,
    ProgrammedInfoOwned, RateInfoOwned, ResultLane, ScriptedInfoOwned, SpectrogramInfo,
};
use sw_api_types::{RunId, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::{Store, StoreError};
use sw_capture::{Captures, Tick};
use sw_producers::series::Series;
use sw_script_api::ScriptInfoOwned;
use sw_session_api::JobId;

/// The submenu of a selection's analyses (TL-255).
pub const ANALYSE_SPAN: &str = "Analyse span";
/// What begins the id of an Analyse span entry; the track's id and the analysis' own id follow: `span/<track>/<id>`.
pub const SPAN_PREFIX: &str = "span/";
/// Why an entry over a span is off that no run of its track covers.
pub const NO_RUN: &str = "The selection holds no run of this track: select a span over one of its files or recordings.";
/// The id of Analyse ▸ Table.
pub const TABLE: &str = "analyse.table";
/// The id of Analyse ▸ Histogram.
pub const HISTOGRAM: &str = "analyse.histogram";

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
    /// The session's packet lanes.
    pub packets: Vec<PacketsInfoOwned>,
    /// The session's lanes of grouped bursts.
    pub burst_groups: Vec<BurstGroupsInfo>,
    /// The session's operators on series tracks.
    pub operators: Vec<OperatorInfoOwned>,
    /// The session's results of analysis scripts.
    pub scripted: Vec<ScriptedInfoOwned>,
    /// The project's analysis scripts, in the order a menu lists them.
    pub analysis_scripts: Vec<ScriptInfoOwned>,
    /// The session's results of programs.
    pub programmed: Vec<ProgrammedInfoOwned>,
    /// The decoders and analyses of the programs allowed on this PC, in the order a menu lists them.
    pub programs: Vec<ProgramSource>,
    /// The jobs that run.
    pub running: Vec<JobId>,
    /// The run a recording writes now.
    pub recording: Option<RunId>,
}

/// Whether a lane's entries hold those that name another track beside the lane's: XY with and the operators of two. Their
/// lists look at every series of the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Partners {
    /// One entry per track.
    Listed,
    /// None of them.
    LeftOut,
}

/// The entries [of] gives but those that name another track, whose lists look at every series of the project: for a
/// lane whose menu is not open.
pub fn alone(captures: &Captures, track: TrackId, about: (&Known, Option<TimeRange>)) -> Vec<Offer> {
    offered(captures, (track, Partners::LeftOut), about)
}

/// The entries the lane of `track` offers, in `captures`: a result's own settings, its span's entries (TL-361) and
/// Remove where `track` is one, `selection` the span selected, and the Analyse and Operators submenus' entries, those that do not apply to `track`'s kind off with the reason.
pub fn of(captures: &Captures, track: TrackId, about: (&Known, Option<TimeRange>)) -> Vec<Offer> {
    offered(captures, (track, Partners::Listed), about)
}

/// What [of] gives, with the entries that name another track as `partners` says.
fn offered(captures: &Captures, (track, partners): (TrackId, Partners), (known, selection): (&Known, Option<TimeRange>)) -> Vec<Offer> {
    let store = captures.store();
    let mut entries = own_entries(known, store, track);
    let runs = runs_over(store, track);
    let holds = |is_of: fn(&Store, TrackRef) -> Result<bool, StoreError>| {
        runs.iter().any(|run| is_of(store, TrackRef { run: *run, track }).unwrap_or(false))
    };
    if holds(sw_net::is_frames) {
        entries.extend(crate::packets::frames_entries());
    }
    entries.extend(holds(crate::can::is_frames).then(crate::can::entry));
    entries.extend(holds(sw_camera::is_camera).then(crate::camera::entry));
    entries.extend(crate::recompute::entry(store, known, track));
    entries.extend(crate::respan::offers(captures, track, (known, selection)));
    entries.extend(analyse_entries(captures, (track, partners)));
    entries.extend(crate::scripted::analyse_entries(store, track, &known.analysis_scripts));
    entries.extend(crate::programmed::analyse_entries(store, track, &known.programs));
    entries.extend(crate::operator::operator_entries(captures, (track, partners), &known.operators));
    entries
}

/// The Analyse span entries of a selection's menu over `span` (TL-255): per track of `named`, with the name its
/// submenu takes, the spectrogram, bursts, rate or one of `programs` its lane offers, each over the selected span alone. The entries of
/// one track sit in Analyse span itself. One whose span holds no run of its track is off. `wall_zero` is the UTC of
/// session time 0 where the ruler reads dates.
pub fn span_offers(
    captures: &Captures,
    (span, wall_zero): (TimeRange, Option<Tick>),
    (named, programs): (&[(TrackId, String)], &[ProgramSource]),
) -> Vec<Offer> {
    let over = crate::words::span_words(span, wall_zero);
    let mut entries = Vec::new();
    for (track, name) in named {
        let mut menu = vec![ANALYSE_SPAN.to_owned()];
        if named.len() > 1 {
            menu.push(name.clone());
        }
        let covered = covers(captures, *track, span);
        let of_programs = crate::programmed::analyse_entries(captures.store(), *track, programs);
        // none of those that name another track runs over a span
        let applies = analyse_entries(captures, (*track, Partners::LeftOut))
            .into_iter()
            .chain(of_programs)
            .filter(|entry| entry.off.is_none());
        let analyses = applies.filter_map(|entry| span_entry(entry, &over, *track));
        entries.extend(analyses.map(|entry| Offer {
            menu: menu.clone(),
            off: (!covered).then(|| NO_RUN.to_owned()),
            ..entry
        }));
    }
    entries
}

/// Whether a run of `track` shows somewhere in `span`: without one, nothing of the track is there to read.
pub fn covers(captures: &Captures, track: TrackId, span: TimeRange) -> bool {
    let shows = |run| crate::analysis::span::shown_covers(captures, TrackRef { run, track }, span);
    runs_over(captures.store(), track).into_iter().any(shows)
}

/// The track and the analysis' own id an Analyse span entry's `id` names (TL-255); `None` for another entry's id.
pub fn span_chosen(id: &str) -> Option<(TrackId, &str)> {
    let (track, analysis) = id.strip_prefix(SPAN_PREFIX)?.split_once('/')?;
    Some((TrackId(track.parse().ok()?), analysis))
}

/// The id that the entry `id` of the lane of `track` has over a span.
#[must_use]
pub fn span_id(track: TrackId, id: &str) -> String {
    format!("{SPAN_PREFIX}{}/{id}", track.0)
}

/// The Analyse span entry over a span, `over` in words, of `track` that stands for its lane's Analyse `entry`; `None` for an entry that
/// opens a view, such as a table, but the Spectrum view, which reads the selection.
fn span_entry(entry: Offer, over: &str, track: TrackId) -> Option<Offer> {
    let what = match entry.id.as_str() {
        #[cfg(not(target_arch = "wasm32"))]
        crate::spectrogram::SPECTROGRAM => "spectrogram",
        #[cfg(not(target_arch = "wasm32"))]
        crate::spectrum::SPECTRUM => {
            let hover = crate::spectrum::span_hover(over);
            return Some(Offer { id: span_id(track, &entry.id), hover, ..entry });
        }
        bursts::BURSTS => "bursts",
        rate::RATE => "rate",
        id if crate::programmed::is_entry(id) => "result of the program",
        _ => return None,
    };
    Some(Offer {
        id: span_id(track, &entry.id),
        hover: format!(
            "Computes this track's {what} over the selected span alone, {over}, as a new lane whose head names the span. \
             Its settings are in that lane's menu; hovering its i dims the track outside the span."
        ),
        ..entry
    })
}

/// The entries of the lane of `track` that is an analysis' result: its settings, Compute and Remove. None for another
/// lane.
fn own_entries(known: &Known, store: &Store, track: TrackId) -> Vec<Offer> {
    let running = |job: Option<JobId>| job.is_some_and(|job| known.running.contains(&job));
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(spectrogram) = known.spectrograms.iter().find(|s| s.output.track == track) {
        let parts = parts(known.spectrograms.iter().map(|s| (s.input, s.lane)), (spectrogram.input.track, spectrogram.lane));
        let input = Series::of(store, (spectrogram.input.run, spectrogram.input.track));
        let mut entries = crate::spectrogram::settings_entries(spectrogram, running(spectrogram.job), input.as_ref());
        let compute = (crate::spectrogram::COMPUTE, &crate::spectrogram::KIND);
        entries.push(compute_entry(compute, (store, spectrogram.input.track), &parts));
        return entries;
    }
    if let Some(found) = known.bursts.iter().find(|b| b.output.track == track) {
        let channels = Series::of(store, (found.input.run, found.input.track)).map(|series| series.channels.get());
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
    if let Some(found) = known.packets.iter().find(|p| p.output.track == track) {
        let parts = parts(known.packets.iter().map(|p| (p.input, p.lane)), (found.input.track, found.lane));
        let mut entries = crate::packets::settings_entries(found);
        let compute = (crate::packets::COMPUTE, &crate::packets::KIND);
        entries.push(compute_entry(compute, (store, found.input.track), &parts));
        return entries;
    }
    if let Some(found) = known.operators.iter().find(|o| o.output.track == track) {
        let parts = parts(known.operators.iter().map(|o| (o.input, o.lane)), (found.input.track, found.lane));
        let mut entries = crate::operator::settings_entries();
        let compute = (crate::operator::COMPUTE, &crate::operator::KIND);
        entries.push(compute_entry(compute, (store, found.input.track), &parts));
        return entries;
    }
    grouped_entries(known, store, track).unwrap_or_else(|| many_entries(known, store, track))
}

/// The entries of the lane of `track` that holds grouped bursts; `None` for another lane.
fn grouped_entries(known: &Known, store: &Store, track: TrackId) -> Option<Vec<Offer>> {
    let found = known.burst_groups.iter().find(|b| b.output.track == track)?;
    let parts = parts(known.burst_groups.iter().map(|b| (b.input, b.lane)), (found.input.track, found.lane));
    let is_running = found.job.is_some_and(|job| known.running.contains(&job));
    let mut entries = burst_groups::settings_entries(found, is_running);
    let compute = (burst_groups::COMPUTE, &burst_groups::KIND);
    entries.push(compute_entry(compute, (store, found.input.track), &parts));
    Some(entries)
}

/// The entries of the lane of `track` that a script or a program made, each of which makes several: Compute and Remove. None
/// for another lane.
fn many_entries(known: &Known, store: &Store, track: TrackId) -> Vec<Offer> {
    let of_script = |found: &&ScriptedInfoOwned| found.output.track == track || found.more.iter().any(|more| more.track == track);
    if let Some(found) = known.scripted.iter().find(of_script) {
        let parts = parts(known.scripted.iter().map(|s| (s.input, s.lane)), (found.input.track, found.lane));
        let mut entries = crate::scripted::settings_entries();
        let compute = (crate::scripted::COMPUTE, &crate::scripted::KIND);
        entries.push(compute_entry(compute, (store, found.input.track), &parts));
        return entries;
    }
    let of_program = |found: &&ProgrammedInfoOwned| found.output.track == track || found.more.iter().any(|more| more.track == track);
    if let Some(found) = known.programmed.iter().find(of_program) {
        let parts = parts(known.programmed.iter().map(|p| (p.input, p.lane)), (found.input.track, found.lane));
        let mut entries = crate::programmed::settings_entries();
        let compute = (crate::programmed::COMPUTE, &crate::programmed::KIND);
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
/// those without one among `parts` (TL-244); off while none waits. A part whose input changed is
/// [crate::recompute]'s.
fn compute_entry<S>((id, kind): (&str, &Kind<S>), (store, track): (&Store, TrackId), parts: &[RunId]) -> Offer {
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

/// Why a series' analyses are off on a lane of another kind.
const SERIES_ONLY: &str = "Only a series of numbers has a spectrum or bursts: open this menu on a lane that draws samples as a line.";
/// Why an events track's analyses are off on a lane of another kind.
const EVENTS_ONLY: &str = "Only events are counted and listed: open this menu on an events lane.";
/// As [EVENTS_ONLY], on a lane of a bank of signals, whose changes are no events of a track.
const NO_SIGNALS: &str = "Only events are counted and listed, and this lane holds digital signals: export their changes as CSV, \
                          and open the file to count them.";

/// Why the analyses of events are off on the lane of `track`; `None` where it holds events.
fn no_events(store: &Store, track: TrackId) -> Option<&'static str> {
    let is_bank = |run: RunId| {
        let described = store.described(run).ok();
        let def = described.as_ref().and_then(|described| described.track_by_id(track));
        def.is_some_and(|def| matches!(def.kind, TrackKindOwned::Levels(_)))
    };
    if rate::events_of(store, track).is_some() {
        None
    } else if runs_over(store, track).into_iter().any(is_bank) {
        Some(NO_SIGNALS)
    } else {
        Some(EVENTS_ONLY)
    }
}

/// The Analyse entries of the lane of `track`: Spectrogram, Spectrum, Bursts and XY with of a series, Rate, Filter,
/// Heat map, Table and Histogram of events, Groups of bursts. Those of another kind of lane are off, saying which lane
/// takes them; none for a track the store does not show. One the lane has already is offered again: another result lane
/// beside it (TL-249).
fn analyse_entries(captures: &Captures, (track, partners): (TrackId, Partners)) -> Vec<Offer> {
    let store = captures.store();
    if runs_over(store, track).is_empty() {
        return Vec::new();
    }
    let mut entries = Vec::new();
    let off = crate::series::series_of(store, track).is_none().then_some(SERIES_ONLY);
    #[cfg(not(target_arch = "wasm32"))]
    {
        entries.push(applied(crate::spectrogram::analyse_entry(), off));
        entries.push(applied(crate::spectrum::analyse_entry(), off));
    }
    entries.push(applied(bursts::analyse_entry(), off));
    if partners == Partners::Listed {
        entries.extend(crate::xy::analyse_entries(captures, track));
    }
    let off = no_events(store, track);
    let events = [
        rate::analyse_entry(),
        crate::filter::analyse_entry(),
        crate::heat_map::analyse_entry(),
    ];
    entries.extend(events.into_iter().chain(view_entries()).map(|entry| applied(entry, off)));
    let is_bursts = burst_groups::bursts_of(store, track).is_some();
    entries.push(applied(burst_groups::analyse_entry(), (!is_bursts).then_some(burst_groups::BURSTS_ONLY)));
    entries.extend(crate::charts::analyse_entries(store, track));
    entries
}

/// `entry`, off for the reason `off` gives where its lane's kind does not take it.
fn applied(entry: Offer, off: Option<&str>) -> Offer {
    Offer { off: off.map(str::to_owned).or(entry.off), ..entry }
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

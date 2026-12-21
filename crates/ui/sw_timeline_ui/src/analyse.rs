//! Analyses of a track from its lane's menu (TL-10). A sound lane's menu offers Analyse ▸ Spectrogram; the spectrogram
//! then shows as a heat-map lane right under its sound, and its own menu holds its settings: FFT size, window, overlap
//! and engine, each ticked where it holds, and Remove. A change of settings computes it again. Any series lane's menu
//! offers Analyse ▸ Bursts too (TL-15, module `bursts`), and any events lane's Analyse ▸ Rate (TL-17, module `rate`),
//! Filter (TL-263), Heat map (TL-264), Table (TL-18) and Histogram (TL-19): those last two open a widget of the layout
//! bound to the track, with `layouts.open_widget`. Only the command `session.analyses.start` makes a filter or a heat
//! map, as it names the field and its range or bins; their lanes' menus hold Compute and Remove. XY with ▸ another series of the run opens the XY view bound to the pair (TL-262).
//! Any series lane's menu offers Operators ▸ Split channels too (TL-283, module `operators`).
//!
//! Every entry runs a command of the session through the gate, as the person at the window, so an agent can do the
//! same (AI-1); the lanes show what the store holds. What a lane's menu offers is `sw_jobs::offers::of`, the same
//! `session.analyses.offers` answers (AI-1). The panel reads the spectrograms, the bursts, their presets, the rates, the
//! filters and the heat maps when the session's change feed tells of a job, never blocking a frame.
//!
//! A track takes an analysis again (TL-249): each is a result lane of its own beside the others, with its own settings,
//! and its head names the settings that differ from those of its siblings, such as "FFT 1024 · Blackman-Harris".
//!
//! A selection's menu offers Analyse span (TL-255): per track it covers, the analyses that track's lane offers, each
//! run over the selected span alone with `session.analyses.start_span`, as a new lane whose head names the span.
//!
//! A result its setting leaves out of a save is an unsaved run, and its lane's head shows eventfull's hatched band
//! (TL-230). The band's Save and Discard go through the session's commands (TL-242): Save keeps the result with
//! `session.analyses.keep`, Discard drops it with `session.analyses.drop`, so the session lists it no more and a job
//! that still writes it stops.

use crate::{bursts, operators, rate};
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions, SelectionActions, UnsavedChosen};

use std::sync::{Arc, Mutex, PoisonError, Weak};
use sw_api::Caller;
use sw_api::sw_api_types::WidgetSourceOwned;
#[cfg(not(target_arch = "wasm32"))]
use sw_api::sw_session_api::SpectrogramSettings;
use sw_api::sw_session_api::{
    Analyses as _, AnalysesByKind, AnalysisKind, AnalysisSettingsOwned, BurstsSettings, ChangeKind, JobStateOwned, RateSettingsOwned,
    ResultLane,
};
use sw_api_types::ww_si::{Millis, Nanos};
use sw_api_types::{RunId, SessionTime, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::{Store, describe};
use sw_capture::{Tick, TickSpan};
use sw_commands::Commands;
use sw_jobs::Offer;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Promise, Spec};
use ww_api::prelude::MaxLen;

/// How long after a read that failed the panel reads again.
const RETRY: Millis<u32> = Millis::new(1_000);

/// What the panel says of an entry or a button chosen on a lane drawn before its track or its result went.
const NOTHING_TO_READ: &str = "Nothing started: the track no longer holds what this choice reads";

/// What the menus know of the session's analyses, from the last read.
pub(crate) type Known = sw_jobs::Known;

/// What a finished call gives the panel.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the analyses and the jobs.
    Read(Known),
    /// A command ended; `what` says it in words.
    Sent { what: String, result: Result<(), String> },
}

/// The lane menus' analyses, and the commands they sent.
pub(crate) struct Analyses {
    api: Api,
    feed: Feed<Done, Failed, Changes>,
    /// Shared with the menus the timeline draws.
    known: Arc<Mutex<Known>>,
    warning: Warning,
    /// The store the panel showed at the last poll. Weak: it keeps no closed project open.
    shown: Weak<Store>,
}

/// What the tile's LED warns about.
#[derive(Debug, Default)]
struct Warning {
    /// Why the last read failed, until a read succeeds.
    unread: Option<String>,
    /// What the last command came to if it failed, until one succeeds or the panel shows another store.
    failed: Option<String>,
}

impl Warning {
    /// The words: the failed read's before the failed command's.
    fn text(&self) -> Option<&str> {
        self.unread.as_deref().or(self.failed.as_deref())
    }
}

impl Analyses {
    /// The analyses through `api`, the command API behind its gate.
    pub(crate) fn new(api: Api) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), |what| matches!(what, ChangeKind::Jobs)),
            api,
            known: Arc::default(),
            warning: Warning::default(),
            shown: Weak::new(),
        }
    }

    /// The entries of a lane's menu over `store`, for [eventfull_timeline::widget::Timeline::set_lane_actions].
    pub(crate) fn actions(&self, store: Arc<Store>) -> LaneActions {
        let known = Arc::clone(&self.known);
        Box::new(move |lane| {
            let known = known.lock().unwrap_or_else(PoisonError::into_inner);
            sw_jobs::offers::of(&store, lane.track, &known).into_iter().map(lane_action).collect()
        })
    }

    /// The Analyse span entries of the selection's menu over the session `commands` shows, for
    /// [eventfull_timeline::widget::Timeline::set_selection_actions] (TL-255): none without a selected range.
    pub(crate) fn span_actions(commands: Commands) -> SelectionActions {
        Box::new(move |selection| {
            let Some(span) = selection.range().and_then(session_span) else {
                return Vec::new();
            };
            let captures = commands.captures();
            let store = captures.store();
            let tracks = selection.tracks().map_or_else(|| store.all_layers().into_keys().collect(), <[TrackId]>::to_vec);
            let named: Vec<(TrackId, String)> = tracks.into_iter().map(|track| (track, track_name(&commands, store, track))).collect();
            sw_jobs::offers::span_offers(&captures, span, &named).into_iter().map(lane_action).collect()
        })
    }

    /// Runs Analyse span entry `id` of the selection's menu over `range`, the selection's, of `store` (TL-255).
    pub(crate) fn analyse_span(&mut self, id: &str, range: TickSpan, store: &Store) {
        self.send_or_say(span_command(self.caller(), (id, range), store));
    }

    /// Takes the answers of finished calls, the panel showing `store`; reads again when a job moved. Never blocks.
    pub(crate) fn poll(&mut self, ctx: &egui::Context, store: &Arc<Store>) {
        let api = &self.api;
        for done in self.feed.poll(ctx, || sw_panels::run(api, Spec::read("session.analyses.read"), read)) {
            match done {
                Ok(Done::Read(known)) => {
                    *self.known.lock().unwrap_or_else(PoisonError::into_inner) = known;
                    self.warning.unread = None;
                }
                Ok(Done::Sent { what, result }) => self.warning.failed = result.err().map(|error| format!("{what} failed: {error}")),
                Err(failure) => self.warning.failed = Some(format!("A command failed: {failure}")),
            }
        }
        // A command that failed says nothing about another project's analyses.
        if !std::ptr::eq(self.shown.as_ptr(), Arc::as_ptr(store)) {
            self.shown = Arc::downgrade(store);
            self.warning.failed = None;
        }
        if let Some(error) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            self.warning.unread = Some(format!("The analyses could not be read: {error}"));
        }
    }

    /// The command API as the person at the window, for a call to send.
    fn caller(&self) -> Caller {
        sw_panels::caller(&self.api)
    }

    /// Sends `call`, a command said in words as `what`.
    fn send(&mut self, what: &str, call: Call) {
        let runtime = self.api.runtime();
        let sent = self.feed.send(|| Promise::spawn(runtime, "session.analyses.command", sw_panels::answered(call)));
        if sent.is_err() {
            self.warning.failed = Some(format!("{what} was not sent: too many commands wait"));
        }
    }

    /// What the head of each result lane with siblings says: the settings that set it apart (TL-249).
    pub(crate) fn heads(&self) -> Vec<sw_jobs::heads::Head> {
        sw_jobs::heads::of(&self.known.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The tracks of the heat maps whose settings put the lowest bin on top (TL-266).
    pub(crate) fn falling(&self) -> Vec<TrackId> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.heat_maps.iter().filter(|h| h.settings.low_end_on_top).map(|h| h.output.track).collect()
    }

    /// Whether a spectrogram is being computed or bursts are being found: its lane grows.
    pub(crate) fn computing(&self) -> bool {
        !self.known.lock().unwrap_or_else(PoisonError::into_inner).running.is_empty()
    }

    /// What the last command or read that failed came to.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.warning.text()
    }

    /// Runs the command of the entry `chosen` in a lane's menu over `store`.
    pub(crate) fn choose(&mut self, chosen: &LaneActionChosen, store: &Store) {
        self.send_or_say(self.command(chosen, store));
    }

    /// Sends the call of the menu entry chosen; without one, says why nothing starts.
    fn send_or_say(&mut self, chosen: Option<(String, Call)>) {
        match chosen {
            Some((what, call)) => self.send(&what, call),
            None => self.warning.failed = Some(NOTHING_TO_READ.to_owned()),
        }
    }

    /// Follows the choice on an unsaved lane's band: a result asked to be saved is kept with `session.analyses.keep`,
    /// one asked to be discarded is dropped with its command, which lets its run go.
    pub(crate) fn unsaved(&mut self, chosen: &UnsavedChosen) {
        let call = match chosen {
            UnsavedChosen::SaveAsked(run) => self.kept(*run),
            UnsavedChosen::DiscardAsked(run) => self.dropped(*run),
        };
        self.send_or_say(call);
    }

    /// The command that keeps the result written to run `run` with the project; `None` for a run of no result.
    fn kept(&self, run: RunId) -> Option<(String, Call)> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let bursts = known.bursts.iter().map(|b| b.output);
        let rates = known.rates.iter().map(|r| r.output);
        let follows = known.filters.iter().map(|f| f.output).chain(known.heat_maps.iter().map(|h| h.output));
        let follows = follows.chain(known.operators.iter().map(|o| o.output));
        let mut outputs = bursts.chain(rates).chain(follows).chain(known.spectrograms.iter().map(|s| s.output));
        let output = outputs.find(|output| output.run == run)?;
        let what = "Keep the unsaved track".to_owned();
        Some((what.clone(), Box::pin(keep(self.caller(), output, what))))
    }

    /// The command that drops the result written to run `run`; `None` for a run of no result.
    fn dropped(&self, run: RunId) -> Option<(String, Call)> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let api = self.caller();
        if let Some(found) = known.bursts.iter().find(|b| b.output.run == run) {
            return Some(removed(api, Analysis::Bursts, (found.input, found.lane)));
        }
        if let Some(found) = known.rates.iter().find(|r| r.output.run == run) {
            return Some(removed(api, Analysis::Rate, (found.input, found.lane)));
        }
        if let Some(found) = known.filters.iter().find(|f| f.output.run == run) {
            return Some(removed(api, Analysis::Filter, (found.input, found.lane)));
        }
        if let Some(found) = known.heat_maps.iter().find(|h| h.output.run == run) {
            return Some(removed(api, Analysis::HeatMap, (found.input, found.lane)));
        }
        if let Some(found) = known.operators.iter().find(|o| o.output.run == run) {
            return Some(removed(api, Analysis::Operator, (found.input, found.lane)));
        }
        let found = known.spectrograms.iter().find(|s| s.output.run == run)?;
        spectrogram_removed(api, (found.input, found.lane))
    }

    /// The command of `chosen`, said in words, as a call to send.
    fn command(&self, chosen: &LaneActionChosen, store: &Store) -> Option<(String, Call)> {
        let api = self.caller();
        let track = chosen.track.track;
        let spectral = begin_spectrogram(api.clone(), store, track, &chosen.id);
        if let Some(call) = spectral.or_else(|| spectrum_view(api.clone(), store, (track, &chosen.id))) {
            return Some(call);
        }
        match chosen.id.as_str() {
            sw_jobs::bursts::BURSTS => {
                Some(begun(api, sw_jobs::bursts::series_of(store, track)?, BurstsSettings::DEFAULT.into(), "Bursts"))
            }
            sw_jobs::rate::RATE => Some(begun(api, sw_jobs::rate::events_of(store, track)?, RateSettingsOwned::DEFAULT.into(), "Rate")),
            sw_jobs::operator::SPLIT => Some(operators::split(api, sw_jobs::operator::series_of(store, track)?)),
            sw_jobs::offers::TABLE | sw_jobs::offers::HISTOGRAM => widget_call(api, &chosen.id, sw_jobs::rate::events_of(store, track)?),
            id if id.starts_with(sw_jobs::xy::PREFIX) => {
                let pair = sw_jobs::xy::pair_of(store, track, id)?;
                Some(opened(api, sw_jobs::xy::XY_VIEW, WidgetSourceOwned::Pair(pair), "XY view"))
            }
            _ => self.of_result(api, chosen),
        }
    }

    /// The command of `chosen` on a result the session already holds: a burst, a rate, a filter, a heat map, an
    /// operator's track or a spectrogram.
    fn of_result(&self, api: Caller, chosen: &LaneActionChosen) -> Option<(String, Call)> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let track = chosen.track.track;
        if chosen.id.starts_with(sw_jobs::bursts::PREFIX) {
            let found = known.bursts.iter().find(|b| b.output.track == track)?;
            return bursts::command(api, found, &known.presets, &chosen.id);
        }
        if chosen.id.starts_with(sw_jobs::rate::PREFIX) {
            let found = known.rates.iter().find(|r| r.output.track == track)?;
            return rate::command(api, found, &chosen.id);
        }
        if chosen.id.starts_with(sw_jobs::filter::PREFIX) {
            let found = known.filters.iter().find(|f| f.output.track == track)?;
            let ids = [sw_jobs::filter::COMPUTE, sw_jobs::filter::REMOVE];
            return compute_or_remove(api, (Analysis::Filter, ids), (found.input, found.lane, found.settings.clone().into()), &chosen.id);
        }
        if chosen.id.starts_with(sw_jobs::heat_map::PREFIX) {
            let found = known.heat_maps.iter().find(|h| h.output.track == track)?;
            let ids = [sw_jobs::heat_map::COMPUTE, sw_jobs::heat_map::REMOVE];
            return compute_or_remove(api, (Analysis::HeatMap, ids), (found.input, found.lane, found.settings.clone().into()), &chosen.id);
        }
        if chosen.id.starts_with(sw_jobs::operator::PREFIX) {
            return operators::command(api, known.operators.iter().find(|o| o.output.track == track)?, &chosen.id);
        }
        spectrogram_result(api, &chosen.id, &known, track)
    }
}

/// The call that opens the Spectrum view of the sound of `track` for entry `id` Spectrum (TL-291); `None` for another
/// entry, or a track that holds no sound. The view reads the timeline's selection, so the span entry opens the same.
#[cfg(not(target_arch = "wasm32"))]
fn spectrum_view(api: Caller, store: &Store, (track, id): (TrackId, &str)) -> Option<(String, Call)> {
    if id != sw_jobs::spectrum::SPECTRUM {
        return None;
    }
    let input = sw_jobs::spectrogram::sound_of(store, track)?;
    Some(opened(api, sw_jobs::spectrum::SPECTRUM_VIEW, WidgetSourceOwned::Track(input), "Spectrum"))
}

/// On the web no spectrum is computed (TL-291).
#[cfg(target_arch = "wasm32")]
fn spectrum_view(_api: Caller, _store: &Store, _on: (TrackId, &str)) -> Option<(String, Call)> {
    None
}

/// The call that begins Analyse ▸ Spectrogram of `track`, a lane beside those it has (TL-249); `None` for another
/// entry's id, or where `track` holds no sound a spectrogram can read. The browser computes no spectrogram.
#[cfg(not(target_arch = "wasm32"))]
fn begin_spectrogram(api: Caller, store: &Store, track: TrackId, id: &str) -> Option<(String, Call)> {
    if id != sw_jobs::spectrogram::SPECTROGRAM {
        return None;
    }
    Some(begun(
        api,
        sw_jobs::spectrogram::sound_of(store, track)?,
        SpectrogramSettings::DEFAULT.into(),
        "Spectrogram",
    ))
}

#[cfg(target_arch = "wasm32")]
fn begin_spectrogram(_api: Caller, _store: &Store, _track: TrackId, _id: &str) -> Option<(String, Call)> {
    None
}

/// The call that drops result lane `lane` of the spectrograms of `input`.
#[cfg(not(target_arch = "wasm32"))]
fn spectrogram_removed(api: Caller, (input, lane): (TrackRef, ResultLane)) -> Option<(String, Call)> {
    Some(removed(api, Analysis::Spectrogram, (input, lane)))
}

#[cfg(target_arch = "wasm32")]
fn spectrogram_removed(_api: Caller, _on: (TrackRef, ResultLane)) -> Option<(String, Call)> {
    None
}

/// The command of entry `id` of the spectrogram lane of `track`'s result, if it is one; `None` for another entry's
/// id, or for a track that holds no spectrogram. The browser computes no spectrogram.
#[cfg(not(target_arch = "wasm32"))]
fn spectrogram_result(api: Caller, id: &str, known: &Known, track: TrackId) -> Option<(String, Call)> {
    let spectrogram = known.spectrograms.iter().find(|s| s.output.track == track)?;
    if id == sw_jobs::spectrogram::REMOVE {
        return spectrogram_removed(api, (spectrogram.input, spectrogram.lane));
    }
    let on = (spectrogram.input, Some(spectrogram.lane));
    if id == sw_jobs::spectrogram::COMPUTE {
        let what = "Compute waiting spectrograms".to_owned();
        return Some((what.clone(), Box::pin(started(api, on, spectrogram.settings.into(), what))));
    }
    let settings = sw_jobs::spectrogram::changed(spectrogram.settings, id)?;
    let what = "New spectrogram settings".to_owned();
    Some((what.clone(), Box::pin(started(api, on, settings.into(), what))))
}

#[cfg(target_arch = "wasm32")]
fn spectrogram_result(_api: Caller, _id: &str, _known: &Known, _track: TrackId) -> Option<(String, Call)> {
    None
}

/// The span of session time `range` of the view's clock stands for: one tick a nanosecond from the session's zero.
/// `None` for an instant.
fn session_span(range: TickSpan) -> Option<TimeRange> {
    let at = |tick: Tick| SessionTime::new(Nanos::new(tick.0));
    TimeRange::new(at(range.start()), at(range.end())).ok()
}

/// What `track`'s submenu under Analyse span says: its label, and the file of its first run where it has one.
pub(crate) fn track_name(commands: &Commands, store: &Store, track: TrackId) -> String {
    let run = sw_jobs::runs_over(store, track).into_iter().next();
    let def = |run| {
        store
            .described(run)
            .ok()?
            .tracks
            .values()
            .find(|def| describe::track_def_id(def) == track)
            .map(|def| def.label.clone())
    };
    let label = run.and_then(def).unwrap_or_else(|| format!("track {:#x}", track.0));
    match run.and_then(|run| commands.file_of(run)) {
        Some(file) => format!("{label} · {file}"),
        None => label,
    }
}

/// The call of Analyse span entry `id` over `range` of the view's clock, said in words: the analysis of its track with
/// the default settings of its kind, over that span alone. `None` for another entry's id, or a track that no longer
/// holds what the analysis reads.
fn span_command(api: Caller, (id, range): (&str, TickSpan), store: &Store) -> Option<(String, Call)> {
    let (track, analysis) = sw_jobs::offers::span_chosen(id)?;
    if let Some(opened) = spectrum_view(api.clone(), store, (track, analysis)) {
        return Some(opened);
    }
    let span = session_span(range)?;
    let (input, settings, what): (TrackRef, AnalysisSettingsOwned, &str) = match analysis {
        #[cfg(not(target_arch = "wasm32"))]
        sw_jobs::spectrogram::SPECTROGRAM => {
            (sw_jobs::spectrogram::sound_of(store, track)?, SpectrogramSettings::DEFAULT.into(), "Spectrogram")
        }
        sw_jobs::bursts::BURSTS => (sw_jobs::bursts::series_of(store, track)?, BurstsSettings::DEFAULT.into(), "Bursts"),
        sw_jobs::rate::RATE => (sw_jobs::rate::events_of(store, track)?, RateSettingsOwned::DEFAULT.into(), "Rate"),
        _ => return None,
    };
    let what = format!("{what} of the span");
    Some((what.clone(), Box::pin(spanned(api, (input, span), settings, what))))
}

/// Starts the analysis of `input` over `span` alone with `settings`, whose kind is the analysis', on a new result lane.
async fn spanned(api: Caller, (input, span): (TrackRef, TimeRange), settings: AnalysisSettingsOwned, what: String) -> Done {
    let result = api.session().analyses().start_span(&api.cx(), input, span, settings).await;
    Done::Sent { what, result: result.map(drop).map_err(|e| e.to_string()) }
}

/// `offer` as the timeline widget's menu wants it.
fn lane_action(offer: Offer) -> LaneAction {
    LaneAction {
        id: offer.id,
        label: offer.label,
        hover: offer.hover,
        off: offer.off,
        menu: offer.menu,
        checked: offer.checked,
    }
}

/// The call that opens the table or the histogram `id` on the events of `input`.
fn widget_call(api: Caller, id: &str, input: TrackRef) -> Option<(String, Call)> {
    let (kind, what) = match id {
        sw_jobs::offers::TABLE => (crate::EVENT_TABLE, "Table"),
        sw_jobs::offers::HISTOGRAM => (crate::EVENT_HISTOGRAM, "Histogram"),
        _ => return None,
    };
    Some(opened(api, kind, WidgetSourceOwned::Track(input), what))
}

/// Opens a widget of kind `kind` on `source` in the layout, said in words as `what`, as a call to send.
fn opened(api: Caller, kind: &'static str, source: WidgetSourceOwned, what: &str) -> (String, Call) {
    (what.to_owned(), Box::pin(open(api, kind, source, what.to_owned())))
}

/// A command sent from a lane's menu.
pub(crate) type Call = std::pin::Pin<Box<dyn std::future::Future<Output = Done> + Send>>;

/// Reads the spectrograms, the bursts, their presets, the rates, the filters, the heat maps, the operators and the jobs that run.
async fn read(api: Caller) -> Result<Done, Failed> {
    let (cx, session) = (api.cx(), api.session());
    let list = session.analyses().list(&cx).await?.into_inner();
    let AnalysesByKind { spectrograms, bursts, rates, filters, heat_maps, operators } = AnalysesByKind::of(list);
    let presets = session.analyses().presets(&cx).await?.into_inner();
    let jobs = session.jobs().list(&cx).await?.into_inner();
    let running = jobs.iter().filter(|job| job.state == JobStateOwned::Running).map(|job| job.id).collect();
    Ok(Done::Read(Known {
        spectrograms,
        bursts,
        presets,
        rates,
        filters,
        heat_maps,
        operators,
        running,
    }))
}

/// Starts the analysis of `input` with the default `settings` of its kind on a result lane beside those it has
/// (TL-249), said in words as `what`, as a call to send.
fn begun(api: Caller, input: TrackRef, settings: AnalysisSettingsOwned, what: &str) -> (String, Call) {
    (what.to_owned(), Box::pin(started(api, (input, None), settings, what.to_owned())))
}

/// Starts the analysis of `input` with `settings`, whose kind is the analysis', on result lane `lane`, a new one with
/// none.
pub(crate) async fn started(
    api: Caller,
    (input, lane): (TrackRef, Option<ResultLane>),
    settings: AnalysisSettingsOwned,
    what: String,
) -> Done {
    let result = api.session().analyses().start(&api.cx(), input, lane, settings).await;
    Done::Sent { what, result: result.map(drop).map_err(|e| e.to_string()) }
}

/// Opens a widget of kind `kind` on `source` in the layout.
async fn open(api: Caller, kind: &'static str, source: WidgetSourceOwned, what: String) -> Done {
    let result = match MaxLen::new(kind.to_owned()) {
        Ok(kind) => {
            let opened = api.layouts().open_widget(&api.cx(), kind, Some(source)).await;
            opened.map(drop).map_err(|e| e.to_string())
        }
        Err(e) => Err(e.to_string()),
    };
    Done::Sent { what, result }
}

/// Keeps derived track `output` with the project.
async fn keep(api: Caller, output: TrackRef, what: String) -> Done {
    let result = api.session().analyses().keep(&api.cx(), output).await;
    Done::Sent { what, result: result.map_err(|e| e.to_string()) }
}

/// The command of entry `id` of a result lane whose menu holds only Compute and Remove (`ids`), such as a filter's, over lane `lane` of `input`, said in words, as a call to send.
pub(crate) fn compute_or_remove(
    api: Caller,
    (analysis, [compute, remove]): (Analysis, [&str; 2]),
    (input, lane, settings): (TrackRef, ResultLane, AnalysisSettingsOwned),
    id: &str,
) -> Option<(String, Call)> {
    if id == remove {
        return Some(removed(api, analysis, (input, lane)));
    }
    (id == compute).then(|| {
        let what = format!("Compute waiting {}s", analysis.name());
        (what.clone(), Box::pin(started(api, (input, Some(lane)), settings, what)) as Call)
    })
}

/// An analysis whose result a lane's Remove drops.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Analysis {
    /// The bursts of a series (TL-15).
    Bursts,
    /// The rate of an events lane (TL-17).
    Rate,
    /// A filter track of an events lane (TL-263).
    Filter,
    /// The heat map of an events lane (TL-264).
    HeatMap,
    /// An operator on a series, such as one of its channels (TL-283).
    Operator,
    /// The spectrogram of a sound (TL-10).
    Spectrogram,
}

/// The call that drops result lane `lane` of `analysis` of track `input`, said in words, as a call to send.
pub(crate) fn removed(api: Caller, analysis: Analysis, on: (TrackRef, ResultLane)) -> (String, Call) {
    let what = format!("Remove {}", analysis.name());
    (what.clone(), Box::pin(remove(api, analysis, on, what)))
}

impl Analysis {
    /// Its name in a command's words: "bursts", "heat map".
    const fn name(self) -> &'static str {
        match self {
            Self::Bursts => "bursts",
            Self::Rate => "rate",
            Self::Filter => "filter",
            Self::HeatMap => "heat map",
            Self::Operator => "operator track",
            Self::Spectrogram => "spectrogram",
        }
    }

    /// Its kind in the session's commands.
    const fn kind(self) -> AnalysisKind {
        match self {
            Self::Bursts => AnalysisKind::Bursts,
            Self::Rate => AnalysisKind::Rate,
            Self::Filter => AnalysisKind::Filter,
            Self::HeatMap => AnalysisKind::HeatMap,
            Self::Operator => AnalysisKind::Operator,
            Self::Spectrogram => AnalysisKind::Spectrogram,
        }
    }
}

/// Drops result lane `lane` of `analysis` of `input`.
async fn remove(api: Caller, analysis: Analysis, (input, lane): (TrackRef, ResultLane), what: String) -> Done {
    let (session, cx) = (api.session(), api.cx());
    let result = session.analyses().drop(&cx, input, analysis.kind(), lane).await;
    Done::Sent { what, result: result.map_err(|e| e.to_string()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::SessionTime;
    use sw_commands::{SettledTasks, Tick};
    use ve_basics::calls::im_promise::{Runtime, Settings, Wake};

    /// A clock that stands at session time 0.
    struct Still;

    impl sw_commands::Clock for Still {
        fn now(&self) -> SessionTime {
            SessionTime::new(ww_si::Nanos::new(0))
        }

        fn wall_zero(&self) -> Tick {
            Tick(0)
        }

        fn sleep_until(&self, _at: SessionTime) -> wire_weaver::call::BoxFuture<'static, ()> {
            Box::pin(std::future::pending())
        }
    }

    /// A choice made on a lane that went meanwhile says that nothing started (TL-278).
    #[test]
    fn a_choice_that_cannot_run_is_never_silent() {
        let actors =
            sw_actors::Actors::new("ada", sw_actors::Settings::default(), sw_commands::Clock::now(&Still)).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), Arc::new(Still), Arc::new(SettledTasks::new()), [7; 16]);
        let (runtime, _calls) = Runtime::manual(Wake::None, Settings::default());
        let mut analyses = Analyses::new(commands.caller().promises(runtime));
        assert_eq!(analyses.failed(), None);
        analyses.unsaved(&UnsavedChosen::DiscardAsked(RunId { record: [9; 16], nonce: 9 }));
        assert_eq!(analyses.failed(), Some(NOTHING_TO_READ));
    }
}

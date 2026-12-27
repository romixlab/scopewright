//! Analyses of a track from its lane's menu (TL-10). A series lane's menu offers Analyse ▸ Spectrogram; the spectrogram
//! then shows as a heat-map lane right under its sound, and its own menu holds its settings: FFT size, window, overlap
//! and engine, each ticked where it holds, and Remove. A change of settings computes it again. Any series lane's menu
//! offers Analyse ▸ Bursts too (TL-15, module `bursts`), and any events lane's Analyse ▸ Rate (TL-17, module `rate`),
//! Filter (TL-263), Heat map (TL-264), Table (TL-18) and Histogram (TL-19): those last two open a widget of the layout
//! bound to the track, with `layouts.open_widget`. Only the command `session.analyses.start` makes a filter or a heat
//! map, as it names the field and its range or bins; their lanes' menus hold Compute and Remove. XY with ▸ another series of the run opens the XY view bound to the pair (TL-262).
//! Any series lane's menu offers Operators ▸ Split channels too (TL-283, module `operators`), and the project's
//! analysis scripts by their names (SCR-4, module `scripted`).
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
//!
//! A command that failed, and a job that failed later, mark the lane they were on ([Analyses::failed_lanes]), not only
//! the tile's light (TL-315). A job that failed since the last read and a Compute again that was refused are told in a
//! toast too (TL-330, module `toasts`).

use crate::names::{lane_name, lane_name_in};
use crate::place::session_span;
use crate::spans::{respan_command, span_command, told};
use crate::{bursts, operators, rate, scripted};
use eventfull_timeline::widget::{LaneActionChosen, LaneActions, LaneInput, SelectionActions, UnsavedChosen};
use eventfull_view::status::LaneState;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use sw_api::Caller;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api::sw_capture_api::{Capture as _, CaptureState, JsonTextOwned};
use sw_api::sw_charts_api::Charts as _;
use sw_api::sw_script_api::{ScriptUse, Scripts as _};
#[cfg(not(target_arch = "wasm32"))]
use sw_api::sw_session_api::SpectrogramSettings;
use sw_api::sw_session_api::{
    Analyses as _, AnalysesByKind, AnalysisKind, AnalysisSettingsOwned, BurstsSettings, ChangeKind, JobId, JobInfoOwned, JobStateOwned,
    RateSettingsOwned, ResultLane,
};
use sw_api_types::ww_si::Millis;
use sw_api_types::{RunId, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::{LaneTrack, Store};
use sw_capture::{Tick, TickSpan};
use sw_commands::Commands;
use sw_jobs::NoResult;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Promise, Spec};
use ww_api::prelude::MaxLen;

/// How long after a read that failed the panel reads again.
const RETRY: Millis<u32> = Millis::new(1_000);

/// What the panel says of an entry or a button chosen on a lane drawn before its track or its result went.
const NOTHING_TO_READ: &str = "Nothing started: the track no longer holds what this choice reads";

/// What the panel calls the command that computes a stale result again.
pub(crate) const COMPUTE_AGAIN: &str = "Compute again";

/// What the menus know of the session's analyses, from the last read.
pub(crate) type Known = sw_jobs::Known;

/// What a finished call gives the panel.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the analyses and the jobs; `failed` are the results whose job failed, and why.
    Read {
        known: Known,
        failed: Vec<(TrackId, JobId, String)>,
    },
    /// A command ended; `what` says it in words.
    Sent { what: String, result: Result<(), String> },
    /// The table at `path` is being made, or why it is not.
    Table { path: String, result: Result<(), String> },
}

/// What a finished call gives the panel, and the lane its command was chosen on.
#[derive(Debug)]
struct Answer {
    on: Option<LaneTrack>,
    done: Done,
}

/// The lane menus' analyses, and the commands they sent.
pub(crate) struct Analyses {
    api: Api,
    feed: Feed<Answer, Failed, Changes>,
    /// Shared with the menus the timeline draws.
    known: Arc<Mutex<Known>>,
    /// The span selected in the timeline as of the last frame, shared with the menus it draws.
    selection: Arc<Mutex<Option<TimeRange>>>,
    /// The results whose job failed and why, from the last read; `None` before the first of the store.
    jobs_failed: Option<Vec<(TrackId, JobId, String)>>,
    warning: Warning,
    /// The store of the session the analyses are of. Weak: it keeps no closed project open.
    shown: Weak<Store>,
}

/// What the tile's LED warns about.
#[derive(Debug, Default)]
struct Warning {
    /// Why the last read failed, until a read succeeds.
    unread: Option<String>,
    /// What the last command came to if it failed, until one succeeds or the panel shows another store.
    failed: Option<Failure>,
}

/// A command that failed, or that could not be sent.
#[derive(Debug)]
struct Failure {
    /// The lane it was chosen on; none for a choice on no lane.
    on: Option<LaneTrack>,
    /// What it came to.
    text: String,
}

impl Warning {
    /// The words: the failed read's before the failed command's.
    fn text(&self) -> Option<&str> {
        self.unread.as_deref().or(self.failed.as_ref().map(|failed| failed.text.as_str()))
    }
}

impl Analyses {
    /// The analyses through `api`, the command API behind its gate.
    pub(crate) fn new(api: Api) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), |what| matches!(what, ChangeKind::Jobs | ChangeKind::Capture | ChangeKind::Scripts)),
            api,
            known: Arc::default(),
            selection: Arc::default(),
            jobs_failed: None,
            warning: Warning::default(),
            shown: Weak::new(),
        }
    }

    /// Takes the span selected in the timeline, which a result lane's menu offers to compute (TL-361).
    pub(crate) fn select(&self, range: Option<TickSpan>) {
        *self.selection.lock().unwrap_or_else(PoisonError::into_inner) = range.and_then(session_span);
    }

    /// The entries of a lane's menu over the session `commands` shows, for [eventfull_timeline::widget::Timeline::set_lane_actions].
    pub(crate) fn actions(&self, commands: Commands) -> LaneActions {
        let (known, selection) = (Arc::clone(&self.known), Arc::clone(&self.selection));
        Box::new(move |lane| {
            let selection = *selection.lock().unwrap_or_else(PoisonError::into_inner);
            let known = known.lock().unwrap_or_else(PoisonError::into_inner);
            let captures = commands.captures();
            let holds = if sw_chart_tracks::holds_samples(captures.store(), lane.track) {
                LaneInput::Samples
            } else {
                LaneInput::Events
            };
            crate::lane_entries::drawn(sw_jobs::offers::of(&captures, lane.track, (&known, selection)), holds)
        })
    }

    /// The Analyse span and Make a table entries of the selection's menu over the session `commands` shows, for
    /// [eventfull_timeline::widget::Timeline::set_selection_actions] (TL-255): none without a selected range.
    pub(crate) fn span_actions(commands: Commands) -> SelectionActions {
        Box::new(move |selection| {
            let Some(span) = selection.range().and_then(session_span) else {
                return Vec::new();
            };
            let captures = commands.captures();
            let store = captures.store();
            let wall_zero = crate::folds::Folds::of(&commands).wall_zero();
            let tracks = selection.tracks().map_or_else(|| store.all_layers().into_keys().collect(), <[TrackId]>::to_vec);
            let named: Vec<(TrackId, String)> = tracks.into_iter().map(|track| (track, lane_name(&captures, track))).collect();
            let analyses = sw_jobs::offers::span_offers(&captures, (span, wall_zero), &named).into_iter();
            let tables = crate::to_table::offers(&captures, span, &named);
            analyses.map(crate::lane_entries::plain).chain(tables).collect()
        })
    }

    /// Runs entry `id` of the selection's menu over `range`, the selection's, of the session `commands` shows: Make a table
    /// (DATA-7), else Analyse span (TL-255).
    pub(crate) fn choose_span(&mut self, commands: &Commands, (id, range): (&str, TickSpan), store: &Store) {
        match crate::to_table::chosen(commands, self.caller(), (id, session_span(range))) {
            Some((track, call)) => self.send_or_say(Some(track.into()), call),
            None => self.analyse_span(id, range, store),
        }
    }

    /// Runs Analyse span entry `id` of the selection's menu over `range`, the selection's, of `store` (TL-255).
    fn analyse_span(&mut self, id: &str, range: TickSpan, store: &Store) {
        let on = sw_jobs::offers::span_chosen(id).map(|(track, _)| track.into());
        self.send_or_say(on, span_command(self.caller(), (id, range), store));
    }

    /// Knows the analyses of the session `commands` shows from its first frame on: the reads of [Self::poll] answer
    /// frames later, and the heads and heights of a project's result lanes go by them.
    pub(crate) fn over(&mut self, commands: &Commands) {
        let captures = commands.captures();
        if std::ptr::eq(self.shown.as_ptr(), Arc::as_ptr(captures.store())) {
            return;
        }
        self.shown = Arc::downgrade(captures.store());
        *self.known.lock().unwrap_or_else(PoisonError::into_inner) = commands.known_analyses();
        // A command that failed says nothing about another project's analyses.
        self.warning.failed = None;
        self.jobs_failed = None;
    }

    /// Takes the answers of finished calls; reads again when a job moved. Never blocks.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        let api = &self.api;
        for done in self.feed.poll(ctx, || sw_panels::run(api, Spec::read("session.analyses.read"), read)) {
            let Answer { on, done } = match done {
                Ok(answer) => answer,
                Err(failure) => {
                    let text = format!("A command failed: {failure}");
                    self.warning.failed = Some(Failure { on: None, text });
                    continue;
                }
            };
            match done {
                Done::Read { known, failed } => {
                    *self.known.lock().unwrap_or_else(PoisonError::into_inner) = known;
                    self.tell_new(ctx, &failed);
                    self.jobs_failed = Some(failed);
                    self.warning.unread = None;
                }
                Done::Sent { what, result } => {
                    let result = result.map_err(|error| format!("{what} failed: {error}"));
                    self.ended(ctx, on, (told(&what), result));
                }
                Done::Table { path, result } => {
                    if result.is_ok() {
                        let text = format!("{} appears on the Data page once it is made", sw_panels::shown(&path));
                        sw_panels::notice::raise(ctx, "Making a table", text);
                    }
                    self.ended(ctx, on, (true, result));
                }
            }
        }
        if let Some(error) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            self.warning.unread = Some(format!("The analyses could not be read: {error}"));
        }
    }

    /// Notes the `result` of a command chosen on lane `on`; why it failed is told in a toast too where `is_told`.
    fn ended(&mut self, ctx: &egui::Context, on: Option<LaneTrack>, (is_told, result): (bool, Result<(), String>)) {
        let failed = result.err();
        if let (Some(why), Some(on), true) = (&failed, on, is_told) {
            self.tell(ctx, on.track, why);
        }
        self.warning.failed = failed.map(|text| Failure { on, text });
    }

    /// Tells in a toast why each job of `failed` that is new since the last read failed: none of those that had when
    /// the store's analyses were read first.
    fn tell_new(&self, ctx: &egui::Context, failed: &[(TrackId, JobId, String)]) {
        let Some(before) = &self.jobs_failed else { return };
        for (track, _, why) in failed.iter().filter(|new| !before.contains(new)) {
            self.tell(ctx, *track, why);
        }
    }

    /// Tells in a toast `why` the result lane of `track` was not computed.
    fn tell(&self, ctx: &egui::Context, track: TrackId, why: &str) {
        if let Some(store) = self.shown.upgrade() {
            crate::toasts::raise(ctx, track, (lane_name_in(&store, track), why.to_owned()));
        }
    }

    /// The command API as the person at the window, for a call to send.
    fn caller(&self) -> Caller {
        sw_panels::caller(&self.api)
    }

    /// Sends `call`, a command said in words as `what`, chosen on lane `on`.
    fn send(&mut self, on: Option<LaneTrack>, (what, call): (&str, Call)) {
        let runtime = self.api.runtime();
        let answer = async move { Answer { on, done: call.await } };
        let sent = self.feed.send(|| Promise::spawn(runtime, "session.analyses.command", sw_panels::answered(answer)));
        if sent.is_err() {
            let text = format!("{what} was not sent: too many commands wait");
            self.warning.failed = Some(Failure { on, text });
        }
    }

    /// What the heads of the result lanes hold: the settings that set a lane apart from its siblings (TL-249), the
    /// channel switch of a spectrogram of a series in `store` with several channels. `wall_zero` is the UTC of session
    /// time 0 where the ruler reads dates.
    pub(crate) fn heads(&self, store: &Store, wall_zero: Option<Tick>) -> crate::head::Heads {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        crate::head::Heads {
            texts: sw_jobs::heads::of(&known, wall_zero),
            channels: sw_jobs::heads::channel_switches(store, &known),
            sounds: Vec::new(),
        }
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

    /// The lanes to mark failed and why: the results whose job failed, and the lane of the last command that failed.
    pub(crate) fn failed_lanes(&self) -> Vec<(LaneTrack, String)> {
        let jobs = self.jobs_failed.iter().flatten().map(|(track, _, why)| ((*track).into(), why.clone()));
        let command = self.warning.failed.as_ref().and_then(|failed| Some((failed.on?, failed.text.clone())));
        jobs.chain(command).collect()
    }

    /// The states of result lanes `store` does not tell of: the failed ones, and those whose new result is computed but
    /// not shown yet (TL-361), which come last as a job that runs says more than one that failed before it.
    pub(crate) fn lane_states(&self, store: &Store) -> Vec<(LaneTrack, LaneState)> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let computing = sw_jobs::computing_unshown(store, &known).into_iter();
        let computing = computing.map(|track| (track.into(), LaneState::Computing { progress: None }));
        let failed = self.failed_lanes().into_iter().map(|(lane, reason)| (lane, LaneState::Failed { reason }));
        failed.chain(computing).collect()
    }

    /// Runs the command of the entry `chosen` in a lane's menu over the store of `commands`, or of the button on one of
    /// the `heads` that stands for it.
    pub(crate) fn choose(&mut self, chosen: &LaneActionChosen, (commands, heads, store): (&Commands, &crate::head::Heads, &Store)) {
        let sound = crate::sounds::command((self.caller(), commands), &heads.sounds, chosen);
        let look = sound.or_else(|| crate::lane_looks::command(self.caller(), chosen));
        self.send_or_say(Some(chosen.track), look.or_else(|| self.command(chosen, store)));
    }

    /// Sends the call of the menu entry chosen on lane `on`; without one, says why nothing starts.
    fn send_or_say(&mut self, on: Option<LaneTrack>, chosen: Option<(String, Call)>) {
        match chosen {
            Some((what, call)) => self.send(on, (&what, call)),
            None => self.warning.failed = Some(Failure { on, text: NOTHING_TO_READ.to_owned() }),
        }
    }

    /// Follows the choice on an unsaved lane's band: a result asked to be saved is kept with `session.analyses.keep`,
    /// one asked to be discarded is dropped with its command, which lets its run go.
    pub(crate) fn unsaved(&mut self, chosen: &UnsavedChosen) {
        let call = match chosen {
            UnsavedChosen::SaveAsked(run) => self.kept(*run),
            UnsavedChosen::DiscardAsked(run) => self.dropped(*run),
        };
        self.send_or_say(None, call);
    }

    /// The command that keeps the result written to run `run` with the project; `None` for a run of no result.
    fn kept(&self, run: RunId) -> Option<(String, Call)> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let bursts = known.bursts.iter().map(|b| b.output);
        let rates = known.rates.iter().map(|r| r.output);
        let follows = known.filters.iter().map(|f| f.output).chain(known.heat_maps.iter().map(|h| h.output));
        let follows = follows.chain(known.operators.iter().map(|o| o.output));
        let follows = follows.chain(known.scripted.iter().map(|s| s.output));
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
        if let Some(found) = known.scripted.iter().find(|s| s.output.run == run) {
            return Some(removed(api, Analysis::Script, (found.input, found.lane)));
        }
        let found = known.spectrograms.iter().find(|s| s.output.run == run)?;
        spectrogram_removed(api, (found.input, found.lane))
    }

    /// The command of `chosen`, said in words, as a call to send.
    fn command(&self, chosen: &LaneActionChosen, store: &Store) -> Option<(String, Call)> {
        let api = self.caller();
        let track = chosen.track.track;
        let id = chosen.id.as_str();
        if sw_jobs::recompute::is_entry(id) {
            let what = COMPUTE_AGAIN.to_owned();
            return Some((what.clone(), Box::pin(recompute(api, track, what))));
        }
        if let Some(entry) = sw_jobs::respan::Entry::of(id) {
            let selection = *self.selection.lock().unwrap_or_else(PoisonError::into_inner);
            let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
            return respan_command(api, (track, entry), (sw_jobs::respan::span_of(&known, track), selection));
        }
        let begun = begin_spectrogram(api.clone(), store, track, id)
            .or_else(|| spectrum_view(api.clone(), store, (track, id)))
            .or_else(|| begin_on_track(api.clone(), store, (track, id)));
        if begun.is_some() {
            return begun;
        }
        match id {
            sw_jobs::offers::TABLE | sw_jobs::offers::HISTOGRAM => widget_call(api, id, sw_jobs::rate::events_of(store, track)?),
            id if id.starts_with(sw_jobs::xy::PREFIX) => {
                let pair = sw_jobs::xy::pair_of(store, track, id)?;
                Some(opened(api, sw_jobs::xy::XY_VIEW, WidgetSourceOwned::Pair(pair), "XY view"))
            }
            id if id.starts_with(sw_jobs::charts::PREFIX) => {
                let chart = sw_jobs::charts::chosen(store, track, id)?;
                let what = chart.title().to_owned();
                Some((what.clone(), Box::pin(open_chart(api, chart, what))))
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
        compute_or_remove_result(api.clone(), &chosen.id, &known, track).or_else(|| spectrogram_result(api, &chosen.id, &known, track))
    }
}

/// The call of entry `id` that begins the bursts, the rate, the split or a script of `track`; `None` for another entry's id, or
/// where `track` no longer holds what it reads.
fn begin_on_track(api: Caller, store: &Store, (track, id): (TrackId, &str)) -> Option<(String, Call)> {
    match id {
        sw_jobs::bursts::BURSTS => Some(begun(api, sw_jobs::series::series_of(store, track)?, BurstsSettings::DEFAULT.into(), "Bursts")),
        sw_jobs::rate::RATE => Some(begun(api, sw_jobs::rate::events_of(store, track)?, RateSettingsOwned::DEFAULT.into(), "Rate")),
        sw_jobs::operator::SPLIT => Some(operators::split(api, sw_jobs::operator::series_of(store, track)?)),
        _ => scripted::start(api, store, (track, id)),
    }
}

/// The command of entry `id` of the lane of `track`'s filter, heat map, operator or script, whose menus hold only Compute and
/// Remove; `None` for another entry's id, or a track of no such result.
fn compute_or_remove_result(api: Caller, id: &str, known: &Known, track: TrackId) -> Option<(String, Call)> {
    if id.starts_with(sw_jobs::filter::PREFIX) {
        let found = known.filters.iter().find(|f| f.output.track == track)?;
        let ids = [sw_jobs::filter::COMPUTE, sw_jobs::filter::REMOVE];
        return compute_or_remove(api, (Analysis::Filter, ids), (found.input, found.lane, found.settings.clone().into()), id);
    }
    if id.starts_with(sw_jobs::heat_map::PREFIX) {
        let found = known.heat_maps.iter().find(|h| h.output.track == track)?;
        let ids = [sw_jobs::heat_map::COMPUTE, sw_jobs::heat_map::REMOVE];
        return compute_or_remove(api, (Analysis::HeatMap, ids), (found.input, found.lane, found.settings.clone().into()), id);
    }
    if id.starts_with(sw_jobs::operator::PREFIX) {
        return operators::command(api, known.operators.iter().find(|o| o.output.track == track)?, id);
    }
    if [sw_jobs::scripted::COMPUTE, sw_jobs::scripted::REMOVE].contains(&id) {
        let found = known
            .scripted
            .iter()
            .find(|s| s.output.track == track || s.more.iter().any(|more| more.track == track))?;
        return scripted::command(api, found, id);
    }
    None
}

/// The call that opens the Spectrum view of the series of `track` for entry `id` Spectrum (TL-291); `None` for another
/// entry, or a track that is no series of numbers. The view reads the timeline's selection, so the span entry opens the same.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn spectrum_view(api: Caller, store: &Store, (track, id): (TrackId, &str)) -> Option<(String, Call)> {
    if id != sw_jobs::spectrum::SPECTRUM {
        return None;
    }
    let input = sw_jobs::series::series_of(store, track)?;
    Some(opened(api, sw_jobs::spectrum::SPECTRUM_VIEW, WidgetSourceOwned::Track(input), "Spectrum"))
}

/// On the web no spectrum is computed (TL-291).
#[cfg(target_arch = "wasm32")]
pub(crate) fn spectrum_view(_api: Caller, _store: &Store, _on: (TrackId, &str)) -> Option<(String, Call)> {
    None
}

/// The call that begins Analyse ▸ Spectrogram of `track`, a lane beside those it has (TL-249); `None` for another
/// entry's id, or where `track` is no series of numbers. The browser computes no spectrogram.
#[cfg(not(target_arch = "wasm32"))]
fn begin_spectrogram(api: Caller, store: &Store, track: TrackId, id: &str) -> Option<(String, Call)> {
    if id != sw_jobs::spectrogram::SPECTROGRAM {
        return None;
    }
    Some(begun(
        api,
        sw_jobs::series::series_of(store, track)?,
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

/// Reads the spectrograms, the bursts, their presets, the rates, the filters, the heat maps, the operators, the jobs that run
/// and the run that is recorded.
async fn read(api: Caller) -> Result<Answer, Failed> {
    let (cx, session) = (api.cx(), api.session());
    let list = session.analyses().list(&cx).await?.into_inner();
    let AnalysesByKind {
        spectrograms,
        bursts,
        rates,
        filters,
        heat_maps,
        operators,
        scripted,
    } = AnalysesByKind::of(list);
    let presets = session.analyses().presets(&cx).await?.into_inner();
    let jobs = session.jobs().list(&cx).await?.into_inner();
    let running = jobs.iter().filter(|job| job.state == JobStateOwned::Running).map(|job| job.id).collect();
    let recording = match api.capture().state(&cx).await? {
        CaptureState::Recording { at, .. } => Some(at.run),
        _ => None,
    };
    let scripts = api.scripts().list(&cx).await?.into_inner();
    let analysis_scripts = scripts.into_iter().filter(|script| script.used_as == ScriptUse::Analysis).collect();
    let known = Known {
        spectrograms,
        bursts,
        presets,
        rates,
        filters,
        heat_maps,
        operators,
        scripted,
        analysis_scripts,
        running,
        recording,
    };
    let failed = failed_results(&known, &jobs);
    Ok(Answer { on: None, done: Done::Read { known, failed } })
}

/// The tracks of the results of `known` whose job, of `jobs`, failed, and why; a cancelled one is no trouble.
fn failed_results(known: &Known, jobs: &[JobInfoOwned]) -> Vec<(TrackId, JobId, String)> {
    let ended = sw_jobs::without_result(known, jobs).into_iter();
    ended
        .filter(|(_, _, why)| matches!(why, NoResult::Failed(_)))
        .map(|(track, job, why)| (track, job, why.to_string()))
        .collect()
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
            let opened = api.layouts().open_widget(&api.cx(), kind, Some(source), None, None, None).await;
            opened.map(drop).map_err(|e| e.to_string())
        }
        Err(e) => Err(e.to_string()),
    };
    Done::Sent { what, result }
}

/// Opens `chart` in the layout.
async fn open_chart(api: Caller, chart: sw_chart_tracks::Spec, what: String) -> Done {
    let result = match MaxLen::new(chart.json().to_string()) {
        Ok(json) => {
            let opened = api.charts().open(&api.cx(), JsonTextOwned { json }, None).await;
            opened.map(drop).map_err(|e| e.to_string())
        }
        Err(e) => Err(e.to_string()),
    };
    Done::Sent { what, result }
}

/// Computes the stale result of derived track `track` again.
async fn recompute(api: Caller, track: TrackId, what: String) -> Done {
    let result = api.session().analyses().recompute(&api.cx(), track).await;
    Done::Sent { what, result: result.map(drop).map_err(|e| e.to_string()) }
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
    /// An analysis script of the project (SCR-4).
    Script,
    /// The spectrogram of a series (TL-10).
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
            Self::Script => "script track",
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
            Self::Script => AnalysisKind::Script,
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
    use sw_api::sw_session_api::{JobId, SpectrogramInfo};
    use sw_api_types::{ActorId, SessionTime};
    use sw_commands::{SettledTasks, Tick};
    use ve_basics::calls::im_promise::{Runtime, Settings, Wake};

    /// A clock that stands at session time 0.
    struct Still;

    impl sw_session_host::Clock for Still {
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

    /// A result whose job failed after it began is said with why; one whose job runs is not (TL-315).
    #[test]
    fn a_result_whose_job_failed_is_named_with_why() {
        let job = |id: u32, state| JobInfoOwned {
            id: JobId(id),
            path: MaxLen::new("session.analyses.start".to_owned()).expect("short"),
            actor: ActorId(0),
            done: ww_si::Permille::new(0),
            phase: MaxLen::new(String::new()).expect("empty"),
            state,
        };
        let error = MaxLen::new("the disk is full".to_owned()).expect("short");
        let jobs = [job(1, JobStateOwned::Failed { error }), job(2, JobStateOwned::Running)];
        let of = |track, id| SpectrogramInfo {
            input: TrackRef { run: RunId { record: [1; 16], nonce: 1 }, track: TrackId(1) },
            lane: ResultLane(0),
            settings: SpectrogramSettings::DEFAULT,
            job: Some(JobId(id)),
            steps: ww_si::Count::new(0),
            span: None,
            output: TrackRef { run: RunId { record: [2; 16], nonce: 2 }, track: TrackId(track) },
        };
        let known = Known { spectrograms: vec![of(5, 1), of(6, 2)], ..Known::default() };
        let failed = failed_results(&known, &jobs);
        assert_eq!(failed, [(TrackId(5), JobId(1), "Its computing failed: the disk is full".to_owned())]);
    }

    /// A choice made on a lane that went meanwhile says that nothing started (TL-278).
    #[test]
    fn a_choice_that_cannot_run_is_never_silent() {
        let actors =
            sw_actors::Actors::new("ada", sw_actors::Settings::default(), sw_session_host::Clock::now(&Still)).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), Arc::new(Still), Arc::new(SettledTasks::new()), [7; 16]);
        let (runtime, _calls) = Runtime::manual(Wake::None, Settings::default());
        let mut analyses = Analyses::new(commands.caller().promises(runtime));
        assert_eq!(analyses.failed(), None);
        analyses.unsaved(&UnsavedChosen::DiscardAsked(RunId { record: [9; 16], nonce: 9 }));
        assert_eq!(analyses.failed(), Some(NOTHING_TO_READ));
        assert_eq!(analyses.failed_lanes(), [], "the band of a lane that went");
    }
}

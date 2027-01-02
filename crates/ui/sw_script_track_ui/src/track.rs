//! A timeline's part in the scripts on it: what it is told, what it asks of the session, and what it draws.

use crate::bench::BenchPanel;
use crate::calls::{Call, Done, SpanCall, TourCall, send};
use crate::card::{Answer, AskCard, For};
use crate::known::{Known, Report};
use crate::lane::ScriptsLane;
use crate::left::{Ask, Shared, lock};
use crate::menu::{self, find};
use crate::needs::Needs;
use crate::on_item::{self, Around, Form, ON_ITEM_ID, OnHeads, Went};
use crate::play::{Asker, Play, Playhead, Resume, time};
use crate::stage::Stage;
use crate::{bench, caption, checks, lane, open, stretch};
use egui::{Rect, Ui};
use eventfull_timeline::lane_view::LaneView;
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions, Timeline};
use eventfull_view::ViewState;
use std::sync::Arc;
use sw_api_types::{EntryRef, TimeRange, TrackRef};
use sw_capture::{Tick, TickSpan};
use sw_commands::Commands;
use sw_panels::{Failed, Started};
use sw_script_api::{EntryRuns, ScriptEntryChangeOwned, ScriptRunId};
use ww_si::Index;

/// The id of the scripts' lane among the timeline's view lanes: a layout names it.
const SCRIPTS_VIEW: &str = "scopewright.scripts";
/// Why nothing is sent.
const NO_SESSION: &str = "No session answers here";
/// Most commands under way at once.
const CALLS_MAX: usize = 4;

/// The scripts of a timeline.
#[derive(Default)]
pub struct ScriptTrack {
    /// Who asked for the play that begins, for the timeline to say as it takes the ask.
    pub asker: Asker,
    shared: Shared,
    known: Known,
    needs: Needs,
    play: Play,
    /// A play that waits for what the scripts do to be read.
    waits: Option<Resume>,
    card: Option<AskCard>,
    /// The form of a script that is to wait for an item, while it is open.
    form: Option<Form>,
    /// The person set a script to start with a recording or for an item of one: the card shows once it is read that they have not agreed.
    asks_soon: bool,
    bench: BenchPanel,
    /// The next play goes on without asking: the person just answered.
    is_answered: bool,
    /// The session's store the lane was given a timeline of.
    laned: Option<u64>,
    calls: Vec<Call>,
    /// The session is told that the person's hand is on the view.
    is_hand_told: bool,
    sent: Option<Started<Done>>,
    output: Started<(ScriptRunId, String)>,
    reports: checks::Reports,
}

impl ScriptTrack {
    /// The entries `rest` of a lane's menu and those that put a script there.
    pub fn on_lanes(&self, rest: Option<LaneActions>) -> LaneActions {
        menu::on_lanes(Arc::clone(&self.shared), rest)
    }

    /// The signs on the heads of the lanes whose items a script waits for.
    #[must_use]
    pub fn on_heads(&self) -> OnHeads {
        OnHeads::new(Arc::clone(&self.shared))
    }

    /// What makes the entries of the menu of a selected span on tracks: those that put a script, run a bench or check.
    pub fn on_span(&self) -> impl Fn(&Commands, Option<TimeRange>, &[TrackRef]) -> Vec<LaneAction> + Send + use<> {
        let shared = Arc::clone(&self.shared);
        move |commands: &Commands, span: Option<TimeRange>, tracks: &[TrackRef]| {
            let missing = Arc::clone(&lock(&shared).missing);
            let mut entries = stretch::offered(commands, span, &missing);
            entries.extend(bench::offered(commands, span, tracks));
            entries.extend(checks::offered(commands, span, tracks));
            entries
        }
    }

    /// The room the caption of a tour takes under the timeline that `ui` is to show, in points; 0 without one.
    pub fn caption_height(ui: &Ui, commands: &Commands) -> f32 {
        commands.caption_shown().map_or(0.0, |shown| caption::height(ui, &shown))
    }

    /// It goes on with another timeline of the same session, which has no lane of scripts yet.
    pub fn timeline_changed(&mut self) {
        self.laned = None;
    }

    /// Before `timeline` draws: takes what the session said since, gives the timeline its lane, and offers a script at the
    /// time `clicked` last on the lanes.
    pub fn before(&mut self, stage: Stage<'_>, timeline: &mut Timeline, clicked: Option<Tick>) {
        let stores = stage.commands.stores();
        let is_new = self.laned != Some(stores);
        if is_new && self.laned.is_some() {
            // what was asked is of another project
            (self.card, self.waits, self.form, self.asks_soon) = (None, None, None, false);
            lock(&self.shared).is_agreed = None;
            self.bench.clear();
            self.needs.clear();
        }
        self.laned = Some(stores);
        if self.known.follow(&stage) || is_new {
            self.renew_lane(timeline, is_new);
        }
        let is_menu = stage.ctx.input(|input| input.pointer.secondary_clicked()) || egui::Popup::is_any_open(stage.ctx);
        self.needs.follow(&stage, is_menu);
        let missing = self.needs.missing();
        let offered = if is_menu {
            menu::offered(stage.commands, clicked, &missing)
        } else {
            Vec::new()
        };
        if stage.ctx.input(|input| input.pointer.secondary_clicked()) {
            lock(&self.shared).recorded = stage.commands.recorded_tracks();
        }
        let report = match self.known.report() {
            Report::Known(report) => Some(Arc::clone(report)),
            Report::Reading | Report::Failed(_) => None,
        };
        let mut left = lock(&self.shared);
        // while it is read again, what was read last stands
        left.is_agreed = report.as_ref().map(|report| report.is_agreed).or(left.is_agreed);
        (left.offered, left.report, left.missing) = (offered, report, missing);
        left.records = stage.commands.records();
        left.no_scripts = stage.commands.no_scripts();
    }

    /// Gives the lane what the session said of the entries, and `timeline` the lane where there are any; one that `is_new` has
    /// none yet.
    fn renew_lane(&self, timeline: &mut Timeline, is_new: bool) {
        let list = self.known.list().filter(|list| !list.entries.is_empty()).cloned();
        let has_lane = list.is_some();
        lock(&self.shared).checks = self.known.checks().cloned();
        lock(&self.shared).waiting = on_item::waiting(self.known.entries());
        let had_lane = std::mem::replace(&mut lock(&self.shared).list, list).is_some();
        if is_new || has_lane != had_lane {
            let lane = has_lane.then(|| Box::new(ScriptsLane::new(Arc::clone(&self.shared))) as Box<dyn LaneView>);
            timeline.set_view(SCRIPTS_VIEW, lane);
        }
    }

    /// Takes the entry a lane's menu `chose` when it puts a script, at the time `clicked` or for an item of the lane; gives back
    /// any other.
    pub fn chosen(&mut self, chose: Option<LaneActionChosen>, clicked: Option<Tick>) -> Option<LaneActionChosen> {
        if let Some(chose) = chose.as_ref().filter(|chose| chose.id == ON_ITEM_ID) {
            let tracks = lock(&self.shared).recorded.clone();
            self.form = Some(Form::new(chose.track.track, clicked.map(time), tracks));
            return None;
        }
        let put = chose.as_ref().and_then(|chose| menu::chosen(&chose.id));
        let Some(put) = put else { return chose };
        if let Some(at) = clicked.map(time) {
            self.calls.push(Call::Put(put, at));
        }
        None
    }

    /// Takes the entry the menu of a selected span `chose` with the span when it is one of [Self::on_span]; gives back any
    /// other.
    pub fn chosen_on_span(&mut self, chose: Option<(String, TickSpan)>) -> Option<(String, TickSpan)> {
        let (id, range) = chose.as_ref()?;
        let span = TimeRange { start: time(range.start()), end: time(range.end()) };
        let asked = stretch::chosen(id, span).or_else(|| bench::chosen(id, span)).or_else(|| checks::chosen(id, span));
        let Some(asked) = asked else { return chose };
        lock(&self.shared).ask = Some(asked);
        None
    }

    /// After the timeline drew `view` and moved its playhead, or moved it undrawn: tells the session how it plays, and holds a
    /// first play until the person saw what the scripts do. `run` is what the timeline shows of the session.
    ///
    /// # Errors
    ///
    /// The view could not move.
    pub fn follow_play(&mut self, stage: Stage<'_>, view: &mut ViewState, run: Option<TickSpan>) -> Result<(), String> {
        let head = Playhead {
            now: stage.commands.now(),
            run,
            records: stage.commands.records(),
        };
        let (is_persons, is_anew) = self.play.start(view, &mut self.asker);
        let mut went_on = Ok(());
        if is_persons {
            self.waits = None;
            let is_answered = std::mem::take(&mut self.is_answered);
            if !is_answered && self.must_ask(stage.commands) {
                self.hold(view);
                stage.ctx.request_repaint();
            }
        }
        if let Some(waits) = self.waits {
            match self.known.report() {
                Report::Reading => {}
                Report::Known(report) if !report.is_agreed => {
                    self.waits = None;
                    self.card = Some(AskCard::new(For::Play(waits)));
                }
                // a failed read holds no play: the session asks again for each script
                Report::Known(_) | Report::Failed(_) => went_on = self.resume(stage.ctx, view, waits),
            }
        }
        self.play.tell((stage.ctx, stage.api), (view, head), is_anew);
        went_on
    }

    /// Whether a play the person starts waits for what the scripts do.
    fn must_ask(&self, commands: &Commands) -> bool {
        let agreed = matches!(self.known.report(), Report::Known(report) if report.is_agreed);
        commands.no_scripts().is_none() && self.known.would_start() && !agreed
    }

    /// Holds the play of `view` that just began.
    fn hold(&mut self, view: &mut ViewState) {
        self.waits = Resume::hold(view);
        self.play.held();
    }

    /// Plays `view` as it was to when it was held.
    fn resume(&mut self, ctx: &egui::Context, view: &mut ViewState, how: Resume) -> Result<(), String> {
        (self.waits, self.card, self.is_answered) = (None, None, true);
        ctx.request_repaint();
        how.go(view)
    }

    /// Does what the person asked in the lane, sends it, and draws the card over `lanes` while it asks.
    ///
    /// # Errors
    ///
    /// The view could not move.
    pub fn after(&mut self, ui: &Ui, stage: Stage<'_>, (view, lanes): (&mut ViewState, Rect)) -> Result<(), String> {
        let asked = lock(&self.shared).ask.take();
        let went = match asked {
            Some(Ask::GoTo(at)) => checks::go_to(view, at),
            Some(asked) => {
                self.do_asked(stage, asked);
                Ok(())
            }
            None => Ok(()),
        };
        self.reports.poll(stage.ctx);
        self.read_output(stage);
        let is_toured = stage.commands.is_toured();
        if is_toured && !self.is_hand_told && caption::hand(ui, lanes) {
            self.calls.push(Call::Tour(TourCall::TakeOver));
            self.is_hand_told = true;
        }
        self.is_hand_told &= is_toured;
        if let Some(caption) = stage.commands.caption_shown()
            && caption::strip(ui, lanes, &caption)
        {
            self.calls.push(Call::Tour(TourCall::Next));
        }
        let answered = self.answers(stage, view);
        self.ask_soon();
        if let Some(answer) = self.card.as_ref().and_then(|card| card.show(ui, lanes, &self.known)) {
            self.answer(answer);
            stage.ctx.request_repaint();
        }
        self.show_form(stage);
        let report = stage.commands.script_bench();
        self.calls.extend(self.bench.show(ui, (stage, lanes), (&self.known, report.as_ref())));
        self.send(stage);
        went.and(answered)
    }

    /// Draws the form of a script that waits for an item while it is open.
    fn show_form(&mut self, stage: Stage<'_>) {
        let Some(form) = &mut self.form else { return };
        let missing = self.needs.missing();
        let around = Around { entries: self.known.entries(), missing: &missing };
        match form.show(stage, &around) {
            Went::On if form.leaves(stage.ctx) => self.form = None,
            Went::On => {}
            Went::Closed => self.form = None,
            Went::Asked(call) => {
                self.calls.push(call);
                stage.ctx.request_repaint();
            }
        }
    }

    // spirit-level: allow(function-complexity) one act per choice, a split would scatter them
    fn do_asked(&mut self, stage: Stage<'_>, asked: Ask) {
        match asked {
            Ask::Open(script) => open::open(stage.ctx, stage.commands.focused(), script),
            Ask::Show => self.card = Some(AskCard::new(For::Look)),
            Ask::Wait(entry) => {
                let tracks = stage.commands.recorded_tracks();
                self.form = find(self.known.entries(), entry).map(|entry| Form::of(entry, tracks));
            }
            Ask::Run(entry) => self.run(stage.ctx, entry),
            Ask::Change(entry, base, change) => self.calls.push(Call::Change(entry, base, change)),
            Ask::Remove(entry) => self.calls.push(Call::Remove(entry)),
            Ask::Switch(on) => self.calls.push(Call::Switch(on)),
            Ask::StopAll => self.calls.push(Call::StopAll),
            Ask::Send(call) => self.do_chosen(call),
            Ask::Report => self.report(stage),
            // [Self::after] moves the view
            Ask::GoTo(_) => {}
        }
        stage.ctx.request_repaint();
    }

    /// Sends `call`, chosen in a menu or on what a piece draws; the panel of the bench asks the person about a bench run first.
    fn do_chosen(&mut self, call: Call) {
        match call {
            Call::Span(SpanCall::Bench(span, late_max)) => self.bench.ask(span, late_max),
            call => self.calls.push(call),
        }
    }

    /// Writes what the checks found to a file, where there are any.
    fn report(&mut self, stage: Stage<'_>) {
        if let Some(checks) = self.known.checks() {
            self.reports.ask(stage, checks);
        }
    }

    /// Shows the card where a script was set to start with a recording or for an item of one, and the person has not agreed to
    /// what it does: none opens over a recording that starts.
    fn ask_soon(&mut self) {
        if !self.asks_soon || self.card.is_some() {
            return;
        }
        match self.known.report() {
            Report::Reading => return,
            Report::Known(report) if !report.is_agreed && !self.known.is_off() => self.card = Some(AskCard::new(For::Look)),
            Report::Known(_) | Report::Failed(_) => {}
        }
        self.asks_soon = false;
    }

    /// Runs `entry` now.
    fn run(&mut self, ctx: &egui::Context, entry: EntryRef) {
        if find(self.known.entries(), entry).is_some_and(|entry| !entry.is_on) {
            // the card lists only those that are on
            sw_panels::notice::raise(ctx, Call::Run(entry).refused(), "It is switched off here. Switch it on, or run it in its tile");
            return;
        }
        self.calls.push(Call::Run(entry));
    }

    /// Does what the person decided on the card.
    fn answer(&mut self, answer: Answer) {
        let call = match answer {
            Answer::Close => {
                self.card = None;
                return;
            }
            Answer::Agree(list) => Call::Agree(list),
            Answer::Without => Call::Switch(false),
        };
        self.calls.push(call);
        if let Some(card) = &mut self.card {
            (card.is_sent, card.is_changed) = (true, false);
        }
    }

    /// Takes what came of the commands sent.
    fn answers(&mut self, stage: Stage<'_>, view: &mut ViewState) -> Result<(), String> {
        let done = self.sent.as_mut().map(Started::poll).unwrap_or_default();
        let mut went_on = Ok(());
        // a command whose promise fails was not answered at all
        for done in done {
            match done {
                Ok(Done { call, result: Ok(made) }) => {
                    if let Some(script) = made {
                        open::open(stage.ctx, stage.commands.focused(), script);
                    }
                    if let Some(how) = self.did(&call) {
                        went_on = self.resume(stage.ctx, view, how);
                    }
                }
                Ok(Done { call, result: Err(why) }) => {
                    self.known.renew();
                    if let (Call::Wait(_), Some(form)) = (&call, &mut self.form) {
                        form.refuse(why.to_string());
                    } else if !(why.is_unseen && self.show_again(&call)) {
                        sw_panels::notice::raise(stage.ctx, call.refused(), why.to_string());
                        self.unsent(&call);
                    }
                }
                Err(why) => self.unanswered(stage.ctx, why.to_string()),
            }
        }
        went_on
    }

    /// Says `why` the session did not answer, and lets the form and the card send again.
    fn unanswered(&mut self, ctx: &egui::Context, why: String) {
        sw_panels::notice::raise(ctx, "The session did not answer", why);
        if let Some(form) = &mut self.form {
            form.refuse("the session did not answer".to_owned());
        }
        if let Some(card) = &mut self.card {
            card.is_sent = false;
        }
    }

    /// `call` was made; the play that waited for it.
    fn did(&mut self, call: &Call) -> Option<Resume> {
        self.known.renew();
        if let Call::Change(_, _, ScriptEntryChangeOwned::When(when)) = call {
            self.asks_soon = when.runs == EntryRuns::WhileRecording;
        }
        if matches!(call, Call::Wait(_)) {
            (self.form, self.asks_soon) = (None, true);
        }
        if !matches!(call, Call::Agree(_) | Call::Switch(false)) {
            return None;
        }
        let card = self.card.take_if(|card| card.is_sent)?;
        match card.why {
            For::Play(how) => Some(how),
            For::Run(entry) => {
                self.calls.push(Call::Run(entry));
                None
            }
            For::Look => None,
        }
    }

    /// The person did not see what the scripts do by now: shows it. False when `call` has no card.
    fn show_again(&mut self, call: &Call) -> bool {
        match (call, &mut self.card) {
            (Call::Run(entry), _) => self.card = Some(AskCard::new(For::Run(*entry))),
            (Call::Span(SpanCall::Bench(span, late_max)), _) => self.bench.ask(*span, *late_max),
            (Call::Agree(_), Some(card)) => (card.is_sent, card.is_changed) = (false, true),
            _ => return false,
        }
        true
    }

    /// `call` was refused: the card takes another answer.
    fn unsent(&mut self, call: &Call) {
        if let (Call::Agree(_) | Call::Switch(_), Some(card)) = (call, &mut self.card) {
            card.is_sent = false;
        }
    }

    /// Sends what waits, in order.
    fn send(&mut self, stage: Stage<'_>) {
        let sent = self.sent.get_or_insert_with(|| Started::with_max(CALLS_MAX));
        for call in std::mem::take(&mut self.calls) {
            let Some(api) = stage.api else {
                sw_panels::notice::raise(stage.ctx, call.refused(), NO_SESSION);
                continue;
            };
            let refused = call.refused();
            let start = sent.start(|| sw_panels::spawn(api, "timeline.scripts", |caller| sw_panels::answered(send(caller, call))));
            if let Err(full) = start {
                sw_panels::notice::raise(stage.ctx, refused, full.to_string());
            }
        }
        if !sent.is_empty() {
            stage.ctx.request_repaint();
        }
    }

    /// Reads the last line of the run whose flag the pointer is on.
    fn read_output(&mut self, stage: Stage<'_>) {
        for read in self.output.poll().into_iter().flatten() {
            lock(&self.shared).output = Some(read);
        }
        let wanted = lock(&self.shared).wants_output();
        let (Some(run), Some(api)) = (wanted.filter(|_| self.output.is_empty()), stage.api) else {
            return;
        };
        let is_read = lock(&self.shared).output.as_ref().is_some_and(|(of, _)| *of == run);
        let runs = self.known.entries().iter().any(|entry| lane::runs(entry, run));
        if is_read && !runs {
            return;
        }
        // full only while one is under way, which was asked
        self.output
            .start(|| sw_panels::spawn(api, "scripts.output", move |caller| last_line(caller, run)))
            .ok();
    }
}

/// The last line `run` printed; empty for none.
async fn last_line(api: sw_api::Caller, run: ScriptRunId) -> Result<(ScriptRunId, String), Failed> {
    let cx = api.cx();
    let printed = api.scripts().status(&cx, run).await?.lines.get();
    let Some(last) = printed.checked_sub(1) else {
        return Ok((run, String::new()));
    };
    let page = api.scripts().output(&cx, run, Index::new(last), 1).await?;
    Ok((run, page.lines.first().map(|line| line.text.to_string()).unwrap_or_default()))
}

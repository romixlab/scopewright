//! A test bench over a span: the entry of a selected span's menu that starts it, the card that says what will be sent, and
//! the strip that says how it goes.

use crate::calls::{Call, SpanCall};
use crate::card;
use crate::flags;
use crate::known::{Known, Report};
use crate::left::Ask;
use crate::needs::{role, roles_there};
use crate::stage::Stage;
use egui::{Align2, Area, DragValue, Id, Key, Order, Rect, RichText, ScrollArea, Ui, vec2};
use eventfull_timeline::widget::LaneAction;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;
use sw_api::Caller;
use sw_api_types::{RunId, TimeRange, TrackRef};
use sw_commands::Commands;
use sw_panels::{Failed, Started};
use sw_script_api::{
    BenchReportOwned, BenchStateOwned, EntriesReportOwned, EntryRuns, EntryWays, ScriptEntryInfoOwned, ScriptEntryStateOwned,
};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_si::{Millis, Nanos};

/// The entry of a selected span's menu, and the button of the card.
pub const RUN_ON_BENCH: &str = "Run on the bench";
/// The button that stops the run.
pub const STOP_BENCH: &str = "Stop";
/// The button that goes to what the run recorded.
pub const SHOW_RECORDING: &str = "Show the recording";
/// The id of the entry.
const BENCH: &str = "script.bench";
/// How late a step may be until the person says otherwise.
const LATE_MAX: Millis<u32> = Millis::new(20);
/// The most a person can allow.
const LATE_MOST: Millis<u32> = Millis::new(10_000);
/// The widest the card and the strip get, in points.
const CARD_PX: f32 = 460.0;
/// The most of the lanes' height the card's list takes; past it the list scrolls.
const LIST_SHARE: f32 = 0.5;
/// Room under the card, in points.
const UNDER_PX: f32 = 12.0;
/// How often the strip, and which devices are there, is looked at.
const LOOK_AGAIN: Duration = Duration::from_millis(200);
/// Why no run starts while something records.
const RECORDS: &str = "A recording goes on, and a bench run makes one of its own. Stop it first";
/// What was measured of the times.
const TIMES: &str = "Nobody promises exact times: a step is mostly a few milliseconds late, and rarely 100 ms or more. The run \
                     fails when one is later than this. For an exact pulse a script calls plug.vbus_pulse, which the device times";

/// The entry that runs the scripts of the selected `span` on the bench.
pub(crate) fn offered(commands: &Commands, span: Option<TimeRange>, _tracks: &[TrackRef]) -> Vec<LaneAction> {
    let off = || {
        let Some(span) = span else {
            return Some("Select a span of the timeline first");
        };
        let has_steps = || commands.script_entries().entries.iter().any(|entry| planned(entry, span).is_some());
        let none = "No script that is on and runs in play starts in this span";
        commands
            .no_scripts()
            .or_else(|| (!has_steps()).then_some(none))
            .or_else(|| held(commands.script_bench().as_ref(), commands.records()))
    };
    vec![LaneAction {
        id: BENCH.to_owned(),
        label: RUN_ON_BENCH.to_owned(),
        hover: "Runs the scripts of the span against the devices, each at its distance from the start, and records. \
                It lists what will be sent first"
            .to_owned(),
        off: off().map(str::to_owned),
        ..LaneAction::default()
    }]
}

/// Why no run can start now: the last `report` says that one goes on, or something `records`.
fn held(report: Option<&BenchReportOwned>, records: bool) -> Option<&'static str> {
    if report.is_some_and(|report| report.state == BenchStateOwned::Running) {
        return Some("A bench run goes on and holds the devices. Wait for its end, or press Stop under the lanes");
    }
    records.then_some(RECORDS)
}

/// What `id` of the menu of the selected `span` chose, if it is of [offered]: the run, for which [BenchPanel] asks first.
pub(crate) fn chosen(id: &str, span: TimeRange) -> Option<Ask> {
    (id == BENCH).then_some(Ask::Send(Call::Span(SpanCall::Bench(span, LATE_MAX))))
}

/// How far from the start of `span` a run starts `entry`; `None` for one it does not start.
fn planned(entry: &ScriptEntryInfoOwned, span: TimeRange) -> Option<Nanos<i64>> {
    let is_played = entry.is_on && entry.when.runs == EntryRuns::InPlay && !matches!(entry.when.ways, EntryWays::Unknown(_));
    let start = flags::start(entry).filter(|start| is_played && span.contains(*start))?;
    Some(Nanos::new(start.raw().saturating_sub(span.start.raw())))
}

/// The card before a run.
struct Card {
    span: TimeRange,
    late_max: Millis<u32>,
    /// What the person just agreed to: the run starts once the session noted it.
    agreed: Option<Arc<EntriesReportOwned>>,
    /// The scripts changed since the person saw what they do.
    is_changed: bool,
    /// The roles whose device is connected; `None` until they are read.
    there: Option<BTreeSet<String>>,
    reads: Started<BTreeSet<String>>,
    /// When, in egui's time, they are read again.
    again_at: f64,
}

/// What the person pressed on the card.
enum Pressed {
    Run,
    Close,
}

/// The bench run of a timeline, as the person asks for it and sees it go.
#[derive(Default)]
pub(crate) struct BenchPanel {
    card: Option<Card>,
    /// The report whose line the person closed.
    closed: Option<BenchReportOwned>,
    shows: Started<()>,
}

impl BenchPanel {
    /// Asks the person about a run over `span`.
    pub(crate) fn ask(&mut self, span: TimeRange, late_max: Millis<u32>) {
        self.card = Some(Card {
            span,
            late_max,
            agreed: None,
            is_changed: false,
            there: None,
            reads: Started::with_max(1),
            again_at: 0.0,
        });
    }

    /// Forgets what was asked: the timeline shows another project.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Draws the card, or how the last run goes as `report` says, over `lanes`. The commands the person asked for.
    pub(crate) fn show(
        &mut self,
        ui: &Ui,
        (stage, lanes): (Stage<'_>, Rect),
        (known, report): (&Known, Option<&BenchReportOwned>),
    ) -> Vec<Call> {
        for done in self.shows.poll() {
            if let Err(why) = done {
                sw_panels::notice::raise(stage.ctx, "The recording was not shown", why.to_string());
            }
        }
        if self.card.is_some() {
            return self.show_card(ui, (stage, lanes), known);
        }
        let Some(report) = report.filter(|report| self.closed.as_ref() != Some(*report)) else {
            return Vec::new();
        };
        over(ui, lanes, "sw-bench-strip", |ui| self.strip(ui, stage, report)).into_iter().collect()
    }

    fn show_card(&mut self, ui: &Ui, (stage, lanes): (Stage<'_>, Rect), known: &Known) -> Vec<Call> {
        let Some(card) = &mut self.card else { return Vec::new() };
        card.read_roles(stage);
        if let Some(call) = card.goes_on(known) {
            self.card = None;
            self.closed = None;
            return vec![call];
        }
        let records = stage.commands.records();
        let pressed = over(ui, lanes, "sw-bench-card", |ui| card.contents(ui, (lanes.height() * LIST_SHARE, records), known));
        stage.ctx.request_repaint_after(LOOK_AGAIN);
        match (pressed, known.report()) {
            (Some(Pressed::Close), _) => {
                self.card = None;
                Vec::new()
            }
            (Some(Pressed::Run), Report::Known(report)) => {
                card.agreed = Some(Arc::clone(report));
                card.is_changed = false;
                stage.ctx.request_repaint();
                // what is agreed to already starts in the next frame
                if report.is_agreed {
                    Vec::new()
                } else {
                    vec![Call::Agree(report.list)]
                }
            }
            _ => Vec::new(),
        }
    }

    /// How the run of `report` goes, or went, in a line with its buttons.
    fn strip(&mut self, ui: &mut Ui, stage: Stage<'_>, report: &BenchReportOwned) -> Option<Call> {
        let mut call = None;
        ui.horizontal_wrapped(|ui| {
            let (word, tone, does) = word(&report.state);
            ui.badge(word, tone, does);
            ui.label(line(report));
            if report.state == BenchStateOwned::Running {
                stage.ctx.request_repaint_after(LOOK_AGAIN);
                let does = "Sends nothing more, stops the scripts, whose on_end runs, and ends the recording";
                if ui.add(ActionButton::new(STOP_BENCH, does)).clicked() {
                    call = Some(Call::Span(SpanCall::StopBench));
                }
                return;
            }
            let off = match (report.run, stage.api) {
                (None, _) => Some("No recording started"),
                (_, None) => Some("No session answers here"),
                _ if !self.shows.is_empty() => Some("It is on its way"),
                _ => None,
            };
            let show = ActionButton::new(SHOW_RECORDING, "Moves the timeline to what this run recorded").disabled_because(off);
            if ui.add(show).clicked()
                && let (Some(run), Some(api)) = (report.run, stage.api)
            {
                let start = || sw_panels::spawn(api, "view.show", move |caller| show_run(caller, run));
                if let Err(full) = self.shows.start(start) {
                    sw_panels::notice::raise(stage.ctx, "The recording was not shown", full.to_string());
                }
            }
            if ui.add(ActionButton::new("Close", "Takes this line away. The recording stays")).clicked() {
                self.closed = Some(report.clone());
            }
        });
        call
    }
}

impl Card {
    /// Reads which devices are connected, now and then.
    fn read_roles(&mut self, stage: Stage<'_>) {
        for read in self.reads.poll().into_iter().flatten() {
            self.there = Some(read);
        }
        let now = stage.ctx.input(|input| input.time);
        if let Some(api) = stage.api.filter(|_| self.reads.is_empty() && now >= self.again_at) {
            self.again_at = now + LOOK_AGAIN.as_secs_f64();
            // full only while one is under way, which was asked
            self.reads.start(|| sw_panels::spawn(api, "devices.presence", roles_there)).ok();
        }
    }

    /// The run, once the session noted what the person agreed to.
    fn goes_on(&mut self, known: &Known) -> Option<Call> {
        let agreed = self.agreed.as_ref()?;
        let Report::Known(report) = known.report() else { return None };
        if report.is_agreed && report.list == agreed.list {
            return Some(Call::Span(SpanCall::Bench(self.span, self.late_max)));
        }
        // it was read again, and the answer is still not noted: the card asks anew
        if !Arc::ptr_eq(report, agreed) {
            self.is_changed = report.list != agreed.list;
            self.agreed = None;
        }
        None
    }

    fn contents(&mut self, ui: &mut Ui, (height, records): (f32, bool), known: &Known) -> Option<Pressed> {
        if self.is_changed {
            ui.badge("changed", Tone::Warn, "What the scripts do is not what the card said before: read it again");
        }
        let steps = steps(known.entries(), self.span);
        let report = match known.report() {
            Report::Known(report) => {
                ui.label(RichText::new(title(steps.len())).strong());
                ScrollArea::vertical().max_height(height).show(ui, |ui| listed(ui, &steps, report));
                Some(report)
            }
            Report::Failed(why) => {
                ui.label(format!("What the scripts do could not be read: {why}"));
                None
            }
            Report::Reading => {
                ui.label("Reading what the scripts do");
                None
            }
        };
        self.late(ui);
        let missing = report.and_then(|report| self.missing(&steps, report));
        let off = if self.agreed.is_some() {
            Some("The answer is on its way".to_owned())
        } else if report.is_none() {
            Some("What the scripts do is not read yet".to_owned())
        } else if steps.is_empty() {
            Some("No script that is on and runs in play starts in this span any more".to_owned())
        } else if records {
            Some(RECORDS.to_owned())
        } else {
            missing.map(|role| format!("{role} is not connected. Connect it first"))
        };
        ui.horizontal(|ui| {
            let does = "Starts a recording and sends these commands to the devices. You agree to what all the scripts listed \
                        here do, also when the timeline plays";
            let run = ui.add(ActionButton::new(RUN_ON_BENCH, does).disabled_because(off));
            // a person may still press Return for something else
            if run.clicked() && !ui.input(|input| input.key_pressed(Key::Enter)) {
                return Some(Pressed::Run);
            }
            let close = ActionButton::new("Close", "Closes the card. Nothing is sent");
            ui.add(close).clicked().then_some(Pressed::Close)
        })
        .inner
    }

    /// The field that says how late a step may be.
    fn late(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("A step may be at most");
            let mut late = self.late_max.get();
            let field = DragValue::new(&mut late).range(1..=LATE_MOST.get()).suffix(" ms");
            Tip::new("How late a step may be").text(TIMES).show(ui.add(field));
            self.late_max = Millis::new(late);
            ui.label("late");
        });
    }

    /// A role the scripts of `steps` drive whose device is not connected.
    fn missing(&self, steps: &[(Nanos<i64>, &ScriptEntryInfoOwned)], report: &EntriesReportOwned) -> Option<String> {
        let there = self.there.as_ref()?;
        let is_step = |call: &&sw_script_api::EntryCallOwned| steps.iter().any(|(_, entry)| entry.script == call.script);
        let paths = report.calls.iter().filter(is_step).filter_map(|call| call.path.as_ref());
        let mut roles = paths.filter_map(|path| role(path.as_str()));
        roles.find(|role| !there.contains(*role)).map(str::to_owned)
    }
}

/// Draws `contents` in a frame at the lower edge of `lanes`.
fn over<T>(ui: &Ui, lanes: Rect, id: &str, contents: impl FnOnce(&mut Ui) -> T) -> T {
    let area = Area::new(Id::unique(id).with(ui.scope_id()))
        .order(Order::Foreground)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(lanes.center_bottom() - vec2(0.0, UNDER_PX))
        .constrain_to(lanes);
    let shown = area.show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_max_width(CARD_PX.min(lanes.width()));
            contents(ui)
        })
    });
    shown.inner.inner
}

/// The entries a run over `span` starts, by time, each with its distance from the start.
fn steps(entries: &[ScriptEntryInfoOwned], span: TimeRange) -> Vec<(Nanos<i64>, &ScriptEntryInfoOwned)> {
    let mut steps: Vec<_> = entries.iter().filter_map(|entry| Some((planned(entry, span)?, entry))).collect();
    steps.sort_by_key(|(at, _)| at.get());
    steps
}

fn title(steps: usize) -> String {
    match steps {
        1 => "The bench run will start one script".to_owned(),
        steps => format!("The bench run will start {steps} scripts"),
    }
}

/// What each of `steps` sends, after its time, and under a fold what else the person agrees to.
fn listed(ui: &mut Ui, steps: &[(Nanos<i64>, &ScriptEntryInfoOwned)], report: &EntriesReportOwned) {
    for (at, entry) in steps {
        ui.push_id(entry.entry, |ui| {
            ui.monospace(format!("{at:#}")).on_hover_text("When it starts, from the start of the span");
            match report.scripts.iter().find(|script| script.script == entry.script) {
                Some(script) => card::one(ui, script, report),
                None => {
                    ui.label(format!("{}: what it does is not in this list", flags::name(entry)));
                }
            }
        });
    }
    ui.weak("A script that calls no device is left out of the run");
    let is_step = |script: &sw_script_api::EntryScriptOwned| steps.iter().any(|(_, entry)| entry.script == script.script);
    let others: Vec<_> = report.scripts.iter().filter(|script| !is_step(script)).collect();
    if !others.is_empty() && !report.is_agreed {
        // spirit-level: allow(ui-more-count) the header of the fold below, which opens to every one of them
        let title = format!("You also agree to {} more on this timeline, outside the span", others.len());
        ui.collapsing(title, |ui| {
            for script in others {
                ui.push_id(script.script.0, |ui| card::one(ui, script, report));
            }
        });
    }
    if report.more {
        ui.badge("not all", Tone::Warn, "The scripts do more than this list holds");
    }
}

/// The state of a run in a word, its tone, and what it means.
fn word(state: &BenchStateOwned) -> (&'static str, Tone, &'static str) {
    match state {
        BenchStateOwned::Running => ("running", Tone::Accent, "The scripts of the span run against the devices, and a recording goes on"),
        BenchStateOwned::Passed => ("passed", Tone::Good, "Each step started in time and ran without an error"),
        BenchStateOwned::Late { .. } => ("failed", Tone::Crit, "A step was later than allowed. Nothing was sent after it"),
        BenchStateOwned::Failed { .. } => ("failed", Tone::Crit, "Nothing was sent after what went wrong"),
        BenchStateOwned::Stopped => ("stopped", Tone::Warn, "It was stopped before its end"),
        BenchStateOwned::Unknown(_) => ("unknown", Tone::Off, "This version of the app cannot name how it went"),
    }
}

/// How the run of `report` goes, or went, in a sentence.
fn line(report: &BenchReportOwned) -> String {
    let steps = report.steps.as_slice();
    let sent = steps.iter().filter(|step| step.late.is_some()).count();
    let at = |n: usize| steps.get(n).map_or_else(String::new, |step| format!("step {}, {}", n + 1, step.name.as_str()));
    match &report.state {
        BenchStateOwned::Running => match sent.checked_sub(1) {
            None => format!("It begins, {} to go", counted(steps.len())),
            Some(now) => format!("Now {}, {} left", at(now), steps.len().saturating_sub(sent)),
        },
        BenchStateOwned::Late { entry } => {
            let step = steps.iter().position(|step| step.entry == *entry).map_or_else(|| "a step".to_owned(), at);
            format!("At {step}: later than {} ms{}", report.late_max.get(), latest(report))
        }
        BenchStateOwned::Failed { why } => {
            let is_wrong = |state: &ScriptEntryStateOwned| {
                matches!(state, ScriptEntryStateOwned::Failed { .. } | ScriptEntryStateOwned::Refused { .. })
            };
            // what did not come from a step met the one sent last
            let step = steps.iter().position(|step| is_wrong(&step.state)).or_else(|| sent.checked_sub(1));
            let step = step.map_or_else(|| "Before the first step".to_owned(), |n| format!("At {}", at(n)));
            format!("{step}: {}", why.as_str())
        }
        _ => format!("{}{}", counted(sent), latest(report)),
    }
}

/// How late the latest step of `report` was, after a comma; empty where none was sent.
fn latest(report: &BenchReportOwned) -> String {
    let latest = report.steps.iter().filter_map(|step| step.late).map(Nanos::get).max();
    latest.map_or_else(String::new, |late| {
        // tenths of a millisecond: finer than that nothing was measured
        let tenths = late.max(0).saturating_add(50_000) / 100_000;
        format!(", the latest {}.{} ms late", tenths / 10, tenths % 10)
    })
}

fn counted(steps: usize) -> String {
    if steps == 1 {
        "1 step".to_owned()
    } else {
        format!("{steps} steps")
    }
}

/// Shows the span of the recording `run`.
async fn show_run(api: Caller, run: RunId) -> Result<(), Failed> {
    let cx = api.cx();
    let tapes = api.session().tapes().list(&cx).await?;
    let found = tapes.iter().flat_map(|tape| tape.runs.iter()).find(|info| info.run == run);
    let info = found.ok_or_else(|| Failed::from("the recording is gone from the project".to_owned()))?;
    let end = info.end.ok_or_else(|| Failed::from("the recording is still written".to_owned()))?;
    api.view().show(&cx, TimeRange { start: info.start, end }, None).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{RECORDS, chosen, held, line, word};
    use crate::calls::{Call, SpanCall};
    use crate::left::Ask;
    use sw_api_types::eventfull_core::{ProjectId, ProjectRef};
    use sw_api_types::{EntryRef, SessionTime, TimeRange};
    use sw_script_api::{BenchReportOwned, BenchStateOwned, BenchStepOwned, ScriptEntryStateOwned};
    use ww_api::prelude::MaxLen;
    use ww_si::{Millis, Nanos};

    fn span() -> TimeRange {
        TimeRange {
            start: SessionTime::new(Nanos::new(0)),
            end: SessionTime::new(Nanos::new(1_000_000_000)),
        }
    }

    fn entry(ordinal: u32) -> EntryRef {
        EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal: ordinal.into() })
    }

    /// A report of steps `a`, `b`, ... that were so late, `None` for one not sent.
    fn report(state: BenchStateOwned, late: &[Option<i64>]) -> BenchReportOwned {
        let step = |(name, (n, late)): (char, (u32, &Option<i64>))| BenchStepOwned {
            entry: entry(n),
            name: MaxLen::new(name.to_string()).expect("short"),
            planned: Nanos::new(0),
            late: late.map(Nanos::new),
            state: ScriptEntryStateOwned::Idle,
        };
        BenchReportOwned {
            span: span(),
            late_max: Millis::new(20),
            state,
            run: None,
            steps: MaxLen::new(('a'..).zip((0..).zip(late)).map(step).collect()).expect("few"),
        }
    }

    #[test]
    fn the_menu_asks_for_a_run_over_its_span() {
        let asked = Ask::Send(Call::Span(SpanCall::Bench(span(), Millis::new(20))));
        assert_eq!(chosen("script.bench", span()), Some(asked));
        assert_eq!(chosen("script.new", span()), None);
    }

    #[test]
    fn a_run_holds_the_bench_until_it_ends() {
        let running = report(BenchStateOwned::Running, &[None]);
        let why = held(Some(&running), true).expect("one goes on");
        assert!(why.contains("bench run goes on"), "its own recording is not what is in the way: {why}");
        let passed = report(BenchStateOwned::Passed, &[Some(0)]);
        assert_eq!(held(Some(&passed), false), None);
        assert_eq!(held(None, true), Some(RECORDS));
    }

    #[test]
    fn a_run_says_where_it_is_and_how_it_went() {
        let running = report(BenchStateOwned::Running, &[Some(0), Some(100_000), None]);
        assert_eq!(line(&running), "Now step 2, b, 1 left");
        let begins = report(BenchStateOwned::Running, &[None, None]);
        assert_eq!(line(&begins), "It begins, 2 steps to go");
        let passed = report(BenchStateOwned::Passed, &[Some(900_000), Some(3_120_000)]);
        assert_eq!((word(&passed.state).0, line(&passed).as_str()), ("passed", "2 steps, the latest 3.1 ms late"));
    }

    #[test]
    fn a_failed_run_names_its_step() {
        let late = report(BenchStateOwned::Late { entry: entry(1) }, &[Some(0), Some(21_000_000), None]);
        assert_eq!(
            (word(&late.state).0, line(&late).as_str()),
            ("failed", "At step 2, b: later than 20 ms, the latest 21.0 ms late")
        );
        let why = MaxLen::new("pw0 is not connected any more".to_owned()).expect("short");
        let lost = report(BenchStateOwned::Failed { why: why.clone() }, &[Some(0), None]);
        assert_eq!(line(&lost), "At step 1, a: pw0 is not connected any more");
        let none = report(BenchStateOwned::Failed { why }, &[None]);
        assert_eq!(line(&none), "Before the first step: pw0 is not connected any more");
    }
}

//! What a run says: its state in words, how far it is, the lines it printed, and what it left on.

use crate::view::{Back, LINES_MAX, ScriptAsk, ScriptView};
use egui::{Label, ProgressBar, RichText, ScrollArea, Ui, WidgetInfo, WidgetType};
use sw_script_api::{LeftOnOwned, OutputLineOwned, RunProgress, ScriptRunOn, ScriptRunOwned, ScriptRunStateOwned};
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_si::prefix::{Deci, Giga, Kilo, Mega, Milli, Nano, One};
use ww_si::units::{Minute, Second, Step};
use ww_si::{Count, Minutes, Nanos, Rounding};

/// The button that copies the lines.
pub(crate) const COPY: &str = "Copy the output";

/// The state of `run` in words, and its colour.
pub(crate) fn state(run: &ScriptRunOwned) -> (Tone, String) {
    let took = || {
        let long = run.ended.and_then(|ended| ended.checked_diff(run.started));
        long.and_then(|long| long.to::<Nano, u64>()).unwrap_or(Nanos::new(0))
    };
    match &run.state {
        ScriptRunStateOwned::Computing => (Tone::Accent, format!("still computing, {}", steps(run.steps))),
        ScriptRunStateOwned::Calling { path } => (Tone::Accent, format!("waits for `{}`", sw_panels::shown(path))),
        ScriptRunStateOwned::Waiting => (Tone::Accent, "waits for the time or the item it asked for".to_owned()),
        ScriptRunStateOwned::Paused => (Tone::Warn, "paused, the device keeps its state".to_owned()),
        ScriptRunStateOwned::Ending => (Tone::Accent, "ending: does what it set for its end".to_owned()),
        ScriptRunStateOwned::Done => (Tone::Good, format!("done after {}", seconds(took()))),
        ScriptRunStateOwned::Stopped => (Tone::Off, format!("stopped after {}", seconds(took()))),
        ScriptRunStateOwned::Failed { .. } => (Tone::Crit, format!("failed after {}", seconds(took()))),
        // what a newer app tells and this build has no words for
        _ => (Tone::Neutral, "in a state this version does not know".to_owned()),
    }
}

/// `made` steps in words: "840 steps", "12 million steps".
fn steps(made: Count<Step, u64>) -> String {
    match made.get() {
        1 => "1 step".to_owned(),
        few @ 0..1_000 => format!("{few} steps"),
        1_000..1_000_000 => format!("{} thousand steps", made.to_saturating::<Kilo, u64>(Rounding::Truncate).get()),
        1_000_000..1_000_000_000 => format!("{} million steps", made.to_saturating::<Mega, u64>(Rounding::Truncate).get()),
        _ => format!("{} billion steps", made.to_saturating::<Giga, u64>(Rounding::Truncate).get()),
    }
}

/// `took` as a person reads a length of time: "3.2 s", "4 min 5 s".
fn seconds(took: Nanos<u64>) -> String {
    let minutes = took.convert_rounded::<Minute, One, u64>(Rounding::Truncate);
    let Some(minutes) = minutes.filter(|minutes| *minutes >= Minutes::new(1)) else {
        // cut to a tenth first: "59.9 s" never reads as 60
        return format!("{:#.1}", took.to_saturating::<Deci, u64>(Rounding::Truncate));
    };
    let whole = minutes.convert::<Second, Nano, u64>().unwrap_or(took);
    let rest = took.saturating_sub(whole).to_saturating::<One, u64>(Rounding::Truncate);
    format!("{minutes} {rest}")
}

/// When a line was printed, from the session's zero: "12.345 s".
fn time_of(line: &OutputLineOwned) -> String {
    format!("{:#.3}", line.at.get().to_saturating::<Milli, i64>(Rounding::Truncate))
}

/// `count` with its thousands apart: "25,310".
fn grouped(count: usize) -> String {
    let digits = count.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// How many lines there are, and how many of them the tile shows.
fn counted(kept: usize, printed: usize) -> String {
    if printed > kept {
        format!("newest {} of {} lines", grouped(kept), grouped(printed))
    } else if printed == 1 {
        "1 line".to_owned()
    } else {
        format!("{} lines", grouped(printed))
    }
}

/// Draws the output of the run of `view`. Returns what the person asks.
pub(crate) fn ui(ui: &mut Ui, view: &ScriptView) -> Option<ScriptAsk> {
    let Some(run) = view.run() else {
        ui.muted_label("What the script prints appears here once it runs.");
        return None;
    };
    if let Some(progress) = &run.progress {
        bar(ui, progress);
    }
    let ask = if run.ended.is_some() { left_on(ui, view, run) } else { None };
    head(ui, view, run);
    lines(ui, view);
    ask
}

/// How far the script says it is.
fn bar(ui: &mut Ui, progress: &RunProgress) {
    let (done, of) = (progress.done.get(), progress.of.get());
    // a script may say any two numbers
    let part = if of == 0 { 0.0 } else { (done as f64 / of as f64).clamp(0.0, 1.0) };
    let says = format!("{done} of {of}");
    let bar = ui.add(ProgressBar::new(part as f32).text(says.as_str()));
    bar.widget_info(|| WidgetInfo::labeled(WidgetType::ProgressIndicator, true, format!("Progress: {says}")));
    Tip::new("Progress")
        .value(says.as_str())
        .text("How far the script says it is, by `progress(done, of)`")
        .show(bar);
}

/// The line over the output: how much there is, and Copy.
fn head(ui: &mut Ui, view: &ScriptView, run: &ScriptRunOwned) {
    let kept = view.lines().len();
    let printed = usize::try_from(run.lines.get()).unwrap_or(usize::MAX).max(kept);
    ui.horizontal(|ui| {
        let count = ui.muted_label(counted(kept, printed));
        let help = format!("The tile keeps the newest {} lines of a run.", grouped(LINES_MAX));
        Tip::new("Output").text(help).show(count);
        let why = (kept == 0).then_some("the script printed nothing");
        let copy = ActionButton::new(COPY, "Copies all lines the tile keeps, without their times").disabled_because(why);
        if ui.add(copy).clicked() {
            let text: Vec<&str> = view.lines().map(|line| line.text.as_str()).collect();
            ui.ctx().copy_text(text.join("\n"));
        }
    });
}

/// The lines, the newest in view until the person scrolls up. They are plain text: a link in them opens nothing.
fn lines(ui: &mut Ui, view: &ScriptView) {
    let tokens = Tokens::of_ui(ui);
    let font = tokens.type_scale.monospace.font_id();
    let row = ui.fonts_mut(|fonts| fonts.row_height(&font));
    let area = ScrollArea::both().id_salt("script output").auto_shrink([false; 2]).stick_to_bottom(true);
    area.show_rows(ui, row, view.lines().len(), |ui, range| {
        for line in view.lines().skip(range.start).take(range.len()) {
            ui.horizontal(|ui| {
                let time = RichText::new(time_of(line)).font(font.clone()).color(tokens.colors.text_muted);
                let time = ui.add(Label::new(time).extend());
                Tip::new("Printed at").text("The time on the session's clock, as on the timeline").show(time);
                let text = sw_panels::shown(&line.text.replace('\t', "    "));
                ui.add(Label::new(RichText::new(text).font(font.clone())).extend());
            });
        }
    });
}

/// What the run left on, each with the button that takes it back.
fn left_on(ui: &mut Ui, view: &ScriptView, run: &ScriptRunOwned) -> Option<ScriptAsk> {
    if run.left_on.is_empty() {
        return None;
    }
    ui.label(RichText::new("Still on after the script").strong());
    if !matches!(run.on, ScriptRunOn::Session) {
        // a path here names a device of the demo; the person's own may have the same one
        ui.muted_label("It ran on the demo dongle, which is gone: nothing is left to switch off.");
        run.left_on.iter().for_each(|left| path(ui, left));
        return None;
    }
    let mut back = None;
    for left in run.left_on.iter() {
        ui.horizontal(|ui| back = take_back(ui, view, left).or(back.take()));
    }
    back.map(ScriptAsk::TakeBack)
}

/// The button that takes `left` back, and what it is. Returns what to do once it is pressed.
fn take_back(ui: &mut Ui, view: &ScriptView, left: &LeftOnOwned) -> Option<Back> {
    let back = Back::of(left);
    let is_done = back.as_ref().is_some_and(|back| view.is_taken_back(back));
    let (name, done, help) = match &back {
        Some(Back::Write { before, .. }) => {
            let help = format!("Writes its value from before the run: {}", sw_panels::shown(before));
            ("Put back", "put back since", help)
        }
        Some(Back::Call { path }) => ("Switch off", "switched off since", format!("Calls `{path}`")),
        None => ("Switch off", "", "Switches it off".to_owned()),
    };
    let why = match &back {
        None => Some("no command beside it switches it off, and its value from before the run is not known"),
        Some(_) => is_done.then_some("it was done already"),
    };
    let button = ui.add(ActionButton::new(name, help).disabled_because(why));
    button.widget_info(|| WidgetInfo::labeled(WidgetType::Button, why.is_none(), format!("{name} {}", left.path.as_str())));
    path(ui, left);
    if is_done {
        ui.muted_label(done);
    }
    back.filter(|_| button.clicked())
}

/// The path of what was left on.
fn path(ui: &mut Ui, left: &LeftOnOwned) {
    let path = left.path.as_str();
    let label = ui.label(RichText::new(path).monospace());
    Tip::new(path)
        .text("The script switched it on or wrote it, and did not take it back before it ended")
        .show(label);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Id, vec2};
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    use serde::{Deserialize, Serialize};
    use std::sync::{Arc, Mutex};
    use sw_api_types::{ActorId, SessionTime};
    use sw_panel_testkit::{Bench, shows, snapshot_options};
    use sw_script_api::{ScriptId, ScriptInfoOwned, ScriptRevision, ScriptRunEventOwned, ScriptRunId, ScriptTextOwned, ScriptUse};
    use ve_widget::Widget;
    use ww_api::prelude::MaxLen;
    use ww_si::Index;

    type Asked = Arc<Mutex<Option<ScriptAsk>>>;

    /// The output alone, over a run given by the test.
    #[derive(Default, Serialize, Deserialize)]
    struct OutputTile {
        #[serde(skip)]
        view: Option<ScriptView>,
        #[serde(skip)]
        asked: Asked,
    }

    #[typetag::serde(name = "sw_script_ui::OutputTile")]
    impl Widget for OutputTile {
        fn init(&mut self, _cx: &ve_widget::context::Context) {}

        fn base_title(&self) -> &'static str {
            "Output"
        }

        fn ui(&mut self, ui: &mut Ui, _cx: &ve_widget::context::Context, _id: Id) {
            let view = self.view.as_ref().expect("the test gave one");
            if let Some(ask) = super::ui(ui, view) {
                *self.asked.lock().expect("no test panicked") = Some(ask);
            }
        }
    }

    fn text<const N: usize>(text: &str) -> MaxLen<String, N> {
        MaxLen::new(text.to_owned()).expect("short")
    }

    /// A run that ended after 3.2 s and left two commands on, one of them with no command that switches it off.
    fn left_on() -> ScriptView {
        let info = ScriptInfoOwned {
            script: ScriptId(1),
            name: text("sweep"),
            used_as: ScriptUse::Program,
            revision: ScriptRevision(1),
            changed_by: None,
            waits: false,
        };
        let mut view = ScriptView::new(ScriptTextOwned { info, text: text("") });
        let left = vec![
            LeftOnOwned {
                path: text("devices.pw0.load.enable"),
                off: Some(text("devices.pw0.load.disable")),
                before: None,
            },
            LeftOnOwned { path: text("devices.pw0.lamp.light"), off: None, before: None },
        ];
        view.follow(ScriptRunEventOwned::Info(ScriptRunOwned {
            run: ScriptRunId(1),
            script: ScriptId(1),
            revision: ScriptRevision(1),
            used_as: ScriptUse::Program,
            actor: ActorId(2),
            started_by: ActorId(1),
            started: SessionTime::new(Nanos::new(1_000_000_000)),
            ended: Some(SessionTime::new(Nanos::new(4_200_000_000))),
            state: ScriptRunStateOwned::Done,
            at: None,
            progress: Some(RunProgress { done: Count::new(3), of: Count::new(10) }),
            steps: Count::new(840),
            lines: Count::new(0),
            left_on: MaxLen::new(left).expect("two"),
            on: ScriptRunOn::Session,
        }));
        view
    }

    #[test]
    fn what_is_left_on_is_listed_with_its_switch() {
        let bench = Bench::start();
        let asked = Asked::default();
        let tile = OutputTile { view: Some(left_on()), asked: asked.clone() };
        let mut h = bench.show(Box::new(tile), vec2(520.0, 260.0));
        assert!(shows(&h, "Still on after the script") && shows(&h, "Progress: 3 of 10"));
        let lamp = h.get_by_label("Switch off devices.pw0.lamp.light");
        assert!(lamp.accesskit_node().is_disabled(), "no command switches it off");
        h.snapshot_options("still_on", &snapshot_options());
        h.get_by_label("Switch off devices.pw0.load.enable").click();
        h.run_steps(2);
        let asked = asked.lock().expect("no test panicked").take();
        assert_eq!(asked, Some(ScriptAsk::TakeBack(disable())));
    }

    /// What switches the load of [left_on] off.
    fn disable() -> Back {
        Back::Call { path: "devices.pw0.load.disable".to_owned() }
    }

    #[test]
    fn a_property_gets_its_value_from_before_back() {
        let mut view = left_on();
        let mut run = view.run().cloned().expect("a run");
        let mode = LeftOnOwned {
            path: text("devices.pw0.plug.vbus_mode"),
            off: None,
            before: Some(text("\"ForceOff\"")),
        };
        run.left_on = MaxLen::new(vec![mode]).expect("one");
        view.follow(ScriptRunEventOwned::Info(run));
        let (bench, asked) = (Bench::start(), Asked::default());
        let tile = OutputTile { view: Some(view), asked: asked.clone() };
        let mut h = bench.show(Box::new(tile), vec2(520.0, 260.0));
        h.get_by_label("Put back devices.pw0.plug.vbus_mode").click();
        h.run_steps(2);
        let back = Back::Write {
            path: "devices.pw0.plug.vbus_mode".to_owned(),
            before: "\"ForceOff\"".to_owned(),
        };
        assert_eq!(asked.lock().expect("no test panicked").take(), Some(ScriptAsk::TakeBack(back)));
    }

    #[test]
    fn what_a_run_on_the_demo_left_on_has_no_switch() {
        let mut view = left_on();
        let mut run = view.run().cloned().expect("a run");
        run.on = ScriptRunOn::Demo;
        view.follow(ScriptRunEventOwned::Info(run));
        let bench = Bench::start();
        let h = bench.show(Box::new(OutputTile { view: Some(view), asked: Asked::default() }), vec2(520.0, 260.0));
        assert!(shows(&h, "devices.pw0.load.enable") && shows(&h, "the demo dongle, which is gone"));
        assert!(!shows(&h, "Switch off"), "it would switch the person's own device");
    }

    #[test]
    fn the_lines_told_before_the_first_state_of_a_run_are_kept() {
        let mut view = left_on();
        let mut run = view.run().cloned().expect("a run");
        view.restart();
        let at = SessionTime::new(Nanos::new(2_000_000_000));
        view.follow(ScriptRunEventOwned::Printed(OutputLineOwned { line: Index::new(0), at, text: text("hello") }));
        view.follow(ScriptRunEventOwned::Info(run.clone()));
        assert_eq!(view.lines().len(), 1);
        run.run = ScriptRunId(2);
        view.follow(ScriptRunEventOwned::Info(run));
        assert_eq!(view.lines().len(), 0, "the lines of the run before");
    }

    /// The run of [left_on] while it goes on, after `steps` steps.
    fn going(state: ScriptRunStateOwned, steps: u64) -> ScriptRunOwned {
        let mut run = left_on().run().cloned().expect("a run");
        (run.ended, run.state, run.steps) = (None, state, Count::new(steps));
        run
    }

    fn line(number: u32) -> OutputLineOwned {
        let at = SessionTime::new(Nanos::new(2_000_000_000));
        OutputLineOwned { line: Index::new(number), at, text: text("hello") }
    }

    fn numbers(view: &ScriptView) -> Vec<u32> {
        view.lines().map(|line| line.line.get()).collect()
    }

    #[test]
    fn missed_lines_are_put_in_their_places() {
        let mut view = left_on();
        let run = view.run().cloned().expect("a run");
        view.restart();
        assert_eq!(view.missing_from(), Index::new(0));
        for number in [0, 1, 5] {
            view.follow(ScriptRunEventOwned::Printed(line(number)));
        }
        assert_eq!(view.missing_from(), Index::new(2));
        view.caught_up(run, [2, 3, 4, 5].map(line).into());
        assert_eq!((numbers(&view), view.missing_from()), (vec![0, 1, 2, 3, 4, 5], Index::new(6)));
        // a run followed anew tells its lines from the start
        view.follow(ScriptRunEventOwned::Printed(line(3)));
        assert_eq!(view.lines().len(), 6);
    }

    #[test]
    fn a_run_that_ended_does_not_go_on_by_an_older_answer() {
        let mut view = left_on();
        view.caught_up(going(ScriptRunStateOwned::Computing, 12), Vec::new());
        assert!(view.running().is_none());
    }

    #[test]
    fn a_hold_ends_when_the_run_moves_on() {
        let calling = || ScriptRunStateOwned::Calling { path: text("session.sources.list") };
        let held = || {
            let mut view = left_on();
            view.restart();
            view.follow(ScriptRunEventOwned::Info(going(calling(), 7)));
            view.held(ScriptRunId(1), true);
            view.follow(ScriptRunEventOwned::Info(going(calling(), 7)));
            assert!(view.is_held(), "the same call goes on");
            view
        };
        // each of these is told after somebody else let it go on
        for (state, steps) in [(ScriptRunStateOwned::Waiting, 8), (calling(), 8)] {
            let mut view = held();
            view.follow(ScriptRunEventOwned::Info(going(state.clone(), steps)));
            assert!(!view.is_held(), "{state:?}");
        }
    }

    #[test]
    fn what_was_taken_back_is_not_offered_again() {
        let mut view = left_on();
        view.took_back(disable());
        assert!(view.is_taken_back(&disable()));
        let other = Back::Call { path: "devices.pw0.other.off".to_owned() };
        view.took_back(other.clone());
        assert!(!view.is_taken_back(&other), "the run did not list it");
    }

    #[test]
    fn the_time_a_run_took_is_told() {
        let run = left_on().run().cloned().expect("a run");
        assert_eq!(state(&run), (Tone::Good, "done after 3.2 s".to_owned()));
    }

    #[test]
    fn steps_are_told_in_words() {
        let said = [0, 1, 999, 1_000, 12_345_678, 3_000_000_000].map(|made| steps(Count::new(made)));
        assert_eq!(
            said,
            [
                "0 steps",
                "1 step",
                "999 steps",
                "1 thousand steps",
                "12 million steps",
                "3 billion steps"
            ]
        );
    }

    #[test]
    fn a_length_of_time_has_a_tenth_below_a_minute() {
        let said = [3_250_000_000, 0, 59_990_000_000, 245_000_000_000].map(|took| seconds(Nanos::new(took)));
        assert_eq!(said, ["3.2 s", "0.0 s", "59.9 s", "4 min 5 s"]);
    }

    #[test]
    fn a_line_tells_its_time_to_the_millisecond() {
        let told = [12_345_678_901, 5_000_000, -1_500_000_000].map(|at| {
            let at = SessionTime::new(Nanos::new(at));
            time_of(&OutputLineOwned { at, ..line(0) })
        });
        assert_eq!(told, ["12.345 s", "0.005 s", "-1.500 s"]);
    }

    #[test]
    fn lines_left_out_are_named() {
        assert_eq!(counted(10_000, 25_310), "newest 10,000 of 25,310 lines");
        assert_eq!(counted(1, 1), "1 line");
        assert_eq!(counted(0, 0), "0 lines");
    }
}

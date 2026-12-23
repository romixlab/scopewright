//! What a run says: its state in words, how far it is, the lines it printed, and what it left on.

use crate::view::{LINES_MAX, ScriptAsk, ScriptView};
use egui::{Label, ProgressBar, RichText, ScrollArea, Ui, WidgetInfo, WidgetType};
use sw_script_api::{OutputLineOwned, RunProgressOwned, ScriptRunOwned, ScriptRunStateOwned};
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};

/// The button that copies the lines.
pub(crate) const COPY: &str = "Copy the output";

/// Nanoseconds in a second.
const SECOND: u64 = 1_000_000_000;

/// The state of `run` in words, and its colour.
pub(crate) fn state(run: &ScriptRunOwned) -> (Tone, String) {
    let took = || run.ended.map_or(0, |ended| ended.raw().saturating_sub(run.started.raw()).max(0).unsigned_abs());
    match &run.state {
        ScriptRunStateOwned::Computing => (Tone::Accent, format!("still computing, {}", steps(run.steps.get()))),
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

/// `count` steps in words: "840 steps", "12 million steps".
fn steps(count: u64) -> String {
    match count {
        1 => "1 step".to_owned(),
        0..1_000 => format!("{count} steps"),
        1_000..1_000_000 => format!("{} thousand steps", count / 1_000),
        1_000_000..1_000_000_000 => format!("{} million steps", count / 1_000_000),
        _ => format!("{} billion steps", count / 1_000_000_000),
    }
}

/// `nanos` as a person reads a length of time: "3.2 s", "4 min 5 s".
fn seconds(nanos: u64) -> String {
    let whole = nanos / SECOND;
    if whole < 60 {
        format!("{whole}.{} s", nanos % SECOND / (SECOND / 10))
    } else {
        format!("{} min {} s", whole / 60, whole % 60)
    }
}

/// When a line was printed, from the session's zero: "12.345 s".
fn time_of(line: &OutputLineOwned) -> String {
    let nanos = line.at.raw();
    let sign = if nanos < 0 { "-" } else { "" };
    let millis = nanos.unsigned_abs() / (SECOND / 1_000);
    format!("{sign}{}.{:03} s", millis / 1_000, millis % 1_000)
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

/// How many lines there are, and where those are that the tile does not show.
fn counted(kept: usize, printed: usize) -> String {
    if printed > kept {
        format!("newest {} of {} lines, the rest is in a file", grouped(kept), grouped(printed))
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
fn bar(ui: &mut Ui, progress: &RunProgressOwned) {
    let (done, of) = (progress.done.get(), progress.of.get());
    // a script may say any two numbers
    let part = if of == 0 { 0.0 } else { (done as f64 / of as f64).clamp(0.0, 1.0) };
    let says = format!("{done} of {of}");
    let bar = ui.add(ProgressBar::new(part as f32).text(says.as_str()));
    bar.widget_info(|| WidgetInfo::labeled(WidgetType::ProgressIndicator, true, format!("Progress: {says}")));
    Tip::new("Progress").value(says.as_str()).text("How far the script says it is, by `progress(done, of)`").show(bar);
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
        for line in range.filter_map(|index| view.line(index)) {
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

/// What the run left on, each with the button that switches it off.
fn left_on(ui: &mut Ui, view: &ScriptView, run: &ScriptRunOwned) -> Option<ScriptAsk> {
    if run.left_on.is_empty() {
        return None;
    }
    let mut ask = None;
    ui.label(RichText::new("Still on after the script").strong());
    for left in run.left_on.iter() {
        let path = left.path.as_str();
        let off = left.off.as_ref().map(|off| off.as_str());
        let is_off = off.is_some_and(|off| view.is_switched_off(off));
        ui.horizontal(|ui| {
            let why = match off {
                None => Some("no command beside it switches it off"),
                Some(_) if is_off => Some("it was switched off"),
                Some(_) => None,
            };
            let help = off.map_or_else(|| "Switches it off".to_owned(), |off| format!("Calls `{off}`"));
            let button = ui.add(ActionButton::new("Switch off", help).disabled_because(why));
            button.widget_info(|| WidgetInfo::labeled(WidgetType::Button, why.is_none(), format!("Switch off {path}")));
            if button.clicked() {
                ask = off.map(|off| ScriptAsk::SwitchOff { off: off.to_owned() });
            }
            let label = ui.label(RichText::new(path).monospace());
            Tip::new(path).text("The script called it and did not take it back before it ended").show(label);
            if is_off {
                ui.muted_label("switched off since");
            }
        });
    }
    ask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_told_in_words() {
        let said = [0, 1, 999, 1_000, 12_345_678, 3_000_000_000].map(steps);
        assert_eq!(said, ["0 steps", "1 step", "999 steps", "1 thousand steps", "12 million steps", "3 billion steps"]);
    }

    #[test]
    fn a_length_of_time_has_a_tenth_below_a_minute() {
        assert_eq!([3_250_000_000, 0, 245_000_000_000].map(seconds), ["3.2 s", "0.0 s", "4 min 5 s"]);
    }

    #[test]
    fn lines_left_out_are_named() {
        assert_eq!(counted(10_000, 25_310), "newest 10,000 of 25,310 lines, the rest is in a file");
        assert_eq!(counted(1, 1), "1 line");
        assert_eq!(counted(0, 0), "0 lines");
    }
}

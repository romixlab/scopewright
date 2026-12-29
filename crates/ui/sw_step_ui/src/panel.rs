//! The controls of a step beside its plot.

use super::drawn::Setting;
use super::found::{self, Units};
use super::layers::Layers;
use super::run::{About, Question, Runner};
use super::{State, StepView, StepWish, Work};
use egui::{Button, Label, ProgressBar, ScrollArea, Ui, WidgetInfo, WidgetType, vec2};
use sw_data_ui::{Drawn, PlotView};
use sw_module_form::Refused;
use sw_recipe_ui::{TableMenu, listed, said};
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// The height of the bar of a run, in points.
const BAR: f32 = 6.0;
/// What a result in view is while a newer one is not there.
const OLDER: &str = "The result in view is older: it was made before the last change.";

impl StepView {
    /// The controls. What the person asks of the caller.
    pub(super) fn panel(&mut self, ui: &mut Ui, work: &mut Work, menu: Option<&mut TableMenu>) -> Option<StepWish> {
        let wanted = self.question();
        let mut wish = self.head(ui, &wanted, &work.runner);
        let area = ScrollArea::vertical().id_salt("step-controls").auto_shrink([false; 2]);
        area.show(ui, |ui| {
            let about = ui.muted_label(said(&self.subject.info.about));
            Tip::new("The step").text("What the module says of it, and when it misleads.").show(about);
            self.status(ui, &wanted, &work.runner);
            if let Some(shown) = &self.shown {
                found::notes(ui, &shown.done);
            }
            ui.separator();
            if let Some(added) = self.inputs(ui, menu) {
                wish = Some(added);
            }
            self.settings_ui(ui);
            self.drawn_ui(ui, &mut work.plot);
            layers(ui, &self.layers, &mut work.plot);
            if let Some(shown) = &self.shown {
                ui.separator();
                let units = Units { tables: &shown.subject.tables, given: &shown.question.given };
                found::findings(ui, &shown.done, &units);
            }
        });
        wish
    }

    /// The name of the step, Keep and Close.
    fn head(&self, ui: &mut Ui, wanted: &Result<Question, String>, runner: &Runner) -> Option<StepWish> {
        let mut wish = None;
        ui.horizontal_wrapped(|ui| {
            let name = ui.strong(sw_panels::shown_name(&self.subject.info.label));
            let module = &self.subject.module;
            let from = if module.is_program { "A step of the program" } else { "A step of" };
            let from = format!("{from} {} {}", sw_panels::shown_name(&module.label), sw_panels::shown_name(&module.version));
            Tip::new("The step").text(from).show(name);
            let off = match self.state(wanted, runner) {
                State::Current if self.has_result() => None,
                State::Current => Some("the step made nothing"),
                State::Running => Some("the result of what is set is not there yet"),
                State::Blocked(_) | State::Stopped | State::Failed => Some("there is no result of what is set"),
            };
            let keep =
                ActionButton::new("Keep", "Keeps what the step made as a table of its own. Those that went in stay as they are.").primary();
            if ui.add(keep.disabled_because(off)).clicked() {
                wish = self.made().map(|made| StepWish::Keep(Box::new(made)));
            }
            if ui.add(ActionButton::new("Close", "Closes the step. What was not kept is gone.")).clicked() {
                wish = Some(StepWish::Close);
            }
        });
        wish
    }

    /// Whether there is something to keep.
    fn has_result(&self) -> bool {
        self.shown.as_ref().is_some_and(|shown| {
            let made = &shown.done.made;
            !made.tables.is_empty() || super::found::has_findings(&made.findings)
        })
    }

    /// How the run stands, with a stop, and why there is no result.
    fn status(&mut self, ui: &mut Ui, wanted: &Result<Question, String>, runner: &Runner) {
        let state = self.state(wanted, runner);
        let is_older = self.shown.is_some() && !wanted.as_ref().is_ok_and(|wanted| self.is_current(wanted));
        let done = runner.done();
        let text = match &state {
            State::Blocked(_) => "Nothing runs.".to_owned(),
            // a run that settles early ends far below its most, so the share is said to be one of the most
            State::Running => {
                done.map_or_else(|| "Working…".to_owned(), |done| format!("Working: {:.0} % of the most it can take.", done * 100.0))
            }
            State::Stopped => "Stopped.".to_owned(),
            State::Failed => "The step made nothing of what is set.".to_owned(),
            State::Current => "Done.".to_owned(),
        };
        let line = ui.add(Label::new(text).wrap());
        Tip::new("The run")
            .text("Each change runs the step on the whole of its tables. It may end long before the most it can take.")
            .show(line);
        bar(ui, matches!(state, State::Running).then_some(done.unwrap_or(0.0)));
        self.run_buttons(ui, &state, runner);
        if let State::Blocked(why) = &state {
            notice(ui, Tone::Warn, why.as_str());
        }
        if is_older {
            notice(ui, Tone::Accent, OLDER);
        }
        if let Some(why) = &self.unread {
            notice(ui, Tone::Crit, format!("The tables could not be read: {}", sw_panels::shown(why)));
        }
        if let Some(text) = self.fault_at(&About::Step) {
            notice(ui, Tone::Crit, text);
        }
    }

    fn run_buttons(&mut self, ui: &mut Ui, state: &State, runner: &Runner) {
        ui.horizontal_wrapped(|ui| {
            let off = (!runner.is_running()).then_some("nothing runs");
            let stop = ActionButton::new("Stop", "Ends the run. The last result stays.").disabled_because(off);
            if ui.add(stop).clicked() {
                runner.stop();
                self.is_stopped = true;
            }
            let off = match state {
                State::Stopped | State::Failed => None,
                State::Blocked(_) => Some("something is missing, as said here"),
                State::Running => Some("it runs already"),
                State::Current => Some("the result is of what is set"),
            };
            let again = ActionButton::new("Run again", "Runs the step with what is set.").disabled_because(off);
            if ui.add(again).clicked() {
                self.asked = None;
            }
        });
    }

    /// The text of the last fault where it is about `about`. It stays until a run ends otherwise.
    pub(super) fn fault_at(&self, about: &About) -> Option<&str> {
        let (_, fault) = self.fault.as_ref()?;
        (fault.about == *about).then_some(fault.text.as_str())
    }

    /// The settings that have a row, a refused one with the reason.
    fn settings_ui(&mut self, ui: &mut Ui) {
        if self.form.is_empty() {
            ui.muted_label("The step has no settings.");
            return;
        }
        let refused = self.fault.as_ref().and_then(|(_, fault)| match &fault.about {
            About::Setting { group, field } => Some(Refused { group, field, why: &fault.text }),
            _ => None,
        });
        if self.form.ui(ui, refused) {
            self.settings = self.form.values();
        }
    }

    /// The settings drawn in the plot: which one has its handles there, how many are drawn, and Clear.
    fn drawn_ui(&mut self, ui: &mut Ui, plot: &mut PlotView) {
        if self.drawn.is_empty() {
            return;
        }
        ui.strong("Drawn in the plot");
        let mut cleared = None;
        let mut chosen = self.drawing;
        for (at, setting) in self.drawn.iter().enumerate() {
            let column = self.across(setting);
            let unit = column.map_or("", |column| column.unit.symbol());
            let value = setting.read(self.form.value(&setting.group, &setting.field), unit);
            ui.push_id(("step-drawn", at), |ui| {
                match drawn_row(ui, setting, &value, at == chosen) {
                    Some(Press::Choose) => chosen = at,
                    Some(Press::Clear) => cleared = Some((at, setting.empty(unit))),
                    None => {}
                }
                if let Some(why) = self.undrawable(setting, &value, plot, at == chosen) {
                    notice(ui, Tone::Warn, why);
                }
            });
        }
        if chosen != self.drawing {
            // the steps to undo are those of the setting before
            plot.draw_on(None);
        }
        self.drawing = chosen;
        if let Some((setting, empty)) = cleared.and_then(|(at, empty)| Some((self.drawn.get(at)?, empty))) {
            self.form.set(&setting.group, &setting.field, Some(super::drawn::to_value(&empty)));
            self.settings = self.form.values();
        }
    }

    /// Why `setting`, which holds `value`, has no handles in `plot`; that of the axis only where it is the chosen one.
    fn undrawable(&self, setting: &Setting, value: &Drawn, plot: &PlotView, is_chosen: bool) -> Option<String> {
        let Some(column) = self.across(setting) else {
            return Some("Choose the column across to draw it.".to_owned());
        };
        let (name, unit) = (sw_panels::shown_name(&column.name), column.unit.symbol());
        if value.unit() != unit {
            let drawn = sw_panels::shown_name(value.unit());
            return Some(format!("It was drawn in \"{drawn}\", and {name} is in \"{unit}\". Clear it to draw anew."));
        }
        let is_off = is_chosen && self.drawable(setting, plot).is_none();
        is_off.then(|| format!("Put {name} across the plot to draw it."))
    }
}

/// What a person does with a drawn setting in the panel.
enum Press {
    /// Its handles come into the plot.
    Choose,
    /// All that is drawn for it goes.
    Clear,
}

/// The row of `setting`, which holds `value`: its button, how many are drawn, and Clear.
fn drawn_row(ui: &mut Ui, setting: &Setting, value: &Drawn, is_chosen: bool) -> Option<Press> {
    let mut press = None;
    ui.horizontal_wrapped(|ui| {
        let button = ui.add(Button::selectable(is_chosen, setting.title.as_str()));
        let help = format!("Shows its handles in the plot. At most {} can be drawn.", setting.items_max.get());
        if Tip::new(setting.title.as_str()).text(help).show(button).clicked() {
            press = Some(Press::Choose);
        }
        ui.label(format!("{} drawn", value.len()));
        let off = value.is_empty().then_some("nothing is drawn");
        let clear = ActionButton::new(format!("Clear {}", setting.title), "Takes away all that is drawn for it.");
        if ui.add(clear.disabled_because(off)).clicked() {
            press = Some(Press::Clear);
        }
    });
    press
}

/// The bar of a run at `done`; its room alone while none goes, so that nothing moves when one starts.
fn bar(ui: &mut Ui, done: Option<f32>) {
    let Some(done) = done else {
        ui.allocate_space(vec2(ui.available_width(), BAR));
        return;
    };
    let bar = ui.add(ProgressBar::new(done).desired_height(BAR));
    bar.widget_info(|| WidgetInfo::labeled(WidgetType::ProgressIndicator, true, "Progress of the run"));
    Tip::new("Progress of the run")
        .text("How much is done of the most the step can take. It may end long before the bar is full.")
        .show(bar);
}

/// What the plot shows, each to show or to hide.
fn layers(ui: &mut Ui, layers: &Layers, plot: &mut PlotView) {
    let Some(mut spec) = plot.spec().cloned() else {
        return;
    };
    if layers.all.is_empty() {
        return;
    }
    ui.strong("In the plot");
    let before = spec.clone();
    listed(ui, "curves", &layers.all, |ui, layer| {
        let off = layers.refusal(&before, layer);
        let mut is_shown = before.curves.iter().any(|curve| curve.column == layer.column);
        let name = sw_panels::shown_name(&layer.column);
        let check = ui.add_enabled_ui(off.is_none(), |ui| ui.check(&mut is_shown, format!("Show {name}"))).inner;
        if check.changed() {
            layers.toggle(&mut spec, layer);
        }
        Tip::new(name).text(layer.kind.about()).off_because(off).show(check);
    });
    if spec != before {
        plot.set_spec(spec);
    }
}

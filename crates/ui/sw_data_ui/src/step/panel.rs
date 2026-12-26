//! The controls of a step beside its plot.

use super::columns::{Picks, refusal};
use super::drawn::Setting;
use super::found::{self, Units, listed};
use super::layers::Layers;
use super::run::{About, Question, Runner};
use super::words::said;
use super::{State, StepView, StepWish, Work};
use crate::plot::{Drawn, PlotView};
use egui::{Button, Label, ProgressBar, ScrollArea, Ui, WidgetInfo, WidgetType, vec2};
use eventfull_dataset::{Column, ColumnIndex, Columns};
use eventfull_step_api::{InputInfoOwned, NeedOwned};
use std::sync::Arc;
use sw_module_form::Refused;
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// The narrowest a menu of columns is, in points.
const MENU_WIDTH: f32 = 220.0;
/// The highest a menu of columns gets before it scrolls, in points.
const MENU_HEIGHT: f32 = 240.0;
/// The height of the bar of a run, in points.
const BAR: f32 = 6.0;
/// What a result in view is while a newer one is not there.
const OLDER: &str = "The result in view is older: it was made before the last change.";

impl StepView {
    /// The controls. What the person asks of the caller.
    pub(super) fn panel(&mut self, ui: &mut Ui, work: &mut Work) -> Option<StepWish> {
        let wanted = self.question();
        let wish = self.head(ui, &wanted, &work.runner);
        let area = ScrollArea::vertical().id_salt("step-controls").auto_shrink([false; 2]);
        area.show(ui, |ui| {
            let about = ui.muted_label(said(&self.subject.info.about));
            Tip::new("The step").text("What the module says of it, and when it misleads.").show(about);
            self.status(ui, &wanted, &work.runner);
            if let Some(shown) = &self.shown {
                found::notes(ui, &shown.done);
            }
            ui.separator();
            self.inputs(ui, &mut work.plot);
            self.settings_ui(ui);
            self.drawn_ui(ui, &mut work.plot);
            layers(ui, &self.layers, &mut work.plot);
            if let Some(shown) = &self.shown {
                ui.separator();
                let units = Units {
                    columns: self.subject.table.source.columns(),
                    given: &shown.question.given,
                };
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
            let keep = ActionButton::new("Keep", "Keeps what the step made beside the table. The table stays as it is.").primary();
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
            let found = &shown.done.made.findings;
            !(shown.done.made.tables.is_empty() && found.bands.is_empty() && found.marks.is_empty() && found.figures.is_empty())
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
            .text("Each change runs the step on the whole table. It may end long before the most it can take.")
            .show(line);
        bar(ui, matches!(state, State::Running).then_some(done.unwrap_or(0.0)));
        self.run_buttons(ui, &state, runner);
        if let State::Blocked(why) = &state {
            notice(ui, Tone::Warn, why.as_str());
        }
        if is_older {
            notice(ui, Tone::Accent, OLDER);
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
    fn fault_at(&self, about: &About) -> Option<&str> {
        let (_, fault) = self.fault.as_ref()?;
        (fault.about == *about).then_some(fault.text.as_str())
    }

    /// The columns of each input.
    fn inputs(&mut self, ui: &mut Ui, plot: &mut PlotView) {
        let subject = Arc::clone(&self.subject);
        let columns = subject.table.source.columns();
        let mut is_changed = false;
        for ((input, info), at) in (0u16..).zip(&subject.info.inputs).zip(0usize..) {
            let fault = |about: About| self.fault_at(&about).map(str::to_owned);
            let told: Vec<_> = (0u16..).zip(&info.needs).map(|(need, _)| fault(About::Need { input, need })).collect();
            let whole = fault(About::Input(input));
            let Some(picks) = self.choice.0.get_mut(at) else {
                continue;
            };
            is_changed |= ui.push_id(("step-input", input), |ui| input_ui(ui, info, columns, picks, &told)).inner;
            if let Some(text) = whole {
                notice(ui, Tone::Crit, text);
            }
        }
        // a result stays until the next one; the plot of the input alone follows at once
        if is_changed
            && self.shown.is_none()
            && let Ok(given) = self.choice.given(&subject.info)
        {
            self.lay(plot, Layers::of_input(&subject.table, &subject.info, &given));
        }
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

/// The needs of an input, with why a column was refused. Whether a column was chosen.
fn input_ui(ui: &mut Ui, info: &InputInfoOwned, columns: &Columns, picks: &mut Picks, told: &[Option<String>]) -> bool {
    let label = sw_panels::shown_name(&info.label);
    let mut is_changed = false;
    if info.tables_min == 0 {
        let check = ui.check(&mut picks.is_used, label.as_str());
        is_changed |= check.changed();
        Tip::new(label.as_str())
            .text("The step can do without it. Its columns come from this table too.")
            .show(check);
        if !picks.is_used {
            return is_changed;
        }
    } else {
        ui.strong(label);
    }
    for (at, need) in info.needs.iter().enumerate() {
        let used: Vec<ColumnIndex> = picks.needs.iter().flatten().copied().collect();
        if let Some(picked) = picks.needs.get_mut(at) {
            is_changed |= ui.push_id(("step-need", at), |ui| need_ui(ui, need, columns, picked, &used)).inner;
        }
        if let Some(text) = told.get(at).and_then(Option::as_deref) {
            notice(ui, Tone::Crit, text);
        }
    }
    is_changed
}

/// The columns of a need, a menu each, and one more where the need takes it. Whether one was chosen.
fn need_ui(ui: &mut Ui, need: &NeedOwned, columns: &Columns, picked: &mut Vec<ColumnIndex>, used: &[ColumnIndex]) -> bool {
    let has_room = picked.len() < usize::from(need.columns_max);
    let slots: Vec<usize> = (0..picked.len() + usize::from(has_room)).collect();
    let mut chosen = None;
    listed(ui, "columns", &slots, |ui, slot| {
        let menu = Menu {
            need,
            columns,
            used,
            now: picked.get(*slot).copied(),
            is_first: *slot == 0,
        };
        let can_go = picked.len() > usize::from(need.columns_min);
        if let Some(choice) = ui.push_id(("step-column", *slot), |ui| menu.ui(ui, can_go)).inner {
            chosen = Some((*slot, choice));
        }
    });
    let Some((slot, choice)) = chosen else {
        return false;
    };
    match choice {
        Some(column) => match picked.get_mut(slot) {
            Some(picked) => *picked = column,
            None => picked.push(column),
        },
        None if slot < picked.len() => {
            picked.remove(slot);
        }
        None => {}
    }
    true
}

/// The menu of one column of a need.
struct Menu<'a> {
    need: &'a NeedOwned,
    columns: &'a Columns,
    /// The columns the input has already.
    used: &'a [ColumnIndex],
    now: Option<ColumnIndex>,
    is_first: bool,
}

impl Menu<'_> {
    /// The button and its menu. The column chosen, or `Some(None)` where the need is to do without; `can_go` says whether it
    /// may.
    fn ui(&self, ui: &mut Ui, can_go: bool) -> Option<Option<ColumnIndex>> {
        let need = sw_panels::shown_name(&self.need.label);
        let now = self.now.and_then(|at| self.columns.get(at).ok()).map(Column::title);
        let text = match &now {
            Some(title) => format!("{need}: {}", sw_panels::shown_name(title)),
            None if self.is_first => format!("{need}: none"),
            None => format!("{need}: one more"),
        };
        let mut chosen = None;
        let button = ui.menu_button(text, |ui| {
            ui.set_min_width(MENU_WIDTH);
            let off = if self.now.is_none() {
                Some("no column is chosen here.")
            } else {
                (!can_go).then_some("the step needs it.")
            };
            let none = ui.add_enabled(off.is_none(), Button::new("None"));
            if Tip::new("None").text("Leaves the column out.").off_because(off).show(none).clicked() {
                chosen = Some(None);
                ui.close();
            }
            ui.separator();
            if let Some(column) = self.list(ui) {
                chosen = Some(Some(column));
                ui.close();
            }
        });
        Tip::new(need)
            .text("Opens the columns of the table. The step takes the one chosen for this.")
            .show(button.response);
        chosen
    }

    /// Every column of the table; the one that was clicked.
    fn list(&self, ui: &mut Ui) -> Option<ColumnIndex> {
        let places = self.columns.places();
        let row = ui.spacing().interact_size.y;
        let mut chosen = None;
        ScrollArea::vertical().max_height(MENU_HEIGHT).show_rows(ui, row, places.len(), |ui, rows| {
            for at in places.get(rows).unwrap_or_default() {
                let Ok(column) = self.columns.get(*at) else {
                    continue;
                };
                let is_now = self.now == Some(*at);
                let off = refusal(column, self.need.kind, self.used.contains(at) && !is_now);
                let title = sw_panels::shown_name(&column.title());
                let button = ui.add_enabled(off.is_none(), Button::selectable(is_now, title.as_str()));
                if Tip::new(title).text("Takes this column.").off_because(off).show(button).clicked() {
                    chosen = Some(*at);
                }
            }
        });
        chosen
    }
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

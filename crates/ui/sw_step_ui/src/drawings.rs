//! The drawn settings of a step in their rows and in a plot: which one has its handles there, how many are drawn, and Clear.
//!
//! The view of a step and a step of a recipe share it. Each says on what the settings are drawn: a [Ground].

use super::drawn::{Setting, to_value};
use egui::{Button, Ui};
use eventfull_dataset::{Column, Columns};
use eventfull_dataset_view::Across;
use eventfull_step_api::StepInfoOwned;
use sw_data_ui::{Drawn, DrawnOn, PlotView};
use sw_module_form::ModuleForm;
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// What the settings of a step are drawn on.
pub(super) struct Ground<'a> {
    /// The column that each setting is drawn along, in their order; `None` where none is chosen.
    pub(super) along: Vec<Option<&'a Column>>,
    /// The columns of the table in the plot.
    pub(super) laid: &'a Columns,
    /// What to do where no column is chosen, in a sentence.
    pub(super) unchosen: &'static str,
}

impl<'a> Ground<'a> {
    fn along(&self, at: usize) -> Option<&'a Column> {
        self.along.get(at).copied().flatten()
    }

    /// The `setting` at `at` as `plot` takes it; `None` where the plot has another axis across, or the setting another unit.
    pub(super) fn drawable(&self, (at, setting): (usize, &Setting), form: &ModuleForm, plot: &PlotView) -> Option<DrawnOn> {
        let column = self.along(at)?;
        let is_across = matches!(&plot.spec()?.across, Across::Column(name) if *name == column.name);
        let value = setting.read(form.value(&setting.group, &setting.field), column.unit.symbol());
        // another table may have a column of the same name in another unit across the plot
        let laid = self.laid.find(&column.name).and_then(|at| self.laid.get(at));
        let is_in_unit = laid.is_ok_and(|laid| laid.unit == column.unit);
        let fits = is_across && is_in_unit && value.unit() == column.unit.symbol();
        fits.then_some(DrawnOn { value, items_max: setting.items_max })
    }

    /// Why the setting at `at`, which holds `value`, has no handles; that of the axis only where it `has_axis` to have them.
    fn undrawable(&self, at: usize, value: &Drawn, has_axis: bool) -> Option<String> {
        let Some(column) = self.along(at) else {
            return Some(self.unchosen.to_owned());
        };
        let (name, unit) = (sw_panels::shown_name(&column.name), column.unit.symbol());
        if value.unit() != unit {
            let drawn = sw_panels::shown_name(value.unit());
            return Some(format!("It was drawn in \"{drawn}\", and {name} is in \"{unit}\". Clear it to draw anew."));
        }
        (!has_axis).then(|| format!("Put {name} across the plot to draw it."))
    }
}

/// The settings of a step that are drawn, and which of them has its handles in the plot.
pub(super) struct Drawings {
    pub(super) all: Vec<Setting>,
    /// `None` where there is no plot to have them.
    pub(super) chosen: Option<usize>,
}

impl Drawings {
    /// Those of the step `info`, the one at `chosen` with its handles in the plot.
    pub(super) fn new(info: &StepInfoOwned, chosen: Option<usize>) -> Self {
        Self { all: Setting::all(info), chosen }
    }

    /// Their rows, with their values in `form`, drawn on `ground` in `plot` where there is one. Whether a value changed.
    pub(super) fn ui(&mut self, ui: &mut Ui, form: &mut ModuleForm, mut on: Option<(&Ground<'_>, &mut PlotView)>) -> bool {
        if self.all.is_empty() {
            return false;
        }
        ui.strong("Drawn in the plot");
        let mut cleared = None;
        let mut chosen = self.chosen;
        for (at, setting) in self.all.iter().enumerate() {
            let column = on.as_ref().and_then(|(ground, _)| ground.along(at));
            let unit = column.map_or("", |column| column.unit.symbol());
            let value = setting.read(form.value(&setting.group, &setting.field), unit);
            ui.push_id(("step-drawn", at), |ui| {
                match row(ui, setting, &value, chosen == Some(at)) {
                    Some(Press::Choose) => chosen = Some(at),
                    Some(Press::Clear) => cleared = Some((setting, setting.empty(unit))),
                    None => {}
                }
                let why = on.as_ref().and_then(|(ground, plot)| {
                    let has_axis = chosen != Some(at) || ground.drawable((at, setting), form, plot).is_some();
                    ground.undrawable(at, &value, has_axis)
                });
                if let Some(why) = why {
                    notice(ui, Tone::Warn, why);
                }
            });
        }
        if let Some((_, plot)) = on.as_mut().filter(|_| chosen != self.chosen) {
            // the steps to undo are those of the setting before
            plot.draw_on(None);
        }
        self.chosen = chosen;
        let Some((setting, empty)) = cleared else { return false };
        form.set(&setting.group, &setting.field, Some(to_value(&empty)));
        true
    }

    /// The plot, with the handles of the chosen one, which stand on `ground`. Whether its value in `form` changed.
    pub(super) fn plot(&self, ui: &mut Ui, form: &mut ModuleForm, ground: &Ground<'_>, plot: &mut PlotView) -> bool {
        let chosen = self.chosen.and_then(|at| Some((at, self.all.get(at)?)));
        plot.draw_on(chosen.and_then(|chosen| ground.drawable(chosen, form, plot)));
        plot.ui(ui);
        let (Some((_, setting)), Some(drawn)) = (chosen, plot.drawn()) else {
            return false;
        };
        form.set(&setting.group, &setting.field, Some(to_value(&drawn)));
        true
    }
}

/// What a person does with a drawn setting in its row.
enum Press {
    /// Its handles come into the plot.
    Choose,
    /// All that is drawn for it goes.
    Clear,
}

/// The row of `setting`, which holds `value`: its button, how many are drawn, and Clear.
fn row(ui: &mut Ui, setting: &Setting, value: &Drawn, is_chosen: bool) -> Option<Press> {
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

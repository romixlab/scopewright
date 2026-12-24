//! The settings of an export: each with its value in force, the layer that gives it, and a way back to the one below.
//! One the format does not use is off, with the reason; one it refuses says why in its row.

use crate::layers::{Below, Field, Groups, get, set};
use egui::Ui;
use serde_json::Value;
use sw_api::sw_session_api::{ExportFormatOwned, ExportPreviewOwned, ExportUnfitOwned};
use ve_theme::props::{PropertyRow, ScalarField, Segmented, Switch, notice};
use ve_theme::{ActionButton, Tip, Tone};

/// Most decimals of a number: those of the longest 64-bit float.
const DECIMALS_MAX: u8 = 17;
/// Decimals first offered when a person asks for a fixed count.
const DECIMALS_FIRST: u64 = 3;
/// Width of the field of the decimals, in points.
const DECIMALS_WIDTH: f32 = 90.0;

const SEPARATOR: Field = ("eventfull.csv", "separator");
const DECIMAL_SIGN: Field = ("eventfull.text", "decimal_sign");
const LINE_END: Field = ("eventfull.text", "line_end");
const DECIMALS: Field = ("eventfull.values", "decimals");
const UNITS: Field = ("eventfull.values", "units");
const TIME: Field = ("eventfull.values", "time");
const FACTS: Field = ("eventfull.origin", "facts");
/// The fields with a row of their own.
const ROWS: [Field; 7] = [SEPARATOR, DECIMAL_SIGN, DECIMALS, UNITS, TIME, LINE_END, FACTS];

/// Whether `unfit` is told in the row of its field.
pub(crate) fn has_row(unfit: &ExportUnfitOwned) -> bool {
    ROWS.iter().any(|field| is_of(unfit, *field))
}

fn is_of(unfit: &ExportUnfitOwned, (group, field): Field) -> bool {
    unfit.group.as_str() == group && unfit.field.as_str() == field
}

/// The rows of the settings.
struct Form<'a> {
    own: &'a mut Groups,
    /// The project's settings, with what a person put back.
    project: Groups,
    below: &'a Below,
    format: &'a ExportFormatOwned,
    /// What the format says of the settings.
    told: Option<&'a ExportPreviewOwned>,
}

impl Form<'_> {
    /// Draws the setting `at`, its value changed by `choose`.
    fn row(&mut self, ui: &mut Ui, at: Field, (name, about): (&'static str, &'static str), choose: impl FnOnce(&mut Ui, &mut Value)) {
        let used = self.format.groups.iter().any(|group| group.as_str() == at.0);
        let off = (!used).then(|| format!("{} does not use it", self.format.label.as_str()));
        PropertyRow::new(name).tooltip(about).inline().disabled_because(off).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let program = get(&self.below.program, at);
                let below = get(&self.project, at).or(program).or_else(|| get(&self.below.module, at));
                let below = below.cloned().unwrap_or_default();
                let mut value = get(self.own, at).cloned().unwrap_or_else(|| below.clone());
                choose(ui, &mut value);
                set(self.own, at, (value != below).then_some(value));
                let (own, project) = (get(self.own, at).is_some(), get(&self.project, at).is_some());
                let (from, tip, back) = match (own, project, program.is_some()) {
                    (true, ..) => ("this export", "Set for this export alone", "Take the value of the project, or else the program's"),
                    (_, true, _) => ("project", "Set in this project", "Take the program's value in this project, from now on"),
                    (.., true) => ("program", "Set in the program's settings, section exports.groups", ""),
                    _ => ("default", "Set nowhere: the value the format comes with", ""),
                };
                Tip::new(from).text(tip).show(ui.weak(from));
                let at_program = (!own && !project).then_some("Neither this export nor the project sets it");
                if ui.add(ActionButton::new("Reset", back).disabled_because(at_program)).clicked() {
                    set(if own { &mut *self.own } else { &mut self.project }, at, None);
                }
            });
        });
        let Some(told) = self.told else { return };
        if let Some(refused) = told.refused.as_ref().filter(|unfit| is_of(unfit, at)) {
            notice(ui, Tone::Crit, refused.reason.as_str());
        }
        for dropped in told.dropped.iter().filter(|unfit| is_of(unfit, at)) {
            notice(ui, Tone::Warn, dropped.reason.as_str());
        }
    }

    /// The project's settings of modules that are not here, each with a way to drop them.
    fn strangers(&mut self, ui: &mut Ui) {
        let module = &self.below.module;
        let strange = |id: &&String| !module.contains_key(id.as_str());
        let mut removed = None;
        for id in self.project.keys().filter(strange) {
            let about = "The project keeps these settings for the module that knows them; this version does not have it";
            PropertyRow::new("Not installed").tooltip(about).inline().show(ui, |ui| {
                ui.label(format!("Settings of {id}"));
                let remove = ActionButton::new("Remove", "Drops these settings from the project");
                if ui.add(remove).clicked() {
                    removed = Some(id.clone());
                }
            });
        }
        if let Some(id) = removed {
            self.project.shift_remove(&id);
        }
    }
}

/// Draws the settings of an export to `format`: `own` are those of this export, over `below`; `told` is what the format
/// says of them. The project's settings when the person changed them here.
pub(crate) fn rows(
    ui: &mut Ui,
    own: &mut Groups,
    (below, format, told): (&Below, &ExportFormatOwned, Option<&ExportPreviewOwned>),
) -> Option<Groups> {
    let project = below.project.clone();
    let mut form = Form { own, project, below, format, told };
    form.row(ui, SEPARATOR, ("Separator", "What stands between two values"), separator);
    form.row(ui, DECIMAL_SIGN, ("Decimal sign", "The sign before a number's decimals"), decimal);
    form.row(ui, DECIMALS, ("Decimals", "Decimals of a number that is not whole"), decimals);
    form.row(ui, UNITS, ("Units", "Where the unit of a column is written"), units);
    form.row(ui, TIME, ("Time", "How a time is written"), time);
    form.row(ui, LINE_END, ("Line ends", "How a line of the file ends"), line_end);
    form.row(ui, FACTS, ("Origin", "Whether the file says where its data comes from"), origin);
    form.strangers(ui);
    (form.project != below.project).then_some(form.project)
}

/// The choices of `value`, each its value, its label and what it does; `id` tells the rows apart.
fn choose(ui: &mut Ui, value: &mut Value, (id, choices): (&'static str, &[(&'static str, &'static str, &'static str)])) {
    let all = Segmented::new(value).id_salt(("sw_export_ui", id));
    choices
        .iter()
        .fold(all, |all, (choice, label, about)| all.item((*choice).into(), *label, *about))
        .show(ui);
}

fn separator(ui: &mut Ui, value: &mut Value) {
    let semicolon = "1,5;2,5: what spreadsheets of countries with a decimal comma read";
    let choices = [
        ("Comma", "Comma", "1.5,2.5"),
        ("Semicolon", "Semicolon", semicolon),
        ("Tab", "Tab", "A tab between two values"),
    ];
    choose(ui, value, ("separator", &choices));
}

fn decimal(ui: &mut Ui, value: &mut Value) {
    let choices = [
        ("Point", "1.5", "A point"),
        ("Comma", "1,5", "A comma; the separator is another sign then"),
    ];
    choose(ui, value, ("decimal", &choices));
}

fn decimals(ui: &mut Ui, value: &mut Value) {
    let first = value.as_u64().unwrap_or(DECIMALS_FIRST);
    Segmented::new(value)
        .item(Value::Null, "All", "As many as the value has: it reads back the same")
        .item(first.into(), "Rounded", "So many decimals; the file holds the rounded values")
        .id_salt("sw_export_ui.digits")
        .show(ui);
    if let Some(count) = value.as_u64() {
        let mut count = u8::try_from(count).unwrap_or(DECIMALS_MAX);
        let field = ScalarField::new(&mut count).stepper(1.0).range(0.0..=f64::from(DECIMALS_MAX)).width(DECIMALS_WIDTH);
        ui.add(field.tooltip("Decimals written of each number").id_salt("sw_export_ui.decimals"));
        *value = count.into();
    }
}

fn units(ui: &mut Ui, value: &mut Value) {
    let choices = [
        ("Header", "With the name", "Frequency (Hz)"),
        ("Row", "Own row", "A row of units under the names"),
        ("None", "None", "No units in the file"),
    ];
    choose(ui, value, ("units", &choices));
}

fn time(ui: &mut Ui, value: &mut Value) {
    let choices = [
        ("Relative", "Relative", "Seconds from the start of what is exported"),
        ("Absolute", "Absolute", "Date and time in UTC"),
        ("Ticks", "Ticks", "Ticks of the clock, as recorded"),
    ];
    choose(ui, value, ("time", &choices));
}

fn line_end(ui: &mut Ui, value: &mut Value) {
    let choices = [
        ("Lf", "LF", "Line feed: Linux, macOS and most programs"),
        ("CrLf", "CRLF", "Carriage return and line feed: older Windows programs"),
    ];
    choose(ui, value, ("line_end", &choices));
}

fn origin(ui: &mut Ui, value: &mut Value) {
    let mut on = value.as_bool().unwrap_or(true);
    ui.add(Switch::new(&mut on, "Write origin").tooltip("Project, track, parameters and the version of the app, before the data"));
    *value = on.into();
}

//! The settings of an export: each with its value in force, the layer that gives it, and a way back to the one below.
//! One the format does not use is off, with the reason.

use egui::Ui;
use sw_api::sw_session_api::{ExportDefaults, ExportFormatOwned};
use sw_items::export::{ExportDecimal, ExportDigits, ExportLineEnd, ExportSeparator, ExportSettings, ExportTime, ExportUnits};
use ve_theme::props::{PropertyRow, ScalarField, Segmented, Switch};
use ve_theme::{ActionButton, Tip};

/// Most decimals of a number: those of the longest 64-bit float.
const DECIMALS_MAX: u8 = 17;
/// Decimals first offered when a person asks for a fixed count.
const DECIMALS_FIRST: u8 = 3;
/// Width of the field of the decimals, in points.
const DECIMALS_WIDTH: f32 = 90.0;

/// A setting: what it is, whether the format uses it, and its three layers.
struct Row<'a, T> {
    name: &'static str,
    about: &'static str,
    /// Why it changes nothing; `None`: the format uses it.
    off: Option<String>,
    own: &'a mut Option<T>,
    project: &'a mut Option<T>,
    program: T,
}

impl<T: Copy + PartialEq> Row<'_, T> {
    /// Draws the setting, its value changed by `choose`.
    fn show(self, ui: &mut Ui, choose: impl FnOnce(&mut Ui, &mut T)) {
        let Self { name, about, off, own, project, program } = self;
        PropertyRow::new(name).tooltip(about).inline().disabled_because(off).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let below = project.unwrap_or(program);
                let mut value = own.unwrap_or(below);
                choose(ui, &mut value);
                *own = (value != below).then_some(value);
                let (from, tip, back) = match (own.is_some(), project.is_some()) {
                    (true, _) => ("this export", "Set for this export alone", "Take the value of the project, or else the program's"),
                    (false, true) => ("project", "Set in this project", "Take the program's value in this project, from now on"),
                    (false, false) => ("program", "Set in the program's settings, section exports", ""),
                };
                Tip::new(from).text(tip).show(ui.weak(from));
                let at_program = (own.is_none() && project.is_none()).then_some("It is the program's value already");
                if ui.add(ActionButton::new("Reset", back).disabled_because(at_program)).clicked() && own.take().is_none() {
                    *project = None;
                }
            });
        });
    }
}

/// Draws the settings of an export to `format`: `own` are those of this export, over `defaults`. The project's
/// settings when the person put one of them back to the program's.
pub(crate) fn rows(
    ui: &mut Ui,
    own: &mut ExportSettings,
    (defaults, format): (&ExportDefaults, &ExportFormatOwned),
) -> Option<ExportSettings> {
    let (mut project, program, uses) = (defaults.project, defaults.program, format.uses);
    let off = |used: bool| (!used).then(|| format!("{} does not use it", format.label.as_str()));
    Row {
        name: "Separator",
        about: "What stands between two values",
        off: off(uses.separator),
        own: &mut own.separator,
        project: &mut project.separator,
        program: program.separator.unwrap_or(ExportSeparator::Comma),
    }
    .show(ui, separator);
    Row {
        name: "Decimal sign",
        about: "The sign before a number's decimals",
        off: off(uses.decimal),
        own: &mut own.decimal,
        project: &mut project.decimal,
        program: program.decimal.unwrap_or(ExportDecimal::Point),
    }
    .show(ui, decimal);
    Row {
        name: "Decimals",
        about: "Decimals of a number that is not whole",
        off: off(uses.digits),
        own: &mut own.digits,
        project: &mut project.digits,
        program: program.digits.unwrap_or(ExportDigits::All),
    }
    .show(ui, digits);
    Row {
        name: "Units",
        about: "Where the unit of a column is written",
        off: off(uses.units),
        own: &mut own.units,
        project: &mut project.units,
        program: program.units.unwrap_or(ExportUnits::Header),
    }
    .show(ui, units);
    Row {
        name: "Time",
        about: "How a time is written",
        off: off(uses.time),
        own: &mut own.time,
        project: &mut project.time,
        program: program.time.unwrap_or(ExportTime::Relative),
    }
    .show(ui, time);
    Row {
        name: "Line ends",
        about: "How a line of the file ends",
        off: off(uses.line_end),
        own: &mut own.line_end,
        project: &mut project.line_end,
        program: program.line_end.unwrap_or(ExportLineEnd::Lf),
    }
    .show(ui, line_end);
    Row {
        name: "Origin",
        about: "Whether the file says where its data comes from",
        off: off(uses.provenance),
        own: &mut own.provenance,
        project: &mut project.provenance,
        program: program.provenance.unwrap_or(true),
    }
    .show(ui, |ui, on| {
        ui.add(Switch::new(on, "Write origin").tooltip("Project, track, parameters and the version of the app, before the data"));
    });
    (project != defaults.project).then_some(project)
}

fn separator(ui: &mut Ui, value: &mut ExportSeparator) {
    Segmented::new(value)
        .item(ExportSeparator::Comma, "Comma", "1.5,2.5")
        .item(
            ExportSeparator::Semicolon,
            "Semicolon",
            "1,5;2,5: what spreadsheets of countries with a decimal comma read",
        )
        .item(ExportSeparator::Tab, "Tab", "A tab between two values")
        .id_salt("sw_export_ui.separator")
        .show(ui);
}

fn decimal(ui: &mut Ui, value: &mut ExportDecimal) {
    Segmented::new(value)
        .item(ExportDecimal::Point, "1.5", "A point")
        .item(ExportDecimal::Comma, "1,5", "A comma; the separator is another sign then")
        .id_salt("sw_export_ui.decimal")
        .show(ui);
}

fn digits(ui: &mut Ui, value: &mut ExportDigits) {
    let first = match *value {
        ExportDigits::Fixed(decimals) => decimals,
        _ => DECIMALS_FIRST,
    };
    Segmented::new(value)
        .item(ExportDigits::All, "All", "As many as the value has: it reads back the same")
        .item(ExportDigits::Fixed(first), "Rounded", "So many decimals; the file holds the rounded values")
        .id_salt("sw_export_ui.digits")
        .show(ui);
    if let ExportDigits::Fixed(decimals) = value {
        let field = ScalarField::new(decimals).stepper(1.0).range(0.0..=f64::from(DECIMALS_MAX)).width(DECIMALS_WIDTH);
        ui.add(field.tooltip("Decimals written of each number").id_salt("sw_export_ui.decimals"));
    }
}

fn units(ui: &mut Ui, value: &mut ExportUnits) {
    Segmented::new(value)
        .item(ExportUnits::Header, "With the name", "Frequency (Hz)")
        .item(ExportUnits::Row, "Own row", "A row of units under the names")
        .item(ExportUnits::None, "None", "No units in the file")
        .id_salt("sw_export_ui.units")
        .show(ui);
}

fn time(ui: &mut Ui, value: &mut ExportTime) {
    Segmented::new(value)
        .item(ExportTime::Relative, "Relative", "Seconds from the start of what is exported")
        .item(ExportTime::Absolute, "Absolute", "Date and time in UTC")
        .item(ExportTime::Ticks, "Ticks", "Ticks of the clock, as recorded")
        .id_salt("sw_export_ui.time")
        .show(ui);
}

fn line_end(ui: &mut Ui, value: &mut ExportLineEnd) {
    Segmented::new(value)
        .item(ExportLineEnd::Lf, "LF", "Line feed: Linux, macOS and most programs")
        .item(ExportLineEnd::CrLf, "CRLF", "Carriage return and line feed: older Windows programs")
        .id_salt("sw_export_ui.line_end")
        .show(ui);
}

//! The list of the columns: each is a row to correct, and only the rows in view are drawn.

use super::Due;
use super::columns::Role;
use super::controls::{Field, cell, name, row_height};
use super::read::{Correction, Part, Read};
use egui::{ComboBox, Label, RichText, ScrollArea, Ui, WidgetInfo, WidgetType};
use sw_data_api::{CsvKind, DATA_NAME_MAX, UNIT_MAX};
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};

/// How many columns are in view at once.
const ROWS_IN_VIEW: usize = 7;
/// Widths of the cells of a row, in points.
const PLACE_WIDTH: f32 = 40.0;
const KEEP_WIDTH: f32 = 34.0;
const NAME_WIDTH: f32 = 160.0;
const UNIT_WIDTH: f32 = 60.0;
const KIND_WIDTH: f32 = 140.0;
const ROLE_WIDTH: f32 = 150.0;
/// Height of the list of columns an error may belong to, in points.
const OTHERS_HEIGHT: f32 = 150.0;
/// Height of the menu of roles, in points: that list and the roles above it.
const ROLES_HEIGHT: f32 = 280.0;

/// The kinds, each with its label and what it means.
const KINDS: [(CsvKind, &str, &str); 7] = [
    (CsvKind::Number, "Number", "Numbers, in the unit beside the name"),
    (CsvKind::IsoDate, "Date 2026-12-25", "Dates with the year first"),
    (CsvKind::DayFirstDate, "Date 25.12.2026", "Dates with the day first, also 25/12/2026"),
    (CsvKind::MonthFirstDate, "Date 12/25/2026", "Dates with the month first"),
    (CsvKind::UnixSeconds, "Seconds since 1970", "Dates counted in seconds since 1970 in UTC"),
    (CsvKind::UnixMillis, "Milliseconds since 1970", "Dates counted in milliseconds since 1970 in UTC"),
    (CsvKind::Text, "Text", "Text, as it is written"),
];

/// The label of `kind`.
pub(super) fn kind_label(kind: CsvKind) -> &'static str {
    KINDS.iter().find(|(of, ..)| *of == kind).map_or("Unknown", |(_, label, _)| label)
}

/// Draws the columns; answers the preview a correction needs.
pub(super) fn show(ui: &mut Ui, read: &mut Read) -> Option<Due> {
    head(ui, read);
    let space = Tokens::of_ui(ui).space;
    let height = row_height(ui);
    let mut corrected = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space.xs;
        captions(ui);
        let step = height + space.xs;
        let mut area = ScrollArea::vertical()
            .id_salt("sw_import_ui.columns")
            .max_height(step * ROWS_IN_VIEW as f32)
            .auto_shrink([false, true]);
        if let Some(at) = read.go_to.take() {
            area = area.vertical_scroll_offset(step * at as f32);
        }
        area.show_rows(ui, height, read.columns().len(), |ui, seen| {
            for at in seen {
                // one person corrects one thing a frame
                if let Some(correction) = row(ui, read, at) {
                    corrected = Some((at, correction));
                }
            }
        });
    });
    corrected.and_then(|(at, correction)| read.correct(at, correction))
}

/// How many columns there are, what is wrong with them, and what holds for all.
fn head(ui: &mut Ui, read: &mut Read) {
    let kept = read.columns().iter().filter(|column| column.is_kept).count();
    let all = read.columns().len();
    ui.horizontal_wrapped(|ui| {
        ui.strong(format!("{kept} of {all} columns kept"));
        let no_more = |is_so: bool, why: &'static str| is_so.then_some(why);
        let keep = ActionButton::new("Keep all", "Every column goes into the table");
        if ui.add(keep.disabled_because(no_more(kept == all, "Every column is kept"))).clicked() {
            read.keep_all(true);
        }
        let none = ActionButton::new("Keep none", "No column goes into the table until you keep it");
        if ui.add(none.disabled_because(no_more(kept == 0, "No column is kept"))).clicked() {
            read.keep_all(false);
        }
        if let Some(at) = read.problem_at() {
            let place = at.saturating_add(1);
            let go = ActionButton::new(format!("Go to column {place}"), "Shows the first column something is wrong with");
            if ui.add(go).clicked() {
                read.go_to = Some(at);
            }
        }
    });
}

fn captions(ui: &mut Ui) {
    let captions = [
        (PLACE_WIDTH, "", ""),
        (KEEP_WIDTH, "Keep", "Whether the column goes into the table"),
        (NAME_WIDTH, "Name", "Its name in the table. No two have the same"),
        (UNIT_WIDTH, "Unit", "The symbol of its unit, such as mA. Empty for none"),
        (KIND_WIDTH, "Kind", "What its cells are read as"),
        (ROLE_WIDTH, "Role", "What it is to the other columns. It picks the first plot"),
    ];
    ui.horizontal(|ui| {
        for (width, caption, about) in captions {
            cell(ui, width, |ui| {
                if !caption.is_empty() {
                    Tip::new(caption).text(about).show(ui.muted_label(caption));
                }
            });
        }
    });
}

/// One column; answers what was corrected.
fn row(ui: &mut Ui, read: &Read, at: usize) -> Option<Correction> {
    let column = read.columns().get(at)?;
    let place = at.saturating_add(1);
    let mut correction = None;
    ui.horizontal(|ui| {
        cell(ui, PLACE_WIDTH, |ui| {
            let number = ui.muted_label(place.to_string());
            Tip::new(format!("Column {place}")).text("Its place in the text, from the left").show(number);
        });
        correction = cell(ui, KEEP_WIDTH, |ui| keep(ui, place, column.is_kept));
        let text = cell(ui, NAME_WIDTH, |ui| {
            let field = Field {
                id: ("sw_import_ui.name", at),
                label: format!("Name of column {place}"),
                hint: "no name",
                about: "Its name in the table, without the unit",
                width: NAME_WIDTH,
                bytes_max: DATA_NAME_MAX,
                off: None,
            };
            field.show(ui, &column.name).map(Correction::Name)
        });
        correction = text.or(correction.take());
        let unit = cell(ui, UNIT_WIDTH, |ui| {
            let field = Field {
                id: ("sw_import_ui.unit", at),
                label: format!("Unit of column {place}"),
                hint: "none",
                about: "The symbol of its unit, such as mA",
                width: UNIT_WIDTH,
                bytes_max: UNIT_MAX,
                off: (column.kind != CsvKind::Number).then_some("Only numbers have a unit"),
            };
            field.show(ui, &column.unit).map(Correction::Unit)
        });
        correction = unit.or(correction.take());
        let kind = cell(ui, KIND_WIDTH, |ui| kind(ui, read, (at, column.kind)));
        correction = kind.or(correction.take());
        let role = cell(ui, ROLE_WIDTH, |ui| role(ui, read, (at, column.role)));
        correction = role.or(correction.take());
        says(ui, read, at);
    });
    correction
}

fn keep(ui: &mut Ui, place: usize, is_kept: bool) -> Option<Correction> {
    let mut value = is_kept;
    let label = format!("Keep column {place}");
    let check = ui.check(&mut value, "");
    check.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, value, &label));
    Tip::new(label.as_str())
        .text("Whether the column goes into the table. One left out is skipped")
        .show(check);
    (value != is_kept).then_some(Correction::Kept(value))
}

fn kind(ui: &mut Ui, read: &Read, (at, now): (usize, CsvKind)) -> Option<Correction> {
    let mut picked = None;
    let combo = ComboBox::from_id_salt(("sw_import_ui.kind", at))
        .width(KIND_WIDTH)
        .truncate()
        .selected_text(kind_label(now))
        .show_ui(ui, |ui| {
            for (kind, label, about) in KINDS {
                let option = ui.selectable_label(kind == now, label);
                if Tip::new(label).text(about).show(option).clicked() {
                    picked = Some(Correction::Kind(kind));
                }
            }
        })
        .response;
    let label = format!("Kind of column {}", at.saturating_add(1));
    name(&combo, WidgetType::ComboBox, &label);
    let about = read.about(Part::Kind(at), "What its cells are read as.");
    Tip::new(label).value(kind_label(now)).text(about).show(combo);
    picked
}

fn role(ui: &mut Ui, read: &Read, (at, now): (usize, Role)) -> Option<Correction> {
    let mut picked = None;
    let shown = role_text(read, now);
    let combo = ComboBox::from_id_salt(("sw_import_ui.role", at))
        .width(ROLE_WIDTH)
        .height(ROLES_HEIGHT)
        .truncate()
        .selected_text(shown.as_str())
        .show_ui(ui, |ui| picked = roles(ui, read, (at, now)))
        .response;
    let label = format!("Role of column {}", at.saturating_add(1));
    name(&combo, WidgetType::ComboBox, &label);
    let about = read.about(Part::Role(at), "What it is to the other columns.");
    Tip::new(label).value(shown).text(about).show(combo);
    picked.map(Correction::Role)
}

/// The menu of the roles, with every other column an error may belong to.
fn roles(ui: &mut Ui, read: &Read, (at, now): (usize, Role)) -> Option<Role> {
    let mut picked = None;
    let plain = [
        (Role::Independent, "It was set, and the others follow it"),
        (Role::Measured, "It was measured or worked out"),
        (Role::Label, "It names the row, such as a board"),
    ];
    for (role, about) in plain {
        let label = role_text(read, role);
        let option = ui.selectable_label(role == now, label.as_str());
        if Tip::new(label).text(about).show(option).clicked() {
            picked = Some(role);
        }
    }
    ui.separator();
    let kept = read.columns().iter().enumerate().filter(|(of, column)| *of != at && column.is_kept);
    let others: Vec<usize> = kept.map(|(of, _)| of).collect();
    if others.is_empty() {
        ui.muted_label("No other column is kept that it may be the error of");
        return picked;
    }
    let height = ui.spacing().interact_size.y;
    let area = ScrollArea::vertical().id_salt("sw_import_ui.others").max_height(OTHERS_HEIGHT);
    area.show_rows(ui, height, others.len(), |ui, seen| {
        for of in others.get(seen).unwrap_or_default() {
            let role = Role::ErrorOf(Some(*of));
            let label = role_text(read, role);
            let option = ui.selectable_label(role == now, label.as_str());
            if Tip::new(label)
                .text("It says how far that column may be off, plus and minus")
                .show(option)
                .clicked()
            {
                picked = Some(role);
            }
        }
    });
    picked
}

fn role_text(read: &Read, role: Role) -> String {
    match role {
        Role::Independent => "Was set".to_owned(),
        Role::Measured => "Measured".to_owned(),
        Role::Label => "Names the row".to_owned(),
        Role::ErrorOf(of) => match of.and_then(|of| read.columns().get(of)) {
            Some(column) => format!("Error of {}", sw_panels::shown_name(&column.name)),
            None => "Error of nothing".to_owned(),
        },
        Role::Unknown(role) => format!("Unknown role {role}"),
    }
}

/// What is wrong with the column, or what a person should look at.
fn says(ui: &mut Ui, read: &Read, at: usize) {
    let (tone, text) = if let Some(problem) = read.problem_of(at) {
        (Tone::Crit, format!("{}.", problem.text()))
    } else if let Some(other) = read.open(Part::Kind(at)) {
        (Tone::Warn, format!("Look at the kind: {other}"))
    } else if let Some(other) = read.open(Part::Role(at)) {
        (Tone::Warn, format!("Look at the role: {other}"))
    } else if read.is_unseen(at) {
        (Tone::Warn, "Check it: its cells are not shown below and no reason came for it.".to_owned())
    } else {
        return;
    };
    let ink = tone.ink(&Tokens::of_ui(ui));
    let label = ui.add(Label::new(RichText::new(text.as_str()).color(ink)).truncate());
    Tip::new(format!("Column {}", at.saturating_add(1))).text(text).show(label);
}

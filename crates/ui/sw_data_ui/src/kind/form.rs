//! The inputs of a kind of chart: a column for each role, and its settings.

use super::{Fault, typed};
use crate::map::opens;
use egui::{Button, TextWrapMode, Ui};
use eventfull_dataset::{Column, Columns};
use serde_json::{Map, Value, json};
use sw_chart_tables::{Field, FieldChoice, FieldUnit, Other, TableChart, Takes, column_input, column_of, field_title, table_of};
use sw_panels::{shown, shown_name};
use sw_plot_curves::table_name;
use ve_theme::props::{Group, notice};
use ve_theme::{ActionButton, Tip, Tone};

/// The most entries of a list, such as the curves of a spectrum.
const ENTRIES_MAX: usize = 64;

/// What every input is shown with.
struct Form<'a> {
    columns: &'a Columns,
    others: &'a [Other],
    fault: Option<&'a Fault>,
}

/// The inputs of `chart` over a table with `columns`, which can take those of `others` too; the one at `fault` says so.
pub(super) fn ui(ui: &mut Ui, chart: &mut TableChart, (columns, others): (&Columns, &[Other]), fault: Option<&Fault>) {
    let form = Form { columns, others, fault };
    let (needed, others): (Vec<Field>, Vec<Field>) = chart.fields().partition(|field| chart.needs(field));
    let input = chart.input_mut();
    for (title, about, fields) in [
        ("Inputs", "Without these there is no chart.", needed),
        ("Settings", "What is left empty is taken as the field says.", others),
    ] {
        if !fields.is_empty() {
            Group::new(title).tooltip(about).show(ui, |ui| form.fields(ui, &fields, (&mut *input, "")));
        }
    }
}

impl Form<'_> {
    /// The inputs `fields` of `map`, which lies at `path`.
    fn fields(&self, ui: &mut Ui, fields: &[Field], (map, path): (&mut Map<String, Value>, &str)) {
        for field in fields {
            let before = map.get(field.name()).filter(|value| !value.is_null()).cloned();
            let mut value = before.clone();
            let path = if path.is_empty() {
                field.name().to_owned()
            } else {
                format!("{path}.{}", field.name())
            };
            self.field(ui, field, (&mut value, &path));
            if value != before {
                renamed(map, before.as_ref(), value.as_ref());
                match value {
                    Some(value) => drop(map.insert(field.name().to_owned(), value)),
                    None => drop(map.remove(field.name())),
                }
            }
        }
    }

    /// One input, with what is wrong with it below.
    fn field(&self, ui: &mut Ui, field: &Field, (value, path): (&mut Option<Value>, &str)) {
        let (title, about) = (titled(field), field.text());
        match takes(field) {
            takes @ (Takes::Column | Takes::Measured) => {
                ui.horizontal_wrapped(|ui| {
                    ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
                    self.column(ui, field, (&title, &about), value);
                    if matches!(takes, Takes::Column) {
                        turned(ui, &title, value);
                    }
                });
            }
            Takes::Choice(choices) => choice(ui, field, (&title, &about), (value, &choices)),
            Takes::Flag => {
                let usual = field.default().and_then(|value| value.as_bool()).unwrap_or(false);
                let mut is_on = value.as_ref().and_then(Value::as_bool).unwrap_or(usual);
                if Tip::new(title.as_str())
                    .text(about.as_str())
                    .show(ui.checkbox(&mut is_on, title.as_str()))
                    .changed()
                {
                    *value = (is_on != usual).then(|| json!(is_on));
                }
            }
            Takes::Fields(fields) => self.object(ui, (&title, &about), &fields, (value, path)),
            Takes::List(of) if matches!(*of, Takes::Fields(_) | Takes::Column | Takes::Measured) => {
                self.list(ui, (&title, &about), &of, (value, path));
            }
            takes => {
                let id = ui.make_persistent_id(path);
                ui.horizontal(|ui| {
                    Tip::new(title.as_str()).text(about.as_str()).show(ui.label(title.as_str()));
                    let shown = typed::field(ui, id, (&title, &empty(field)), (value, &takes));
                    Tip::new(title.as_str()).text(about.as_str()).show(shown);
                });
            }
        }
        if let Some(fault) = self.fault.filter(|fault| fault.input == path) {
            notice(ui, Tone::Crit, shown(&fault.why));
        }
    }

    /// The menu of the columns for `field`, those that do not fit off with the reason.
    fn column(&self, ui: &mut Ui, field: &Field, (title, about): (&str, &str), value: &mut Option<Value>) {
        let text = match &value {
            Some(given) => called(given).map_or_else(|| "numbers of its own".to_owned(), |name| shown_name(&name)),
            None => empty(field),
        };
        let now = value.as_ref().map(|value| (column_of(value), table_of(value)));
        let others = self.others.iter().filter_map(|other| Some((other.table.as_ref().ok()?, other.path.as_str())));
        let others = others.flat_map(|(table, path)| table.columns().iter().map(move |column| (column, Some(path))));
        let all = self.columns.iter().map(|column| (column, None)).chain(others);
        let chosen = opens(ui, (title, about), &text, None, |ui| {
            let mut chosen = none(ui, field, value.is_none());
            for (column, table) in all {
                let name = shown_name(&of_table(&column.title(), table));
                let off = unfit(field, column);
                let is_it = now == Some((Some(column.name.as_str()), table));
                let entry = ui.add_enabled(off.is_none(), Button::selectable(is_it, name.as_str()));
                let entry = Tip::new(name.as_str()).text("Takes this column").off_because(off).show(entry);
                if entry.clicked() && !is_it {
                    chosen = Some(Some(column_input(field, column, table)));
                }
            }
            chosen
        });
        if let Some(chosen) = chosen {
            *value = chosen;
        }
    }

    /// An object of `fields`, shown whole once it is given.
    fn object(&self, ui: &mut Ui, (title, about): (&str, &str), fields: &[Field], (value, path): (&mut Option<Value>, &str)) {
        let mut is_given = value.is_some();
        if Tip::new(title).text(about).show(ui.checkbox(&mut is_given, title)).changed() {
            *value = is_given.then(|| json!({}));
        }
        if let Some(Value::Object(map)) = value {
            ui.indent(path, |ui| self.fields(ui, fields, (map, path)));
        }
    }

    /// A list of `of`, with a button that adds an entry and one at each that takes it out.
    fn list(&self, ui: &mut Ui, (title, about): (&str, &str), of: &Takes, (value, path): (&mut Option<Value>, &str)) {
        let mut entries = match value {
            Some(Value::Array(entries)) => entries.clone(),
            _ => Vec::new(),
        };
        let mut gone = None;
        for (number, entry) in entries.iter_mut().enumerate() {
            let path = format!("{path}[{number}]");
            let name = format!("{title} {}", number + 1);
            ui.push_id(number, |ui| {
                Group::new(name.as_str()).tooltip(about).show(ui, |ui| {
                    self.entry(ui, of, (entry, &path));
                    if ui
                        .add(ActionButton::new(format!("Remove {name}"), "Takes it out of the chart; the table stays."))
                        .clicked()
                    {
                        gone = Some(number);
                    }
                });
            });
        }
        if let Some(gone) = gone {
            entries.remove(gone);
        }
        let full = (entries.len() >= ENTRIES_MAX).then(|| format!("There are {ENTRIES_MAX}, the most there can be. Remove one first."));
        let add = ActionButton::new(format!("Add to {title}"), "Adds an entry like the last one, to change.");
        if ui.add(add.disabled_because(full)).clicked() {
            entries.push(entries.last().cloned().unwrap_or_else(|| first_of(of)));
        }
        if let Some(fault) = self.fault.filter(|fault| is_within(&fault.input, path)) {
            notice(ui, Tone::Crit, format!("{}: {}", shown(&fault.input), shown(&fault.why)));
        }
        let entries = (!entries.is_empty()).then_some(Value::Array(entries));
        if *value != entries {
            *value = entries;
        }
    }

    /// One entry of a list.
    fn entry(&self, ui: &mut Ui, of: &Takes, (entry, path): (&mut Value, &str)) {
        match (of, entry) {
            (Takes::Fields(fields), Value::Object(map)) => self.fields(ui, fields, (map, path)),
            (takes, entry) => {
                let mut value = (!entry.is_null()).then(|| entry.clone());
                let id = ui.make_persistent_id(path);
                typed::field(ui, id, (path, "the name of a column"), (&mut value, takes));
                *entry = value.unwrap_or_default();
            }
        }
    }
}

/// What the form takes for `field`. The frequencies of markers are typed: they are none of the table's.
fn takes(field: &Field) -> Takes {
    if field.name() == "markers" {
        Takes::List(Box::new(Takes::Number))
    } else {
        field.takes()
    }
}

/// What a list begins with.
fn first_of(of: &Takes) -> Value {
    if matches!(of, Takes::Fields(_)) { json!({}) } else { Value::Null }
}

/// Whether the input `at` is one of an entry of the list at `path` that no row of its own shows.
fn is_within(at: &str, path: &str) -> bool {
    at.strip_prefix(path).is_some_and(|rest| rest.starts_with('[') && rest.ends_with(']'))
}

/// The name of `field` with the unit that a number without one has.
fn titled(field: &Field) -> String {
    match field.unit() {
        FieldUnit::Of(unit) => format!("{}, {unit}", field_title(field)),
        FieldUnit::None | FieldUnit::OfValues => field_title(field),
    }
}

/// What stands where `field` is not given.
fn empty(field: &Field) -> String {
    match (field.default(), field.left_out()) {
        (Some(default), _) => typed::written(&default),
        (None, Some(words)) => words.to_owned(),
        (None, None) if field.is_required() => "to be given".to_owned(),
        (None, None) => "none".to_owned(),
    }
}

/// The menu of `choices` for `field`.
fn choice(ui: &mut Ui, field: &Field, (title, about): (&str, &str), (value, choices): (&mut Option<Value>, &[FieldChoice])) {
    let now = value.as_ref().and_then(Value::as_str).map(shown_name);
    let text = now.clone().unwrap_or_else(|| empty(field));
    let chosen = opens(ui, (title, about), &text, None, |ui| {
        let mut chosen = none(ui, field, value.is_none());
        for choice in choices {
            let entry = ui.add(Button::selectable(now.as_deref() == Some(choice.name), choice.name));
            if Tip::new(choice.name).text(choice.text).show(entry).clicked() {
                chosen = Some(Some(json!(choice.name)));
            }
        }
        chosen
    });
    if let Some(chosen) = chosen {
        *value = chosen;
    }
}

/// The entry of a menu that gives nothing, for a `field` that can be left out.
fn none(ui: &mut Ui, field: &Field, is_it: bool) -> Option<Option<Value>> {
    if field.is_required() {
        return None;
    }
    let text = empty(field);
    let entry = ui.add(Button::selectable(is_it, format!("Not given: {text}")));
    let clicked = Tip::new("Not given").text(text).show(entry).clicked();
    (clicked && !is_it).then_some(None)
}

/// The column `name` of the table at `path`, or of the chart's own: `drop of runs/cold`.
fn of_table(name: &str, path: Option<&str>) -> String {
    path.map_or_else(|| name.to_owned(), |path| format!("{name} of {}", table_name(path)))
}

/// What the column that `value` names is called.
fn called(value: &Value) -> Option<String> {
    Some(of_table(column_of(value)?, table_of(value)))
}

/// Has the `name` in `map`, a curve or a group, go along as another column takes the place of the one it was named after. A
/// name the person gave stays.
fn renamed(map: &mut Map<String, Value>, before: Option<&Value>, after: Option<&Value>) {
    let (Some(before), Some(after)) = (before.and_then(called), after.and_then(called)) else {
        return;
    };
    if let Some(name) = map.get_mut("name").filter(|name| name.as_str() == Some(before.as_str())) {
        *name = json!(after);
    }
}

/// Why `column` cannot be given for `field`.
fn unfit(field: &Field, column: &Column) -> Option<String> {
    if !column.is_number() {
        return Some("it holds no numbers.".to_owned());
    }
    let unit = column.unit.symbol();
    if field.takes_unit(unit) {
        return None;
    }
    Some(match field.unit() {
        FieldUnit::Of(own) => format!("its unit {} is none of {own}.", shown_name(unit)),
        FieldUnit::None | FieldUnit::OfValues => format!("this takes plain numbers, and its unit is {}.", shown_name(unit)),
    })
}

/// The switch that turns the values of a column round: which way a current or an imaginary part counts differs.
fn turned(ui: &mut Ui, title: &str, value: &mut Option<Value>) {
    let Some(name) = value.as_ref().and_then(column_of).map(str::to_owned) else {
        return;
    };
    let times = value.as_ref().and_then(|value| value.get("times")).and_then(Value::as_f64);
    let mut is_turned = times == Some(-1.0);
    let heard = format!("Turn {title} round");
    let switch = ui.checkbox(&mut is_turned, "\u{d7} \u{2212}1");
    switch.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, is_turned, heard.as_str()));
    if Tip::new(heard.as_str())
        .text("Multiplies its values by \u{2212}1, for a table that counts the other way.")
        .show(switch)
        .changed()
    {
        // the table and the unit that stand beside the column stay
        let mut input = match value.take() {
            Some(Value::Object(input)) => input,
            _ => Map::from_iter([("column".to_owned(), json!(name))]),
        };
        if is_turned {
            input.insert("times".to_owned(), json!(-1));
        } else {
            input.remove("times");
        }
        *value = Some(if input.len() == 1 { json!(name) } else { Value::Object(input) });
    }
}

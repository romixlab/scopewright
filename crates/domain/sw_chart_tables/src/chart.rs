//! What a chart of a table shows: a document whose columns lie in the table.

use crate::names::{Likeness, likeness, plain};
use crate::network;
use crate::offers::{WAVENUMBERS, is_across};
use crate::roles::{chosen, is_column, needed, numbers};
use crate::{Tables, stored};
use eventfull_dataset::{Column, ConditionValue, Conditions, Role, TableSource};
use eventfull_store::Store;
use serde_json::{Map, Value, json};
use std::fmt;
use std::sync::Arc;
use ve_chart_doc::{DocError, Document, Field, FieldUnit, FileError, Kind, Made, NoFiles, Takes};

/// The longest document of a chart that is saved with a tile, in bytes.
pub const CHART_JSON_MAX: usize = 64 * 1024;

/// The kind of the tile that shows a table or a grid of a project, in a layout.
pub const ENTRY_VIEW: &str = "data-entry";

/// The most curves or groups that a new chart begins with; a person adds others.
const FIRST_MAX: usize = 12;

/// 0 degrees Celsius in kelvins.
const CELSIUS_ZERO: f64 = 273.15;

/// Why a text is no chart of a table.
#[derive(Debug)]
pub enum NotAChart {
    /// It is longer than [CHART_JSON_MAX].
    TooLong,
    /// It is no JSON object.
    Json(serde_json::Error),
    /// It is no document of a chart: the field at fault, and why.
    Document(DocError),
}

impl fmt::Display for NotAChart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "it is longer than {} KiB", CHART_JSON_MAX / 1024),
            Self::Json(error) => write!(f, "it is no JSON object: {error}"),
            Self::Document(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for NotAChart {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::TooLong => None,
            Self::Json(error) => Some(error),
            Self::Document(error) => Some(error),
        }
    }
}

/// What a chart of a table shows: its kind, a column for each role, its settings.
///
/// It is a document of `ve_chart_doc` with `"data": {"table": path}`. What a person or an agent wrote into it beside that,
/// such as `look`, stays.
#[derive(Debug, Clone)]
pub struct TableChart {
    kind: &'static Kind,
    document: Map<String, Value>,
}

impl PartialEq for TableChart {
    fn eq(&self, other: &Self) -> bool {
        self.document == other.document
    }
}

impl TableChart {
    /// A chart of `kind` of the table `source` at `path`: the columns that fit its roles best, and the settings that the
    /// conditions of the table tell.
    pub fn first(kind: &'static Kind, path: &str, source: &dyn TableSource) -> Self {
        let mut input = Map::new();
        match kind.name {
            "spectrum" => spectrum(&mut input, source),
            "groups" => groups(&mut input, source),
            _ if network::is_of_network(kind) => network::inputs(&mut input, kind, source),
            _ => columns(&mut input, kind, source),
        }
        let is_open = |field: &Field| network::is_of_table(kind, field) && !input.contains_key(field.name());
        for field in kind.fields().filter(is_open).collect::<Vec<_>>() {
            if let Some(value) = condition(&field, source.conditions()) {
                input.insert(field.name().to_owned(), value);
            }
        }
        let document = [
            ("chart", json!(ve_chart_doc::VERSION)),
            ("kind", json!(kind.name)),
            ("data", json!({ "table": path })),
            ("input", Value::Object(input)),
        ];
        let document = document.into_iter().map(|(name, value)| (name.to_owned(), value)).collect();
        Self { kind, document }
    }

    /// Reads what [Self::json] wrote, or an agent.
    ///
    /// # Errors
    ///
    /// Where it is no document of a chart. Its inputs are checked when it is made.
    ///
    /// # Panics
    ///
    /// Never: a document is only read with a kind that there is.
    pub fn read(json: &str) -> Result<Self, NotAChart> {
        if json.len() > CHART_JSON_MAX {
            return Err(NotAChart::TooLong);
        }
        let document: Map<String, Value> = serde_json::from_str(json).map_err(NotAChart::Json)?;
        Document::read(json).map_err(NotAChart::Document)?;
        let kind = document.get("kind").and_then(Value::as_str).and_then(Kind::named);
        let kind = kind.expect("the document was read, so its kind is known");
        Ok(Self { kind, document })
    }

    /// It as a JSON document.
    pub fn json(&self) -> String {
        self.document().to_string()
    }

    /// It as the value that [Self::json] writes.
    pub fn document(&self) -> Value {
        Value::Object(self.document.clone())
    }

    /// The same chart of the table at `path`.
    #[must_use]
    pub fn of_table(mut self, path: &str) -> Self {
        self.document.insert("data".to_owned(), json!({ "table": path }));
        self
    }

    /// The path of its table; `None` where the document has its numbers some other way.
    pub fn table(&self) -> Option<&str> {
        self.document.get("data")?.get("table")?.as_str()
    }

    /// The other tables that its inputs take columns of, each once.
    pub fn other_tables(&self) -> Vec<&str> {
        let mut found = Vec::new();
        for value in self.input().into_iter().flat_map(Map::values) {
            named(value, 0, &mut found);
        }
        found.retain(|path| Some(*path) != self.table());
        found
    }

    /// Its kind.
    pub fn kind(&self) -> &'static Kind {
        self.kind
    }

    /// Its inputs, by the names of [Kind::fields].
    pub fn input(&self) -> Option<&Map<String, Value>> {
        self.document.get("input").and_then(Value::as_object)
    }

    /// Its inputs, to change them.
    ///
    /// # Panics
    ///
    /// Never: inputs that are no object are replaced by an empty one.
    pub fn input_mut(&mut self) -> &mut Map<String, Value> {
        let input = self.document.entry("input").or_insert_with(|| Value::Object(Map::new()));
        if !input.is_object() {
            *input = Value::Object(Map::new());
        }
        input.as_object_mut().expect("it was made an object")
    }

    /// The inputs that a chart of a table has: those of its kind but for what only a file gives.
    pub fn fields(&self) -> impl Iterator<Item = Field> + use<> {
        let kind = self.kind;
        kind.fields().filter(move |field| network::is_of_table(kind, field))
    }

    /// Whether there is no chart without `field`, one of [Self::fields].
    pub fn needs(&self, field: &Field) -> bool {
        field.is_required() || network::is_needed(self.kind, field)
    }

    /// The inputs without which there is no chart and that are not given yet: a scan rate, a missing column.
    pub fn missing(&self) -> Vec<Field> {
        let is_given = |field: &Field| self.input().and_then(|input| input.get(field.name())).is_some_and(|value| !value.is_null());
        self.fields().filter(|field| self.needs(field) && !is_given(field)).collect()
    }

    /// Makes the chart from `source`, its table, and from the other tables it names, which `others` finds. It reads the
    /// disk and computes, so not in a frame.
    ///
    /// # Errors
    ///
    /// The field at fault, and why.
    pub fn make(
        &self,
        source: &Arc<dyn TableSource>,
        others: impl Fn(&str) -> Result<Arc<dyn TableSource>, FileError>,
    ) -> Result<Made, DocError> {
        let own = self.table();
        self.made_of(|path: &str| if Some(path) == own { Ok(Arc::clone(source)) } else { others(path) })
    }

    /// Makes the chart from the tables of `store`. It reads the disk and computes, so not in a frame.
    ///
    /// # Errors
    ///
    /// The field at fault, and why.
    pub fn make_in(&self, store: &Store) -> Result<Made, DocError> {
        self.made_of(|path: &str| stored(store, path))
    }

    fn made_of(&self, find: impl Fn(&str) -> Result<Arc<dyn TableSource>, FileError>) -> Result<Made, DocError> {
        Document::read(&self.json())?.make(&Tables { find, files: NoFiles })
    }
}

/// How deep the inputs of a chart are looked through: no kind has a column deeper.
const DEPTH_MAX: usize = 8;

/// Adds the tables that `value`, an input, names to `found`.
fn named<'v>(value: &'v Value, depth: usize, found: &mut Vec<&'v str>) {
    if depth > DEPTH_MAX {
        return;
    }
    match value {
        Value::Array(entries) => entries.iter().for_each(|entry| named(entry, depth + 1, found)),
        Value::Object(fields) => match table_of(value) {
            Some(path) if !found.contains(&path) => found.push(path),
            Some(_) => {}
            None => fields.values().for_each(|field| named(field, depth + 1, found)),
        },
        _ => {}
    }
}

/// The column that `input` names.
pub fn column_of(input: &Value) -> Option<&str> {
    input.as_str().or_else(|| input.get("column")?.as_str())
}

/// The table whose column `input` names, where it is another one than that of the chart.
pub fn table_of(input: &Value) -> Option<&str> {
    input.get("column")?;
    input.get("table")?.as_str()
}

/// The input that names `column` of the table at `table`, or of the chart's own; one called `-Z''` is turned round where
/// the field counts the other way.
pub fn column_input(field: &Field, column: &Column, table: Option<&str>) -> Value {
    let is_turned = field.name() == "imaginary" && column.name.trim_start().starts_with(['-', '\u{2212}']);
    if !is_turned && table.is_none() {
        return json!(column.name);
    }
    let mut input = Map::from_iter([("column".to_owned(), json!(column.name))]);
    if let Some(table) = table {
        input.insert("table".to_owned(), json!(table));
    }
    if is_turned {
        input.insert("times".to_owned(), json!(-1));
    }
    Value::Object(input)
}

/// The columns of `kind`: those it needs, how far they may be off, and others that have the very name of a field.
fn columns(input: &mut Map<String, Value>, kind: &Kind, source: &dyn TableSource) {
    let all = source.columns();
    let needed = needed(kind, all);
    for (field, column) in &needed {
        if let Some(column) = column {
            input.insert(field.name().to_owned(), column_input(field, column, None));
        }
    }
    let is_free = |column: &&Column| needed.iter().all(|(_, taken)| taken.is_none_or(|taken| taken.name != column.name));
    for field in kind.fields().filter(|field| !field.is_required() && is_column(field)) {
        let own = numbers(all)
            .filter(is_free)
            .find(|column| likeness(&column.name, &field) >= Likeness::Word && field.takes_unit(column.unit.symbol()));
        if let Some(column) = own {
            input.insert(field.name().to_owned(), column_input(&field, column, None));
        }
    }
    // only a fit has a field for them
    let up = needed.iter().find(|(field, _)| field.name() == "y").and_then(|(_, column)| *column);
    let errors = up.and_then(|up| all.error_of(&up.name)).and_then(|at| all.get(at).ok());
    if let Some(errors) = errors.filter(|_| kind.fields().any(|field| field.name() == "errors")) {
        input.insert("errors".to_owned(), json!(errors.name));
    }
}

/// A curve for each measured column over the one of wavelengths or wavenumbers, and the technique where the unit across
/// tells it.
fn spectrum(input: &mut Map<String, Value>, source: &dyn TableSource) {
    let all = source.columns();
    let across: Vec<&Column> = numbers(all).filter(|column| is_across(column.unit.symbol())).collect();
    // one with a unit says more than one without
    let told = across.iter().filter(|column| !column.unit.is_none());
    let set = told.clone().find(|column| column.role == Role::Independent);
    let Some(x) = set.or_else(|| told.clone().next()).or(across.first()) else {
        return;
    };
    let curves = numbers(all).filter(|column| column.name != x.name).take(FIRST_MAX);
    let curves: Vec<Value> = curves.map(|y| json!({ "name": y.name, "x": x.name, "y": y.name })).collect();
    input.insert("curves".to_owned(), Value::Array(curves));
    let is_shift = ["raman", "shift"].iter().any(|word| plain(&x.name).contains(word));
    let technique = match x.unit.symbol() {
        "" => None,
        unit if WAVENUMBERS.contains(&unit) => Some(if is_shift { "raman" } else { "infrared" }),
        _ => Some("uv-vis"),
    };
    if let Some(technique) = technique {
        input.insert("technique".to_owned(), json!(technique));
    }
}

/// A group for each measured column whose unit goes with that of the first one.
fn groups(input: &mut Map<String, Value>, source: &dyn TableSource) {
    let measured = || numbers(source.columns()).filter(|column| column.role != Role::Independent);
    let Some(first) = measured().next().or_else(|| numbers(source.columns()).next()) else {
        return;
    };
    let alike = measured().filter(|column| column.unit.factor_to(&first.unit).is_some());
    let mut groups: Vec<Value> = alike.take(FIRST_MAX).map(|column| json!({ "name": column.name, "values": column.name })).collect();
    if groups.is_empty() {
        groups.push(json!({ "name": first.name, "values": first.name }));
    }
    input.insert("groups".to_owned(), Value::Array(groups));
}

/// What `conditions` say of `field`: `scan rate = 50 mV/s` is the rate of a voltammogram.
fn condition(field: &Field, conditions: &Conditions) -> Option<Value> {
    let known = conditions.iter().filter(|condition| likeness(&condition.name, field) >= Likeness::Word);
    let value = known.max_by_key(|condition| likeness(&condition.name, field)).map(|condition| &condition.value)?;
    match (field.takes(), value) {
        (Takes::Number, ConditionValue::Number { value, unit }) => {
            let unit = unit.symbol();
            if field.unit() == FieldUnit::Of("K") && unit == "\u{b0}C" {
                return Some(json!(value + CELSIUS_ZERO));
            }
            if unit.is_empty() {
                return Some(json!(value));
            }
            field.takes_unit(unit).then(|| json!(format!("{value} {unit}")))
        }
        (Takes::Text, ConditionValue::Text(text)) => Some(json!(text)),
        (Takes::Choice(choices), ConditionValue::Text(text)) => {
            let choice = choices.iter().find(|choice| plain(choice.name) == plain(text))?;
            Some(json!(choice.name))
        }
        _ => None,
    }
}

//! What a script writes for columns, cells, conditions and plots, as the commands of `data` take it, and cells as it reads
//! them.

use super::text;
use crate::value::{from_script, number_in, quantity};
use crate::waits::{Fields, field, map, time};
use rhai::{Dynamic, Map};
use sw_script::Value;
use sw_script::decimal::{finite, number_of};
use ww_quantity::{DynQuantity, float_number, whole_number};

/// What a column of a script may say of itself.
const FIELDS: [&str; 4] = ["name", "unit", "kind", "role"];

/// What the cells of a column are.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Number,
    Date,
    Time,
    Text,
}

/// A column of a table that a script makes.
pub struct Column {
    /// Its name.
    pub name: String,
    /// The symbol of its unit; empty for none.
    pub unit: String,
    kind: Kind,
    /// Whether scripts can write quantities in its unit; the numbers of another one are plain.
    is_quantity: bool,
}

/// The kind that `given` names, and whether there is one.
fn kind(given: &Value) -> Result<Kind, String> {
    match given {
        Value::Text(name) => match name.as_str() {
            "Number" => return Ok(Kind::Number),
            "Date" => return Ok(Kind::Date),
            "Time" => return Ok(Kind::Time),
            "Text" => return Ok(Kind::Text),
            _ => {}
        },
        Value::Map(fields) if field(fields, "Choice").is_some() => return Ok(Kind::Text),
        _ => {}
    }
    Err("`kind` is \"Number\", \"Date\", \"Time\", \"Text\" or #{ Choice: [\"pass\", \"fail\"] }".to_owned())
}

/// The text of the field `name` of the column `fields`; empty when it is not there.
fn said(fields: &Fields, name: &str) -> Result<String, String> {
    match field(fields, name) {
        None | Some(Value::Unit) => Ok(String::new()),
        Some(Value::Text(text)) => Ok(text.clone()),
        Some(_) => Err(format!("`{name}` of a column is a text")),
    }
}

/// The columns a script gave, and the same as `data.create` takes them.
///
/// Without a `role`, the first column of numbers, dates or times is the one that was set, the other numbers were measured,
/// and the rest are labels.
pub fn columns(given: Value) -> Result<(Vec<Column>, Value), String> {
    let wrong = || "the columns are a list of maps: [#{ name: \"load\", unit: \"A\" }, #{ name: \"efficiency\", unit: \"%\" }]".to_owned();
    let Value::List(given) = given else { return Err(wrong()) };
    let mut columns = Vec::with_capacity(given.len());
    let mut sent = Vec::with_capacity(given.len());
    for one in given {
        let Value::Map(fields) = one else { return Err(wrong()) };
        let has_first = columns.iter().any(|column: &Column| column.kind != Kind::Text);
        let (column, new) = column(&fields, has_first)?;
        columns.push(column);
        sent.push(new);
    }
    Ok((columns, Value::List(sent)))
}

/// The column that `fields` describe, and the same as `data.create` takes it; `has_first` when one before it may be what
/// was set.
fn column(fields: &Fields, has_first: bool) -> Result<(Column, Value), String> {
    if let Some((name, _)) = fields.iter().find(|(name, _)| !FIELDS.contains(&name.as_str())) {
        return Err(format!("a column has no `{name}`, it has: {}", FIELDS.join(", ")));
    }
    let (name, unit) = (said(fields, "name")?, said(fields, "unit")?);
    if name.is_empty() {
        return Err("each column has a `name`".to_owned());
    }
    let shown = field(fields, "kind").cloned().unwrap_or_else(|| text("Number"));
    let kind = kind(&shown).map_err(|why| format!("column `{name}`: {why}"))?;
    let role = field(fields, "role").cloned().unwrap_or_else(|| text(role(kind, has_first)));
    let new = map([("name", text(&name)), ("unit", text(&unit)), ("kind", shown), ("role", role)]);
    let is_quantity = !unit.is_empty() && quantity(&format!("1 {unit}")).is_ok();
    Ok((Column { name, unit, kind, is_quantity }, new))
}

/// The role of a column of `kind` that says none.
const fn role(kind: Kind, has_first: bool) -> &'static str {
    match kind {
        Kind::Text => "Label",
        _ if !has_first => "Independent",
        Kind::Number => "Measured",
        Kind::Date | Kind::Time => "Label",
    }
}

/// `number` as a plain number.
fn plain(number: &Value) -> Option<f64> {
    match number {
        Value::Integer(number) => Some(whole_number(i128::from(*number)).to_f64()),
        Value::Float(number) => Some(*number),
        _ => None,
    }
}

impl Column {
    /// `given` as a number in the unit of this column.
    fn number(&self, given: &Value) -> Result<f64, String> {
        let unit = &self.unit;
        if !self.is_quantity {
            let number = plain(given).ok_or_else(|| "it takes a plain number".to_owned())?;
            return finite(number);
        }
        match given {
            Value::Quantity(given) => number_in(given, unit),
            // the quantities in an answer of a command are texts
            Value::Text(given) => number_in(&quantity(given)?, unit),
            Value::Integer(_) | Value::Float(_) => Err(format!("it is in {unit}: write the number with its unit, `q(\"5 {unit}\")`")),
            _ => Err(format!("it takes a quantity in {unit}")),
        }
    }

    /// `given` as a cell of this column.
    fn cell(&self, given: &Dynamic) -> Result<Value, String> {
        let given = from_script(given)?;
        let cell = match (self.kind, given) {
            (_, Value::Unit) => return Ok(text("Missing")),
            (Kind::Number, given) => ("Number", Value::Float(self.number(&given)?)),
            (Kind::Text, given @ Value::Text(_)) => ("Text", given),
            (Kind::Text, _) => return Err("it takes a text".to_owned()),
            (Kind::Date, given @ Value::Text(_)) => ("Date", given),
            (Kind::Date, _) => return Err("it takes a date as a text".to_owned()),
            (Kind::Time, given) => {
                let at = time(&given).ok_or_else(|| "it takes a time of the timeline, such as `now()`".to_owned())?;
                ("Time", Value::Time(at))
            }
        };
        Ok(map([cell]))
    }

    /// [Self::cell], with the name of the column in an error.
    fn named_cell(&self, given: &Dynamic) -> Result<Value, String> {
        self.cell(given).map_err(|why| format!("column `{}`: {why}", self.name))
    }
}

/// A row of `cells`, one for each of `columns` in its order.
pub fn in_order(columns: &[Column], cells: &[Dynamic]) -> Result<Value, String> {
    if cells.len() != columns.len() {
        let names: Vec<_> = columns.iter().map(|column| column.name.as_str()).collect();
        return Err(format!("it has {} cells ({}), not {}", columns.len(), names.join(", "), cells.len()));
    }
    let cells = columns.iter().zip(cells).map(|(column, cell)| column.named_cell(cell));
    Ok(map([("cells", Value::List(cells.collect::<Result<_, _>>()?))]))
}

/// A row of `cells` by the names of `columns`; one that is not given is missing.
pub fn by_name(columns: &[Column], cells: &Map) -> Result<Value, String> {
    if let Some(name) = cells.keys().find(|name| columns.iter().all(|column| column.name != name.as_str())) {
        return Err(format!("there is no column `{name}`"));
    }
    let cell = |column: &Column| match cells.get(column.name.as_str()) {
        Some(cell) => column.named_cell(cell),
        None => Ok(text("Missing")),
    };
    Ok(map([("cells", Value::List(columns.iter().map(cell).collect::<Result<_, _>>()?))]))
}

/// The cell `cell` of an answer as the script gets it: `()` for a missing one, a number as a quantity in the unit of `one`.
pub fn to_value(cell: &Value, one: Option<&DynQuantity>) -> Dynamic {
    let Value::Map(fields) = cell else { return Dynamic::UNIT };
    match fields.first() {
        Some((kind, value)) if kind == "Number" => match (plain(value), one) {
            (Some(number), Some(one)) => {
                let mut quantity = one.clone();
                quantity.value = float_number(number);
                Dynamic::from(quantity)
            }
            (Some(number), None) => number.into(),
            (None, _) => Dynamic::UNIT,
        },
        Some((kind, value)) if kind == "Time" => time(value).map_or(Dynamic::UNIT, Dynamic::from),
        Some((_, value)) => crate::value::to_script(value.clone()),
        None => Dynamic::UNIT,
    }
}

/// What a condition says that is `given`.
pub fn condition(given: Value) -> Result<Value, String> {
    let number = |value: f64, unit: &str| map([("Number", map([("value", Value::Float(value)), ("unit", text(unit))]))]);
    match given {
        Value::Quantity(given) => Ok(number(number_of(&given)?, &given.symbol())),
        given @ Value::Text(_) => Ok(map([("Text", given)])),
        given => match plain(&given) {
            Some(value) => Ok(number(finite(value)?, "")),
            None => Err("it takes a quantity, a number or a text".to_owned()),
        },
    }
}

/// The plot of `curves` over the column `across`, over the rows without one. A curve in another unit than the first stands
/// on the axis at the right.
pub fn plot(columns: &[Column], across: Option<&str>, curves: &[String]) -> Result<Value, String> {
    let known = |name: &str| {
        let column = columns.iter().find(|column| column.name == name);
        column.ok_or_else(|| format!("there is no column `{name}` to plot"))
    };
    let first = curves.first().ok_or_else(|| "a plot has at least one curve".to_owned())?;
    let left = &known(first)?.unit;
    let curve = |name: &String| {
        let side = if known(name)?.unit == *left { "Left" } else { "Right" };
        Ok(map([("column", text(name)), ("side", text(side)), ("look", text("LineAndPoints"))]))
    };
    let across = match across {
        Some(name) => map([("Column", text(&known(name)?.name))]),
        None => text("Rows"),
    };
    let axis = || map([("scale", text("Linear")), ("range", Value::Unit)]);
    Ok(map([
        ("across", across),
        ("curves", Value::List(curves.iter().map(curve).collect::<Result<_, String>>()?)),
        ("bottom", axis()),
        ("left", axis()),
        ("right", axis()),
        ("overlay", Value::List(Vec::new())),
    ]))
}

//! A look (SCR-12): `fn show(item)` gets one item and gives a map that says how it is shown, `fn summary(items, count)` gives
//! what the card of a group says.
//!
//! A call sees nothing of another one: there is no `this`. What the map holds is checked name by name, so that a wrong word
//! is told to who writes the script, and not left out in silence.

use crate::functions::{Functions, GoOn};
use crate::value::{from_script, to_script};
use eventfull_show_api::{
    Colour, DETAILS_MAX, DetailRowOwned, SUMMARY_ROWS_MAX, Severity, ShownBatchOwned, ShownItemOwned, ShownValueOwned, SummaryOwned,
};
use rhai::{Array, Dynamic, INT, Map};
use sw_script::decimal::written;
use sw_script::{Fault, FaultKind, Limits, Look, Steps, Value};
use ww_si::Count;
use ww_si::units::Item;

/// The function a look has.
pub const SHOW: &str = "show";
/// What the text of one without it is told.
pub const NO_SHOW: &str = "a look has a function `show(item)`";
/// The function it may have.
const SUMMARY: &str = "summary";
/// The names of what [SHOW] gives.
const NAMES: &str = "label, short, colour, severity, row, value and details";
const ITEM_TOO_LONG: &str = "one item took too many steps to show";
const SUMMARY_TOO_LONG: &str = "the summary of a group took too many steps";

/// A look, compiled.
struct Scripted {
    functions: Functions,
    /// The steps of a summary that an item does not have.
    kept: Steps,
}

/// The look `text`, which runs while `go` says to go on.
pub fn look(text: &str, limits: &Limits, go: &GoOn) -> Result<Box<dyn Look>, Fault> {
    let (item, summary) = (limits.of_a_look(), limits.of_a_summary());
    let functions = Functions::new(text, &summary, go, |_| {})?;
    functions.need(SHOW, NO_SHOW)?;
    let kept = Steps::new(summary.steps_max.get().saturating_sub(item.steps_max.get()));
    Ok(Box::new(Scripted { functions, kept }))
}

impl Scripted {
    fn show_one(&self, item: Value) -> Result<ShownItemOwned, Fault> {
        let meter = self.functions.meter();
        meter.begin();
        // one meter counts both functions, and an item has fewer steps; when it says to end, the call ends at its first step
        let _is_on = meter.spend(self.kept);
        let shown = self.functions.call_on(SHOW, None, vec![to_script(item)], ITEM_TOO_LONG)?;
        shown_item(&shown).map_err(|why| wrong(SHOW, &why))
    }
}

impl Look for Scripted {
    fn show(&mut self, items: Vec<Value>) -> Result<ShownBatchOwned, Fault> {
        let items = items.into_iter().map(|item| self.show_one(item)).collect::<Result<_, _>>()?;
        Ok(ShownBatchOwned { items })
    }

    fn summary(&mut self, first: Vec<Value>, count: Count<Item, u64>) -> Result<SummaryOwned, Fault> {
        let count = INT::try_from(count.get()).unwrap_or(INT::MAX);
        let args = vec![to_script(Value::List(first)), count.into()];
        let made = self.functions.call(SUMMARY, None, args, SUMMARY_TOO_LONG)?;
        let rows = rows(&made, SUMMARY_ROWS_MAX).map_err(|why| wrong(SUMMARY, &why))?;
        Ok(SummaryOwned { rows })
    }
}

/// The function `name` gave what no lane can show.
fn wrong(name: &str, why: &str) -> Fault {
    Fault {
        kind: FaultKind::Script,
        at: None,
        message: format!("`{name}` gave {why}"),
    }
}

/// The item that `made`, what [SHOW] gave, describes.
fn shown_item(made: &Dynamic) -> Result<ShownItemOwned, String> {
    let fields = made.read_lock::<Map>().ok_or_else(|| format!("no map with {NAMES}"))?;
    let mut item = ShownItemOwned::of("");
    // a name with `()` is one that is left out
    for (name, value) in fields.iter().filter(|(_, value)| !value.is_unit()) {
        let is_known = words(&mut item, name, value)? || mark(&mut item, name, value)? || figures(&mut item, name, value)?;
        if !is_known {
            return Err(format!("`{name}`, which says nothing here: it takes {NAMES}"));
        }
    }
    let has_label = fields.get("label").is_some_and(|label| !label.is_unit());
    if has_label { Ok(item) } else { Err("no `label`".to_owned()) }
}

/// Takes `value` when `name` is one of the texts a lane writes for `item`; whether it is.
fn words(item: &mut ShownItemOwned, name: &str, value: &Dynamic) -> Result<bool, String> {
    match name {
        "label" => item.label = text(name, value)?,
        "short" => item.short = text(name, value)?,
        "row" => item.row = Some(text(name, value)?),
        _ => return Ok(false),
    }
    Ok(true)
}

/// Takes `value` when `name` is one of what sets `item` apart from others; whether it is.
fn mark(item: &mut ShownItemOwned, name: &str, value: &Dynamic) -> Result<bool, String> {
    match name {
        "colour" => item.colour = Some(colour(&text(name, value)?)?),
        "severity" => item.severity = severity(&text(name, value)?)?,
        _ => return Ok(false),
    }
    Ok(true)
}

/// Takes `value` when `name` is the number `item` stands for or the rows of its card; whether it is.
fn figures(item: &mut ShownItemOwned, name: &str, value: &Dynamic) -> Result<bool, String> {
    match name {
        "value" => item.value = Some(number(value)?),
        "details" => item.details = rows(value, DETAILS_MAX)?,
        _ => return Ok(false),
    }
    Ok(true)
}

fn text(name: &str, value: &Dynamic) -> Result<String, String> {
    let text = value.read_lock::<rhai::ImmutableString>().map(|text| text.to_string());
    text.ok_or_else(|| format!("a `{name}` that is no text"))
}

fn colour(name: &str) -> Result<Colour, String> {
    Colour::of_name(name).ok_or_else(|| {
        let known: Vec<_> = Colour::ALL.into_iter().filter_map(Colour::name).collect();
        format!("the colour `{name}`, which is none of the theme: {}", known.join(", "))
    })
}

fn severity(name: &str) -> Result<Severity, String> {
    match name {
        "normal" => Ok(Severity::Normal),
        "warning" => Ok(Severity::Warning),
        "error" => Ok(Severity::Error),
        other => Err(format!("the severity `{other}`: it is normal, warning or error")),
    }
}

/// The number an item stands for.
fn number(value: &Dynamic) -> Result<ShownValueOwned, String> {
    let plain = |number| ShownValueOwned { number, unit: String::new() };
    match from_script(value)? {
        // a lane draws it, so the nearest number does
        Value::Integer(value) => Ok(plain(value as f64)),
        Value::Float(value) => Ok(plain(value)),
        Value::Quantity(quantity) => Ok(ShownValueOwned { number: quantity.to_f64(), unit: quantity.symbol() }),
        _ => Err("a `value` that is no number and no quantity".to_owned()),
    }
}

/// The rows of a card: a list of pairs, as a map of the language does not keep the order its names were written in.
fn rows(made: &Dynamic, max: usize) -> Result<Vec<DetailRowOwned>, String> {
    if made.is_unit() {
        return Ok(Vec::new());
    }
    let pairs = made.read_lock::<Array>().ok_or("rows that are no list of `[name, value]`")?;
    if pairs.len() > max {
        return Err(format!("{} rows, and a card has at most {max}", pairs.len()));
    }
    pairs.iter().map(row).collect()
}

fn row(pair: &Dynamic) -> Result<DetailRowOwned, String> {
    let pair = pair.read_lock::<Array>();
    let Some([name, value]) = pair.as_deref().map(Vec::as_slice) else {
        return Err("a row that is no `[name, value]`".to_owned());
    };
    let name = text("name", name)?;
    let (value, unit) = match from_script(value)? {
        Value::Unit => (String::new(), String::new()),
        Value::Flag(flag) => (if flag { "yes" } else { "no" }.to_owned(), String::new()),
        Value::Integer(value) => (value.to_string(), String::new()),
        Value::Float(value) => (value.to_string(), String::new()),
        Value::Text(text) => (text, String::new()),
        Value::Quantity(quantity) => number_and_unit(written(&quantity), quantity.symbol()),
        Value::Bytes(_) | Value::List(_) | Value::Map(_) | Value::Time(_) => {
            return Err(format!(
                "the row `{name}` with a value that is no text, number, quantity or flag: `hex(data)` writes bytes"
            ));
        }
    };
    Ok(DetailRowOwned { name, value, unit })
}

/// The number of a quantity written as `all`, and its `unit`, which has a column of its own. All of it is the number where
/// it does not end in its unit.
fn number_and_unit(all: String, unit: String) -> (String, String) {
    match all.strip_suffix(unit.as_str()) {
        Some(number) if !unit.is_empty() => (number.trim_end().to_owned(), unit),
        _ => (all, String::new()),
    }
}

//! Tables a script writes and reads in a few words (DATA-9): `data.table(name, columns)`, then `row(..)`.
//!
//! All of it is made of the commands of the area `data`, so the gate rules each as any other call of the script. What the
//! script left open is ended after its `on_end`, also after an error and a stop: the rows that came stay.

pub mod cells;
pub mod recipe;

use crate::engine::{Failed, fail};
use crate::node::{Node, Reach};
use crate::value::{from_script, quantity, to_script};
use crate::waits::{Fields, field, map};
use cells::{Column, columns};
use rhai::{Array, Dynamic, Engine, INT, ImmutableString, Map, NativeCallContext, Position};
use std::any::TypeId;
use std::sync::{Arc, Mutex, PoisonError};
use sw_script::Value;

/// The area these functions are in.
const AREA: &str = "data";
/// Makes a table; the check of a text knows these names too.
pub const TABLE: &str = "data.table";
/// Reads a column of any table.
pub const COLUMN: &str = "data.column";
/// Lists the tables.
pub const TABLES: &str = "data.tables";
/// Runs a recipe and waits for its result.
pub const RUN_RECIPE: &str = "data.run_recipe";
/// Runs a recipe on many tables and waits for the summary.
pub const RUN_ON_EACH: &str = "data.run_recipe_on_each";
/// Most arguments of one of them.
const WORD_ARGS_MAX: usize = 4;
/// Where tables lie.
const FOLDER: &str = "data/";
/// Most cells a row gives as arguments of their own; a wider one is a list or a map.
const ROW_ARGS_MAX: usize = 12;
/// Most rows of one `data.append`.
const ROWS_MAX: usize = 1_000;
/// Most tables and recipes a script has open at once.
const OPEN_MAX: usize = 256;
/// Most values read into one list: as many as a list of a script holds.
const VALUES_MAX: usize = 100_000;

/// What a script left open: tables without a `finish`, and recipes that run.
#[derive(Clone)]
pub struct Kept {
    reach: Reach,
    open: Arc<Mutex<Vec<Open>>>,
}

/// One thing a script opened.
#[derive(Clone, PartialEq)]
enum Open {
    /// The table at this path.
    Table(String),
    /// The job of a recipe.
    Job(Value),
}

impl Kept {
    /// Whether anything is open.
    pub fn is_open(&self) -> bool {
        !self.open.lock().unwrap_or_else(PoisonError::into_inner).is_empty()
    }

    /// Notes `open`; refused when the script has too many.
    fn opens(&self, open: Open, at: Position) -> Result<(), Failed> {
        let mut all = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if all.len() >= OPEN_MAX {
            return Err(fail(format!("a script has at most {OPEN_MAX} tables open: finish one first"), at));
        }
        all.push(open);
        Ok(())
    }

    /// Forgets `ended`; whether it was open.
    fn ends(&self, ended: &Open) -> bool {
        let mut all = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let count = all.len();
        all.retain(|open| open != ended);
        all.len() < count
    }

    /// Ends all that is open; the first error of it.
    pub fn end(&self) -> Result<(), Failed> {
        let all = std::mem::take(&mut *self.open.lock().unwrap_or_else(PoisonError::into_inner));
        let mut ended = Ok(());
        for open in all {
            let done = match open {
                Open::Table(path) => self.reach.call("data.finish", vec![("path", Value::Text(path))], Position::NONE),
                Open::Job(job) => self.reach.call("session.jobs.cancel", vec![("job", job)], Position::NONE),
            };
            ended = ended.and(done.map(|_| ()));
        }
        ended
    }
}

/// A table a script makes.
#[derive(Clone)]
pub struct Table(Arc<Made>);

struct Made {
    path: String,
    columns: Vec<Column>,
    /// How many rows it has.
    rows: Mutex<usize>,
    kept: Kept,
}

/// The path of the table `name`: `efficiency` lies at `data/efficiency`.
fn path_of(name: &str) -> String {
    if name.starts_with(FOLDER) {
        name.to_owned()
    } else {
        format!("{FOLDER}{name}")
    }
}

/// The path of the table that `given` is or names.
fn table_path(given: &Dynamic) -> Result<String, String> {
    if let Some(table) = given.read_lock::<Table>() {
        return Ok(table.0.path.clone());
    }
    let name = given.clone().into_immutable_string();
    let name = name.map_err(|other| format!("a table is named by a text, not by a {other}"))?;
    Ok(path_of(&name))
}

/// The entry at `path` of the project, as commands take it.
fn entry(path: &str) -> Value {
    map([("place", text("Project")), ("path", text(path))])
}

fn text(text: &str) -> Value {
    Value::Text(text.to_owned())
}

/// The fields of the options `given`, `()` for none; only those of `known`.
fn options(given: &Dynamic, known: &[&str]) -> Result<Fields, String> {
    match from_script(given)? {
        Value::Unit => Ok(Vec::new()),
        Value::Map(fields) => match fields.iter().find(|(name, _)| !known.contains(&name.as_str())) {
            Some((name, _)) => Err(format!("there is no option `{name}`, there are: {}", known.join(", "))),
            None => Ok(fields),
        },
        _ => Err(format!("the options are a map with any of: {}", known.join(", "))),
    }
}

/// The option `name` of `given`, else `default`.
fn option(given: &Fields, name: &str, default: Value) -> Value {
    field(given, name).cloned().unwrap_or(default)
}

/// `value` as a list; one of no items for anything else.
fn list(value: Option<&Value>) -> &[Value] {
    match value {
        Some(Value::List(items)) => items,
        _ => &[],
    }
}

/// The conditions `given` as a map of names with a text, a quantity or a number each.
fn conditions(given: Value) -> Result<Value, String> {
    let fields = match given {
        Value::Unit => Vec::new(),
        Value::Map(fields) => fields,
        _ => return Err("`conditions` is a map: #{ temperature: q(\"25 °C\"), board: \"B3\" }".to_owned()),
    };
    let one = |(name, value): (String, Value)| {
        let says = cells::condition(value).map_err(|why| format!("condition `{name}`: {why}"))?;
        Ok(map([("name", Value::Text(name)), ("says", says)]))
    };
    fields.into_iter().map(one).collect::<Result<_, String>>().map(Value::List)
}

impl Kept {
    /// `data.table(name, columns, options)`.
    fn table(&self, name: &Dynamic, given: &Dynamic, more: &Dynamic, at: Position) -> Result<Table, Failed> {
        let wrong = |why: String| fail(why, at);
        let path = table_path(name).map_err(wrong)?;
        let (columns, shape) = columns(from_script(given).map_err(wrong)?).map_err(wrong)?;
        let more = options(more, &["conditions", "note", "replace"]).map_err(wrong)?;
        let new = map([
            ("path", text(&path)),
            ("shape", map([("Table", map([("columns", shape)]))])),
            ("conditions", conditions(option(&more, "conditions", Value::Unit)).map_err(wrong)?),
            ("note", option(&more, "note", text(""))),
            ("replace", option(&more, "replace", Value::Flag(false))),
        ]);
        let open = Open::Table(path.clone());
        // before the call, so that none is made that nothing would finish
        self.opens(open.clone(), at)?;
        if let Err(error) = self.reach.call("data.create", vec![("new", new)], at) {
            self.ends(&open);
            return Err(error);
        }
        let made = Made { path, columns, rows: Mutex::new(0), kept: self.clone() };
        Ok(Table(Arc::new(made)))
    }

    /// `data.column(table, name)`.
    fn column(&self, table: &Dynamic, name: &Dynamic, at: Position) -> Result<Array, Failed> {
        let path = table_path(table).map_err(|why| fail(why, at))?;
        let name = name.clone().into_immutable_string();
        let name = name.map_err(|other| fail(format!("a column is named by a text, not by a {other}"), at))?;
        let unit = self.unit_of(&path, &name, at)?;
        self.values(&path, &name, &unit, at)
    }

    /// The unit of the column `name` of the table at `path`.
    fn unit_of(&self, path: &str, name: &str, at: Position) -> Result<String, Failed> {
        let mut from = Value::Unit;
        loop {
            let asked = vec![("at", entry(path)), ("from_column", from)];
            let Value::Map(page) = self.reach.call("data.describe", asked, at)? else {
                return Err(fail(format!("`{path}` is no table"), at));
            };
            for column in list(field(&page, "columns")) {
                let Value::Map(info) = column else { continue };
                if let Some(Value::Map(column)) = field(info, "column")
                    && field(column, "name") == Some(&text(name))
                {
                    let unit = field(column, "unit");
                    return Ok(if let Some(Value::Text(unit)) = unit {
                        unit.clone()
                    } else {
                        String::new()
                    });
                }
            }
            from = option(&page, "next", Value::Unit);
            if from == Value::Unit {
                return Err(fail(format!("`{path}` has no column `{name}`"), at));
            }
        }
    }

    /// The cells of the column `name`, whose numbers are in `unit`.
    fn values(&self, path: &str, name: &str, unit: &str, at: Position) -> Result<Array, Failed> {
        let one = quantity(&format!("1 {unit}")).ok().filter(|_| !unit.is_empty());
        let mut values = Array::new();
        let mut from = text("0 row");
        loop {
            let query = map([
                ("at", entry(path)),
                ("columns", Value::List(vec![text(name)])),
                ("from", from),
                ("to", Value::Unit),
                ("pick", text("Every")),
            ]);
            let Value::Map(page) = self.reach.call("data.rows", vec![("query", query)], at)? else {
                return Ok(values);
            };
            let rows = list(field(&page, "rows"));
            if values.len().saturating_add(rows.len()) > VALUES_MAX {
                let why = format!("the column has more than {VALUES_MAX} rows: read a part, or every nth, with `data.rows`");
                return Err(fail(why, at));
            }
            for row in rows {
                let cell = if let Value::Map(row) = row {
                    list(field(row, "cells")).first()
                } else {
                    None
                };
                values.push(cell.map_or(Dynamic::UNIT, |cell| cells::to_value(cell, one.as_ref())));
            }
            from = option(&page, "next", Value::Unit);
            if from == Value::Unit {
                return Ok(values);
            }
        }
    }

    /// `data.tables(under)`: the paths of the tables and grids of the project.
    fn tables(&self, under: Option<&Dynamic>, at: Position) -> Result<Array, Failed> {
        let under = under.map(table_path).transpose().map_err(|why| fail(why, at))?;
        let query = map([
            ("place", text("Project")),
            ("under", under.map_or(Value::Unit, Value::Text)),
            ("kind", text("Datasets")),
            ("text", Value::Unit),
            ("sort", text("Path")),
        ]);
        let mut paths = Array::new();
        let mut after = Value::Unit;
        loop {
            let asked = vec![("query", query.clone()), ("after", after)];
            let Value::Map(page) = self.reach.call("data.list", asked, at)? else {
                return Ok(paths);
            };
            for entry in list(field(&page, "entries")) {
                if let Value::Map(entry) = entry
                    && let Some(path) = field(entry, "path")
                {
                    paths.push(to_script(path.clone()));
                }
            }
            after = option(&page, "next", Value::Unit);
            if after == Value::Unit {
                return Ok(paths);
            }
            if paths.len() > VALUES_MAX {
                return Err(fail("the project has too many tables: name a folder", at));
            }
        }
    }

    /// The function `word` of the area with what is `given`.
    fn word(&self, word: &str, given: &[Dynamic], at: Position) -> Result<Dynamic, Failed> {
        let none = Dynamic::UNIT;
        match (word, given) {
            ("table", [name, columns]) => self.table(name, columns, &none, at).map(Dynamic::from),
            ("table", [name, columns, more]) => self.table(name, columns, more, at).map(Dynamic::from),
            ("column", [table, name]) => self.column(table, name, at).map(Dynamic::from_array),
            ("tables", []) => self.tables(None, at).map(Dynamic::from_array),
            ("tables", [under]) => self.tables(Some(under), at).map(Dynamic::from_array),
            ("run_recipe", [recipe, table, path]) => self.run_recipe((recipe, table, path), &none, at).map(Dynamic::from_array),
            ("run_recipe", [recipe, table, path, more]) => self.run_recipe((recipe, table, path), more, at).map(Dynamic::from_array),
            ("run_recipe_on_each", [recipe, tables, path]) => self.run_on_each((recipe, tables, path), &none, at),
            ("run_recipe_on_each", [recipe, tables, path, more]) => self.run_on_each((recipe, tables, path), more, at),
            _ => {
                let takes = WORDS.iter().find(|(name, _)| *name == word).map_or("", |(_, takes)| takes);
                Err(fail(format!("`{AREA}.{word}` takes {takes}, not {} arguments", given.len()), at))
            }
        }
    }
}

/// The functions of the area, and what each takes.
const WORDS: [(&str, &str); 5] = [
    ("table", "`(name, columns)` or `(name, columns, options)`"),
    ("column", "`(table, name)`"),
    ("tables", "`()` or `(folder)`"),
    ("run_recipe", "`(recipe, table, path)` or `(recipe, table, path, options)`"),
    ("run_recipe_on_each", "`(recipe, tables, path)` or `(recipe, tables, path, options)`"),
];

impl Table {
    /// Adds `rows`, each with its cells.
    fn add(&self, rows: Vec<Value>, at: Position) -> Result<(), Failed> {
        let made = &*self.0;
        let count = rows.len();
        let args = vec![
            ("path", text(&made.path)),
            ("at", Value::Unit),
            ("cells", map([("Rows", Value::List(rows))])),
        ];
        made.kept.reach.call("data.append", args, at)?;
        let mut rows = made.rows.lock().unwrap_or_else(PoisonError::into_inner);
        *rows = rows.saturating_add(count);
        Ok(())
    }

    /// `values` as a row: one cell each, or one list or map with all of them.
    fn cells(&self, values: &[Dynamic]) -> Result<Value, String> {
        let columns = &self.0.columns;
        if let [only] = values {
            if let Some(cells) = only.read_lock::<Array>() {
                return cells::in_order(columns, &cells);
            }
            if let Some(cells) = only.read_lock::<Map>() {
                return cells::by_name(columns, &cells);
            }
        }
        cells::in_order(columns, values)
    }

    fn row(&self, values: &[Dynamic], at: Position) -> Result<(), Failed> {
        let row = self.cells(values).map_err(|why| fail(format!("a row of `{}`: {why}", self.0.path), at))?;
        self.add(vec![row], at)
    }

    /// Adds `rows`, a list or a map each, in as few calls as they fit.
    fn rows(&self, rows: &[Dynamic], at: Position) -> Result<(), Failed> {
        // all are read first: a wrong one adds none
        let read = |(index, row): (usize, &Dynamic)| {
            let cells = self.cells(std::slice::from_ref(row));
            cells.map_err(|why| fail(format!("row {index} of the list for `{}`: {why}", self.0.path), at))
        };
        let read: Vec<Value> = rows.iter().enumerate().map(read).collect::<Result<_, _>>()?;
        read.chunks(ROWS_MAX).try_for_each(|part| self.add(part.to_vec(), at))
    }

    fn finish(&self, at: Position) -> Result<(), Failed> {
        let made = &*self.0;
        if made.kept.ends(&Open::Table(made.path.clone())) {
            made.kept.reach.call("data.finish", vec![("path", text(&made.path))], at)?;
        }
        Ok(())
    }

    fn column(&self, name: &str, at: Position) -> Result<Array, Failed> {
        let made = &*self.0;
        let column = made.columns.iter().find(|column| column.name == name);
        let column = column.ok_or_else(|| fail(format!("`{}` has no column `{name}`", made.path), at))?;
        made.kept.values(&made.path, name, &column.unit, at)
    }

    /// Opens a plot: of `curves` over `across`, or the one the columns' roles choose.
    fn plot(&self, drawn: Option<(Option<&str>, &[String])>, at: Position) -> Result<Dynamic, Failed> {
        let made = &*self.0;
        let plot = drawn.map(|(across, curves)| cells::plot(&made.columns, across, curves)).transpose();
        let args = vec![
            ("at", entry(&made.path)),
            ("plot", plot.map_err(|why| fail(why, at))?.unwrap_or(Value::Unit)),
            ("place", Value::Unit),
            ("tile", Value::Unit),
            ("share", Value::Unit),
        ];
        made.kept.reach.call("data.plot", args, at).map(to_script)
    }
}

/// The names of the curves that `given` is: one text, or a list of them.
fn curves(given: &Dynamic) -> Result<Vec<String>, String> {
    let one = |value: &Dynamic| match value.clone().into_immutable_string() {
        Ok(name) => Ok(name.to_string()),
        Err(other) => Err(format!("the curves are the name of a column or a list of them, not a {other}")),
    };
    match given.read_lock::<Array>() {
        Some(names) => names.iter().map(one).collect(),
        None => one(given).map(|name| vec![name]),
    }
}

/// Gives `engine` the tables, over the commands `reach` reaches; what a script leaves open of them.
pub fn register(engine: &mut Engine, reach: &Reach) -> Kept {
    let kept = Kept { reach: reach.clone(), open: Arc::default() };
    for (word, _) in WORDS {
        for count in 0..=WORD_ARGS_MAX {
            let mut types = vec![TypeId::of::<Node>()];
            types.resize(count + 1, TypeId::of::<Dynamic>());
            let kept = kept.clone();
            // after the commands, whose method of the same name and arguments this one takes the place of
            engine.register_raw_fn(word, types, move |cx, values| {
                let at = cx.call_position();
                let Some((node, values)) = values.split_first_mut() else {
                    return Err(fail("a method has a command before it", at));
                };
                let node = node.read_lock::<Node>().map(|node| node.clone());
                let node = node.ok_or_else(|| fail("a method has a command before it", at))?;
                if node.path() != AREA || kept.reach.host.names().command(&format!("{AREA}.{word}")).is_some() {
                    // a device's own command
                    return node.call(word, values, at);
                }
                let given: Vec<Dynamic> = values.iter().map(|value| value.flatten_clone()).collect();
                kept.word(word, &given, at)
            });
        }
    }
    register_table(engine);
    kept
}

/// What a table of a script has.
fn register_table(engine: &mut Engine) {
    type Cx<'a> = NativeCallContext<'a>;
    engine.register_type_with_name::<Table>("table");
    engine.register_fn("to_string", |table: &mut Table| table.0.path.clone());
    engine.register_fn("to_debug", |table: &mut Table| table.0.path.clone());
    engine.register_get("path", |table: &mut Table| table.0.path.clone());
    for count in 1..=ROW_ARGS_MAX {
        let mut types = vec![TypeId::of::<Table>()];
        types.resize(count + 1, TypeId::of::<Dynamic>());
        engine.register_raw_fn("row", types, |cx, values| {
            let at = cx.call_position();
            let table = values.first().and_then(|table| table.read_lock::<Table>().map(|table| table.clone()));
            let table = table.ok_or_else(|| fail("`row` has a table before it", at))?;
            let cells: Vec<Dynamic> = values.iter().skip(1).map(|value| value.flatten_clone()).collect();
            table.row(&cells, at).map(|()| Dynamic::UNIT)
        });
    }
    engine.register_fn("rows", |cx: Cx<'_>, table: &mut Table, rows: Array| table.rows(&rows, cx.call_position()));
    engine.register_fn("finish", |cx: Cx<'_>, table: &mut Table| table.finish(cx.call_position()));
    engine.register_fn("len", |table: &mut Table| {
        INT::try_from(*table.0.rows.lock().unwrap_or_else(PoisonError::into_inner)).unwrap_or(INT::MAX)
    });
    engine.register_fn("column", |cx: Cx<'_>, table: &mut Table, name: ImmutableString| {
        table.column(&name, cx.call_position())
    });
    engine.register_fn("plot", |cx: Cx<'_>, table: &mut Table| table.plot(None, cx.call_position()));
    engine.register_fn("plot", |cx: Cx<'_>, table: &mut Table, across: Dynamic, given: Dynamic| {
        let at = cx.call_position();
        let across = if across.is_unit() {
            None
        } else {
            let name = across.into_immutable_string();
            Some(name.map_err(|other| fail(format!("what lies across is the name of a column or `()`, not a {other}"), at))?)
        };
        let names = curves(&given).map_err(|why| fail(why, at))?;
        table.plot(Some((across.as_deref(), &names)), at)
    });
}

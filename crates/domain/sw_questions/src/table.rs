//! Rows as columns: the names once, and where rows are evenly spaced their start and step once.

use crate::Refusal;
use core::ops::Range;
use exact_units::units::Item;
use exact_units::{Index, Ratio64};
use serde_json::{Map, Value, json};

/// Rows of a stretch on average from which on a step is worth telling; below it each row has its time.
const STRETCH_ROWS_MIN: usize = 3;

/// A row of a table.
#[derive(Debug, Clone, Default)]
pub(crate) struct Row {
    /// The tick it starts at.
    pub(crate) at: Option<i64>,
    /// The same in words.
    pub(crate) text: String,
    /// The run it is from; empty where rows have none of their own.
    pub(crate) run: String,
    /// Its number in its run.
    pub(crate) number: Option<u64>,
    /// Its values, one for each column.
    pub(crate) cells: Vec<Value>,
}

/// What the rows are spaced by.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Spacing {
    /// Ticks of the answer's clock from a row to the next where they are known; stretches with another step are found by
    /// their times.
    Time(Option<Ratio64>),
    /// Hertz: where the first row starts and how wide each is.
    Band { from: f64, width: f64 },
}

/// Rows with the names of their columns.
#[derive(Debug, Clone)]
pub(crate) struct Table {
    pub(crate) columns: Vec<String>,
    pub(crate) rows: Vec<Row>,
    pub(crate) spacing: Spacing,
}

impl Table {
    /// Keeps the columns `fields`, in that order; all without them.
    pub(crate) fn pick(&mut self, fields: Option<&[String]>) -> Result<(), Refusal> {
        let Some(fields) = fields else { return Ok(()) };
        let place = |field: &String| {
            let at = self.columns.iter().position(|column| column == field);
            at.ok_or_else(|| Refusal::argument("fields", format!("no column \"{field}\"; there is {}", self.columns.join(", "))))
        };
        let places = fields.iter().map(place).collect::<Result<Vec<usize>, Refusal>>()?;
        for row in &mut self.rows {
            row.cells = places.iter().map(|at| row.cells.get(*at).cloned().unwrap_or_default()).collect();
        }
        self.columns = fields.to_vec();
        Ok(())
    }

    /// The rows in `shown` as an answer holds them.
    pub(crate) fn told(&self, shown: Range<usize>) -> Map<String, Value> {
        let rows = self.rows.get(shown.clone()).unwrap_or_default();
        let mut told = Map::new();
        match self.spacing {
            Spacing::Band { from, width } => {
                told.insert("from".to_owned(), json!(from + width * whole(Index::new(shown.start as u64))));
                told.insert("width".to_owned(), json!(width));
                told.insert("columns".to_owned(), json!(self.columns));
                told.insert("rows".to_owned(), cells(rows));
            }
            Spacing::Time(step) => {
                let stretches = stretches(rows, step);
                let is_even = rows.len() < STRETCH_ROWS_MIN || stretches.len() * STRETCH_ROWS_MIN <= rows.len();
                let (columns, stretches) = if is_even {
                    let all = stretches.into_iter().filter_map(|(at, step)| Some(even(rows.get(at)?, step)));
                    (json!(self.columns), all.collect())
                } else {
                    let columns = core::iter::once("at").chain(self.columns.iter().map(String::as_str));
                    let of_runs = rows.chunk_by(|a, b| a.run == b.run);
                    (columns.collect(), of_runs.map(uneven).collect::<Vec<Value>>())
                };
                told.insert("columns".to_owned(), columns);
                told.insert("stretches".to_owned(), Value::Array(stretches));
            }
        }
        told
    }
}

/// `index` as a factor; exact, as a table has few rows.
fn whole(index: Index<Item, u64>) -> f64 {
    u32::try_from(index.get()).map_or(f64::INFINITY, f64::from)
}

fn cells(rows: &[Row]) -> Value {
    rows.iter().map(|row| Value::Array(row.cells.clone())).collect()
}

/// What `row` says of the stretch it starts: its run and its number there.
fn origin(row: Option<&Row>) -> Map<String, Value> {
    let mut told = Map::new();
    if let Some(row) = row.filter(|row| !row.run.is_empty()) {
        told.insert("run".to_owned(), json!(row.run));
        told.insert("number".to_owned(), json!(row.number));
    }
    told
}

/// Rows one `step` apart, which a single one has not.
fn even(rows: &[Row], step: Option<Ratio64>) -> Value {
    let mut told = origin(rows.first());
    if let Some(row) = rows.first() {
        told.insert("start".to_owned(), json!(row.at));
        told.insert("at".to_owned(), json!(row.text));
    }
    if let Some(step) = step {
        let step = match step.parts() {
            (ticks, 1) => json!(ticks),
            (ticks, rows) => json!(format!("{ticks}/{rows}")),
        };
        told.insert("step".to_owned(), step);
    }
    told.insert("rows".to_owned(), cells(rows));
    Value::Object(told)
}

/// Rows with a time each, the first of their columns.
fn uneven(rows: &[Row]) -> Value {
    let mut told = origin(rows.first());
    let timed = rows.iter().map(|row| core::iter::once(json!(row.at)).chain(row.cells.iter().cloned()).collect());
    told.insert("rows".to_owned(), Value::Array(timed.collect()));
    Value::Object(told)
}

/// `rows` cut into stretches of one run and one step each: `known`, else that of the first two rows.
fn stretches(rows: &[Row], known: Option<Ratio64>) -> Vec<(Range<usize>, Option<Ratio64>)> {
    let mut all = Vec::new();
    let mut from = 0;
    while let Some(rest) = rows.get(from..).filter(|rest| !rest.is_empty()) {
        // the known one wins a tie: the last of the longest is taken
        let steps = [between(rest), known].into_iter().flatten();
        let longest = steps.map(|step| (reach(rest, step), step)).max_by_key(|(len, _)| *len);
        let (len, step) = match longest {
            Some((len, step)) if len > 1 => (len, Some(step)),
            _ => (1, None),
        };
        all.push((from..from + len, step));
        from += len;
    }
    all
}

/// Whole ticks between the first two of `rows`.
fn between(rows: &[Row]) -> Option<Ratio64> {
    let (first, second) = (rows.first()?.at?, rows.get(1)?.at?);
    Ratio64::int(u64::try_from(second.checked_sub(first)?).ok()?)
}

/// How many of `rows` from the first on are of its run and `step` apart. A step that is no whole number of ticks may be
/// off by the one tick its times are rounded by.
fn reach(rows: &[Row], step: Ratio64) -> usize {
    let Some(first) = rows.first() else { return 0 };
    let Some(start) = first.at else { return 1 };
    let (ticks, per) = step.parts();
    let slack = i128::from(per > 1);
    let is_next = |(nth, row): (usize, &Row)| {
        let since = i128::try_from(nth).ok().and_then(|nth| nth.checked_mul(i128::from(ticks)));
        let (Some(since), Some(at)) = (since, row.at) else { return false };
        let off = i128::from(at) - i128::from(start) - since / i128::from(per);
        row.run == first.run && off.abs() <= slack
    };
    rows.iter().enumerate().take_while(|(nth, row)| is_next((*nth, *row))).count()
}

#[cfg(test)]
mod tests {
    use super::{Row, Spacing, Table};
    use exact_units::Ratio64;
    use serde_json::{Value, json};

    fn table(times: &[(i64, &str)], step: Option<Ratio64>) -> Table {
        let row = |(nth, (at, run)): (usize, &(i64, &str))| Row {
            at: Some(*at),
            text: format!("{at} ns"),
            run: (*run).to_owned(),
            number: Some(nth as u64),
            cells: vec![json!(nth), json!("x")],
        };
        Table {
            columns: vec!["value".to_owned(), "mark".to_owned()],
            rows: times.iter().enumerate().map(row).collect(),
            spacing: Spacing::Time(step),
        }
    }

    fn told(table: &Table) -> Value {
        Value::Object(table.told(0..table.rows.len()))
    }

    #[test]
    fn a_stretch_has_its_start_and_step_once() {
        let mut even = table(&[(100, "a"), (110, "a"), (120, "a"), (130, "a")], None);
        even.pick(Some(&["value".to_owned()])).expect("a column");
        let stretch = json!({ "run": "a", "number": 0, "start": 100, "at": "100 ns", "step": 10, "rows": [[0], [1], [2], [3]] });
        assert_eq!(told(&even), json!({ "columns": ["value"], "stretches": [stretch] }));
    }

    #[test]
    fn a_gap_and_another_run_start_a_stretch() {
        let times = [10, 20, 30, 500, 510, 520].map(|at| (at, "a"));
        let runs = [530, 540, 550].map(|at| (at, "b"));
        let told = told(&table(&[times.as_slice(), &runs].concat(), Ratio64::int(10)));
        let stretches = told["stretches"].as_array().expect("stretches");
        let starts: Vec<_> = stretches.iter().map(|stretch| (&stretch["run"], &stretch["start"], &stretch["step"])).collect();
        let (a, b, step) = (json!("a"), json!("b"), json!(10));
        assert_eq!(starts, [(&a, &json!(10), &step), (&a, &json!(500), &step), (&b, &json!(530), &step)]);
    }

    /// 44.1 kHz in nanoseconds: no two whole steps in a row would do.
    #[test]
    fn a_step_that_is_no_whole_number_is_exact() {
        let step = Ratio64::new(10_000_000, 441).expect("a ratio");
        let times: Vec<_> = (0..1000).map(|nth| (7 + nth * 10_000_000 / 441, "a")).collect();
        let told = told(&table(&times, Some(step)));
        assert_eq!(told["stretches"].as_array().map(Vec::len), Some(1));
        assert_eq!(told["stretches"][0]["step"], "10000000/441");
    }

    #[test]
    fn rows_without_a_step_keep_a_time_each() {
        let told = told(&table(&[(1, "a"), (5, "a"), (6, "a"), (60, "a"), (61, "a"), (99, "a")], None));
        assert_eq!(told["columns"], json!(["at", "value", "mark"]));
        assert_eq!(told["stretches"][0]["rows"][3], json!([60, 3, "x"]));
        assert_eq!(told["stretches"].as_array().map(Vec::len), Some(1), "one a run");
    }

    #[test]
    fn a_column_that_is_not_there_is_refused_with_those_that_are() {
        let refused = table(&[(1, "a")], None).pick(Some(&["rms".to_owned()])).expect_err("no such column");
        assert!(refused.to_string().contains("value, mark"), "{refused}");
    }

    #[test]
    fn bands_go_on_where_the_page_starts() {
        let mut bands = table(&[(0, ""), (0, ""), (0, "")], None);
        bands.spacing = Spacing::Band { from: 100.0, width: 50.0 };
        let page = bands.told(1..3);
        assert_eq!((&page["from"], &page["width"]), (&json!(150.0), &json!(50.0)));
        assert_eq!(page["rows"], json!([[1, "x"], [2, "x"]]));
    }
}

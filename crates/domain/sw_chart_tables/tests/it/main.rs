//! Charts of made tables: the columns they begin with, what is saved, and what is read.

use eventfull_dataset::{Column, Columns, Condition, Conditions, HeldTable, MemoryTable, Role, TableSource, Values};
use serde_json::json;
use std::sync::Arc;
use sw_chart_tables::{
    FileError, Kind, Made, NoFiles, NotAChart, ReadCell, Sources as _, TableChart, Tables, column_input, column_of, table_of,
};

const PATH: &str = "data/runs/iv";

/// A table of columns of numbers with `conditions`.
fn table(columns: Vec<(Column, Vec<f64>)>, conditions: Vec<Condition>) -> Arc<dyn TableSource> {
    let (heads, cells): (Vec<_>, Vec<_>) = columns.into_iter().unzip();
    let cells = cells.into_iter().map(Values::Numbers).collect();
    let conditions = Conditions::new(conditions).expect("conditions");
    let held = HeldTable::new(Columns::new(heads).expect("columns"), conditions, cells).expect("a table");
    Arc::new(MemoryTable::new(held))
}

/// The drop over a resistor of 500 Ω, in millivolts, with how far each may be off.
fn resistor() -> Arc<dyn TableSource> {
    table(
        vec![
            (Column::number("load", "mA").role(Role::Independent), vec![1.0, 2.0, 3.0, 4.0]),
            (Column::number("off", "V").role(Role::ErrorOf("drop".to_owned())), vec![0.01; 4]),
            (Column::number("drop", "mV"), vec![510.0, 990.0, 1510.0, 1990.0]),
        ],
        Vec::new(),
    )
}

/// A project without another table.
fn none(path: &str) -> Result<Arc<dyn TableSource>, FileError> {
    Err(FileError(format!("nothing at {path}")))
}

fn kind(name: &str) -> &'static Kind {
    Kind::named(name).expect("a kind")
}

fn fact(made: &Made, name: &str) -> f64 {
    let fact = made.read.facts.iter().find(|fact| fact.name == name);
    fact.unwrap_or_else(|| panic!("no {name}: {}", made.read.text())).value.expect("a number")
}

#[test]
fn a_fit_begins_with_the_columns_and_their_errors() {
    let source = resistor();
    let chart = TableChart::first(kind("fit"), PATH, &*source);
    assert_eq!(chart.input().expect("inputs")["x"], "load");
    assert_eq!(chart.input().expect("inputs")["y"], "drop");
    assert_eq!(chart.input().expect("inputs")["errors"], "off");
    assert!(chart.missing().is_empty());

    let made = chart.make(&source, none).expect("a chart");
    // `b` of a + b·x, in volts an ampere
    assert!((fact(&made, "b") - 496.0).abs() < 1e-6, "{}", made.read.text());
    // four errors of 10 mV beside values in millivolts
    assert!(fact(&made, "chi-square") < 10.0, "{}", made.read.text());
}

#[test]
fn a_chart_is_saved_and_read_as_a_document() {
    let mut chart = TableChart::first(kind("fit"), PATH, &*resistor());
    chart.input_mut().insert("model".to_owned(), json!("power"));
    let saved = chart.json();
    let read = TableChart::read(&saved).expect("a document");
    assert_eq!(read, chart);
    assert_eq!(read.kind().name, "fit");
    assert!(saved.contains(r#""data":{"table":"data/runs/iv"}"#), "{saved}");
    assert!(read.of_table("data/other").json().contains(r#""table":"data/other""#));

    assert!(matches!(TableChart::read("[]"), Err(NotAChart::Json(_))));
    assert!(matches!(TableChart::read(r#"{"chart": 1, "kind": "pie"}"#), Err(NotAChart::Document(_))));
    assert!(matches!(TableChart::read(&" ".repeat(70_000)), Err(NotAChart::TooLong)));
}

#[test]
fn the_conditions_of_a_table_are_the_settings_of_its_chart() {
    let sweep = vec![
        (Column::number("E", "mV"), vec![0.0, 1.0, 2.0]),
        (Column::number("I", "\u{b5}A"), vec![0.0, 1.0, 2.0]),
    ];
    let bare = TableChart::first(kind("voltammogram"), PATH, &*table(sweep.clone(), Vec::new()));
    let missing: Vec<_> = bare.missing().iter().map(|field| field.name()).collect();
    assert_eq!(missing, ["rate", "reference"]);

    let conditions = vec![
        Condition::number("scan rate", 50.0, "mV/s"),
        Condition::text("reference", "Ag/AgCl"),
        Condition::number("temperature", 25.0, "\u{b0}C"),
    ];
    let chart = TableChart::first(kind("voltammogram"), PATH, &*table(sweep, conditions));
    assert!(chart.missing().is_empty(), "{}", chart.json());
    let input = chart.input().expect("inputs");
    assert_eq!(input["rate"], "50 mV/s");
    assert_eq!(input["reference"], "Ag/AgCl");
    assert_eq!(input["temperature"], 298.15);
}

#[test]
fn a_spectrum_has_a_curve_for_each_column_and_groups_one_unit() {
    let numbers = || vec![1.0, 2.0, 3.0];
    let spectra = table(
        vec![
            (Column::number("blank", ""), numbers()),
            (Column::number("wavelength", "nm"), numbers()),
            (Column::number("dye", ""), numbers()),
        ],
        Vec::new(),
    );
    let chart = TableChart::first(kind("spectrum"), PATH, &*spectra);
    let input = chart.input().expect("inputs");
    assert_eq!(input["technique"], "uv-vis");
    let curves = json!([
        { "name": "blank", "x": "wavelength", "y": "blank" },
        { "name": "dye", "x": "wavelength", "y": "dye" },
    ]);
    assert_eq!(input["curves"], curves);

    let source = table(
        vec![
            (Column::number("run", "").role(Role::Independent), numbers()),
            (Column::number("a", "V"), vec![1.0, 2.0, 3.0]),
            (Column::number("b", "mV"), vec![1001.0, 2001.0, 3001.0]),
            (Column::number("heat", "W"), numbers()),
        ],
        Vec::new(),
    );
    let chart = TableChart::first(kind("groups"), PATH, &*source);
    let made = chart.make(&source, none).expect("a chart");
    assert_eq!(made.read.tables[0].rows.len(), 2, "neither the run nor the heat: {}", chart.json());
}

#[test]
fn what_a_chart_lacks_is_told_with_its_field() {
    let source = resistor();
    let mut chart = TableChart::first(kind("fit"), PATH, &*source);
    chart.input_mut().insert("y".to_owned(), json!("gone"));
    let error = chart.make(&source, none).expect_err("no such column").to_string();
    assert!(error.starts_with("input.y: `gone` is not known"), "{error}");
}

#[test]
fn a_column_of_another_table_stands_beside_those_of_its_own() {
    let warm = resistor();
    let mut chart = TableChart::first(kind("groups"), PATH, &*warm);
    assert!(chart.other_tables().is_empty());
    let values = kind("groups").fields().find(|field| field.name() == "groups").expect("a list");
    let cold = table(vec![(Column::number("drop", "V"), vec![0.4, 0.5, 0.6])], Vec::new());
    let named = column_input(&values, cold.columns().iter().next().expect("a column"), Some("data/runs/cold"));
    assert_eq!(named, json!({ "column": "drop", "table": "data/runs/cold" }));
    assert_eq!((column_of(&named), table_of(&named)), (Some("drop"), Some("data/runs/cold")));
    assert_eq!((column_of(&json!("drop")), table_of(&json!("drop"))), (Some("drop"), None));

    let groups = json!([
        { "name": "warm", "values": "drop" },
        { "name": "cold", "values": named },
        { "name": "cold again", "values": named },
        { "name": "itself", "values": { "column": "drop", "table": PATH } },
    ]);
    chart.input_mut().insert("groups".to_owned(), groups);
    assert_eq!(chart.other_tables(), ["data/runs/cold"], "once, and not its own");
    let find = |path: &str| {
        if path == "data/runs/cold" {
            Ok(Arc::clone(&cold))
        } else {
            none(path)
        }
    };
    let made = chart.make(&warm, find).expect("a chart");
    assert_eq!(made.read.tables[0].rows.len(), 4);
    // in the unit of the first one, millivolts
    assert!(made.read.text().contains("500"), "{}", made.read.text());

    let error = chart.make(&warm, none).expect_err("no such table").to_string();
    assert_eq!(error, "input.groups[1].values: nothing at data/runs/cold");
}

#[test]
fn a_name_without_a_table_is_refused_in_the_words_of_the_app() {
    let tables = Tables { find: none, files: NoFiles };
    let error = tables.table("data/none").err().expect("refused");
    assert_eq!(error.to_string(), "nothing at data/none");
}

/// A line of 75 Ω as a network analyser measures it: what comes back, and what goes through, which turns with frequency.
fn line() -> Arc<dyn TableSource> {
    table(
        vec![
            (Column::number("f", "GHz").role(Role::Independent), vec![1.0, 2.0, 3.0]),
            (Column::number("S11 (dB)", "dB"), vec![-20.0, -14.0, -10.0]),
            (Column::number("S11 (\u{b0})", "\u{b0}"), vec![90.0, 45.0, 0.0]),
            (Column::number("Re(S21)", ""), vec![1.0, 0.0, -0.5]),
            (Column::number("Im(S21)", ""), vec![0.0, -1.0, 0.0]),
        ],
        vec![Condition::number("Z0", 75.0, "\u{3a9}")],
    )
}

#[test]
fn s_parameters_begin_with_the_curves_that_the_columns_name() {
    let source = line();
    let mut chart = TableChart::first(kind("s_parameters"), PATH, &*source);
    assert!(chart.missing().is_empty(), "{}", chart.json());
    let input = chart.input().expect("inputs");
    assert_eq!(input["frequency"], "f");
    let curves = json!([
        { "name": "S11", "reference": 75.0, "decibels": "S11 (dB)", "degrees": "S11 (\u{b0})" },
        { "name": "S21", "real": "Re(S21)", "imaginary": "Im(S21)" },
    ]);
    assert_eq!(input["curves"], curves);

    chart.input_mut().insert("markers".to_owned(), json!([2e9]));
    let made = chart.make(&source, none).expect("a chart");
    let read = made.read.text();
    let marks = made.read.tables.iter().find(|table| table.name == "markers").expect("the markers");
    assert_eq!(marks.rows.len(), 2, "{read}");
    // the curve, the frequency, the level
    match marks.rows[0].as_slice() {
        [_, ReadCell::Number(at), ReadCell::Number(level), ..] => {
            assert!((at - 2e9).abs() < 1.0 && (level + 14.0).abs() < 1e-9, "gigahertz are read as hertz: {read}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_smith_chart_takes_only_what_comes_back() {
    let source = line();
    let chart = TableChart::first(kind("smith"), PATH, &*source);
    let input = chart.input().expect("inputs");
    assert_eq!(input["reference"], 75.0);
    let trace = json!({ "name": "S11", "frequency": "f", "decibels": "S11 (dB)", "degrees": "S11 (\u{b0})" });
    assert_eq!(input["traces"], json!([trace]));
    assert!(chart.make(&source, none).is_ok());
}

#[test]
fn a_network_of_a_table_needs_its_curves_and_no_file() {
    let chart = TableChart::first(kind("s_parameters"), PATH, &*resistor());
    let missing: Vec<_> = chart.missing().iter().map(|field| field.name()).collect();
    assert_eq!(missing, ["frequency", "curves"]);
    for name in ["s_parameters", "smith"] {
        let chart = TableChart::first(kind(name), PATH, &*line());
        assert!(chart.fields().all(|field| !["touchstone", "parameters", "at"].contains(&field.name())), "{name}");
    }
}

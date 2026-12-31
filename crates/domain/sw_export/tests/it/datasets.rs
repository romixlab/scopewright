//! Tables of the project as files: every cell as it is there, the missing ones told apart, the conditions and the recipe
//! with it (DATA-4, DATA-20).

use crate::{chosen, clipboard, on, origin, previewed, write};
use calamine::{Data, Reader as _, Xlsx};
use eventfull_core::{Actor, ActorId, ProducerOwned, RunRecordOwned, TypedItemOwned};
use eventfull_dataset::{Column, ColumnKind, Columns, Condition, Conditions, Date, NewTable, Role as ColumnRole, TableWriter, Values};
use std::path::PathBuf;
use sw_api_types::DataPathOwned;
use sw_capture::{Captures, Tick};
use sw_describe::Describers;
use sw_export::api::{ColumnOwned, FactOwned, Kind, LossKind, ScalarOwned, ShapeOwned};
use sw_export::{Modules, OpenError, Opened, open, table_offers, text};
use sw_exports_api::{ExportKind, ExportRefused, ExportWhatOwned, TableExportOwned};
use sw_items::recipe::{
    RECIPE_RESULT_PATH, RecipeAboutOwned, RecipeBandOwned, RecipeFigureOwned, RecipeLevel, RecipeLimitOwned, RecipeMeasure,
    RecipeNoteOwned, RecipeOwned, RecipeResultOwned, RecipeStepDoneOwned, RecipeStepOwned,
};
use sw_session_clock::SessionClock;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::Count;
use ww_si::exact_units::{Index, Ppm};
use ww_tape::Element;
use ww_version::{FullVersionOwned, VersionOwned};

const PATH: &str = "data/sweeps/gain";
/// 4 Dec 2026, 10:00 UTC, in nanoseconds since 1970.
const DAY: i64 = 1_796_378_400_000_000_000;

/// `text` where a type limits its length.
fn short<const N: usize>(text: &str) -> MaxLen<String, N> {
    MaxLen::new(text.to_owned()).expect("short")
}

/// `items` where a type limits their count.
fn few<T, const N: usize>(items: Vec<T>) -> MaxLen<Vec<T>, N> {
    MaxLen::new(items).expect("few")
}

fn session() -> Captures {
    Captures::in_memory(SessionClock::new([9; 16], Tick(0))).expect("a store in memory")
}

/// A number stored as `stored`.
fn stored(name: &str, stored: Element) -> Column {
    Column::new(name, ColumnKind::Number { stored })
}

/// Puts a table at [PATH] of `captures` that `result` says how it was made.
fn put(captures: &Captures, columns: Vec<Column>, cells: Vec<Values>, result: Option<&RecipeResultOwned>) {
    let application = result.map(|result| TypedItemOwned {
        ty: sw_items::type_ref_owned(RECIPE_RESULT_PATH),
        value: result.to_ww_bytes_owned().expect("a result encodes"),
    });
    let record = RunRecordOwned {
        producer: ProducerOwned {
            id: "made".into(),
            version: FullVersionOwned::new("sw_export_tests".into(), VersionOwned::new(0, 1, 0)),
            git_sha: String::new(),
        },
        settings: None,
        inputs: Vec::new(),
        covers: None,
        covers_parts: Vec::new(),
        application,
        aliases: Vec::new(),
    };
    let new = NewTable {
        path: PATH.to_owned(),
        replace: false,
        columns: Columns::new(columns).expect("columns"),
        conditions: Conditions::new(vec![Condition::number("supply", 3.3, "V"), Condition::text("board", "=B3")]).expect("conditions"),
        note: String::new(),
        by: Actor { id: ActorId(0), session: 0 },
        record,
    };
    let mut writer = TableWriter::create(captures.store(), new).expect("a table");
    writer.append(cells).expect("rows");
    writer.finish().expect("listed");
}

/// Three rows of every kind of cell, one of each kind missing in the second.
fn mixed(captures: &Captures) {
    let columns = vec![
        Column::number("frequency", "Hz").role(ColumnRole::Independent),
        stored("count", Element::I32),
        Column::new("remark", ColumnKind::Text),
        Column::new("day", ColumnKind::Date),
    ];
    let texts = [Some("=1+1"), None, Some("@home")];
    let cells = vec![
        Values::Numbers(vec![0.5, f64::NAN, -2.0]),
        Values::Numbers(vec![7.0, f64::NAN, -9.0]),
        Values::Texts(texts.into_iter().map(|text| text.map(Into::into)).collect()),
        Values::Dates(vec![Some(Date::from_raw(DAY)), None, Some(Date::from_raw(DAY + 1_000_000_000))]),
    ];
    put(captures, columns, cells, None);
}

fn table(path: &str) -> ExportWhatOwned {
    ExportWhatOwned::Table(TableExportOwned { path: DataPathOwned(short(path)) })
}

fn findings(path: &str) -> ExportWhatOwned {
    ExportWhatOwned::Findings(TableExportOwned { path: DataPathOwned(short(path)) })
}

fn opened(captures: &Captures, what: &ExportWhatOwned) -> Opened {
    open(captures, what, &origin(), &Describers::default()).expect("a table")
}

fn why(captures: &Captures, what: &ExportWhatOwned) -> ExportRefused {
    match open(captures, what, &origin(), &Describers::default()) {
        Err(OpenError::Refused(why)) => why,
        Err(other) => panic!("refused, not {other}"),
        Ok(_) => panic!("refused, not opened"),
    }
}

/// Writes `what` as `id` to a file in a folder of its own.
fn written(captures: &Captures, what: &ExportWhatOwned, id: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join(format!("table.{id}"));
    write(opened(captures, what), chosen(id, ""), &path, &on).expect("written");
    (dir, path)
}

/// The lines of a CSV below its comments.
fn lines(csv: &str) -> Vec<&str> {
    csv.lines().filter(|line| !line.starts_with('#')).collect()
}

fn columns(opened: &Opened) -> Vec<ColumnOwned> {
    let ShapeOwned::Table { columns, .. } = &opened.source().track().shape else {
        panic!("a table is a table")
    };
    columns.clone()
}

/// The fact `name` of `opened`.
fn fact(opened: &Opened, name: &str) -> FactOwned {
    let facts = &opened.source().track().facts;
    let names: Vec<&str> = facts.iter().map(|fact| fact.name.as_str()).collect();
    facts
        .iter()
        .find(|fact| fact.name == name)
        .cloned()
        .unwrap_or_else(|| panic!("no {name:?} in {names:?}"))
}

/// The text of the fact `name` of `opened`.
fn said(opened: &Opened, name: &str) -> String {
    match fact(opened, name).value {
        ScalarOwned::Text(text) => text,
        other => panic!("a text, not {other:?}"),
    }
}

#[test]
fn a_csv_holds_every_cell_and_a_formula_stays_text() {
    let captures = session();
    mixed(&captures);
    let (_dir, path) = written(&captures, &table(PATH), "csv");
    let csv = std::fs::read_to_string(path).expect("text");
    let rows = lines(&csv);
    assert_eq!(rows.len(), 4, "{csv}");
    assert!(rows[1].starts_with("0.5,7,'=1+1,2026-12-04T10:00:00"), "{csv}");
    assert_eq!(rows[2], "n/a,n/a,n/a,n/a", "{csv}");
    assert!(rows[3].starts_with("-2,-9,'@home,2026-12-04T10:00:01"), "{csv}");
    assert!(
        csv.lines().any(|line| line.starts_with('#') && line.contains("supply") && line.contains("3.3")),
        "{csv}"
    );
}

#[test]
fn a_workbook_holds_numbers_as_numbers_and_a_formula_as_text() {
    let captures = session();
    mixed(&captures);
    let (_dir, path) = written(&captures, &table(PATH), "xlsx");
    let mut book: Xlsx<_> = calamine::open_workbook(path).expect("a workbook");
    let names = book.sheet_names();
    let data = book.worksheet_range(&names[0]).expect("the data");
    let rows: Vec<Vec<Data>> = data.rows().skip(1).map(<[Data]>::to_vec).collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0][0], Data::Float(0.5));
    assert!(matches!(rows[0][1], Data::Float(7.0) | Data::Int(7)), "{:?}", rows[0]);
    assert_eq!(rows[0][2], Data::String("=1+1".to_owned()));
    assert_eq!(rows[2][2], Data::String("@home".to_owned()));
    assert!(book.worksheet_formula(&names[0]).expect("the formulas").is_empty(), "nothing a program would run");
    let facts = book.worksheet_range(&names[1]).expect("what is said of it");
    let fact = facts.rows().find(|row| row[0] == "Condition board").expect("the condition");
    assert_eq!(fact[1], Data::String("=B3".to_owned()));
}

#[test]
fn json_and_the_clipboard_take_a_table_too() {
    let captures = session();
    mixed(&captures);
    let (_dir, path) = written(&captures, &table(PATH), "json");
    let json = std::fs::read_to_string(path).expect("text");
    serde_json::from_str::<serde_json::Value>(&json).expect("JSON");
    assert!(json.contains("=1+1") && json.contains("supply"), "{json}");
    let cells = text(opened(&captures, &table(PATH)), &clipboard()).expect("a text");
    assert!(cells.contains("@home"), "{cells:?}");
}

#[test]
fn a_preview_counts_the_rows_and_the_columns() {
    let captures = session();
    mixed(&captures);
    let shown = previewed(&captures, &table(PATH), &chosen("csv", ""));
    assert_eq!((shown.columns_total.get(), shown.rows_total.map(Count::get)), (4, Some(3)));
}

#[test]
fn a_column_keeps_its_kind_its_unit_and_its_role() {
    let captures = session();
    mixed(&captures);
    let opened = opened(&captures, &table(PATH));
    let columns = columns(&opened);
    assert_eq!((columns[0].kind.clone(), columns[0].unit.as_str()), (Kind::F64, "Hz"));
    assert_eq!(columns[0].description, "Set by whoever measured");
    let (min, max) = (i32::MIN.into(), i32::MAX.into());
    assert_eq!(columns[1].kind, Kind::Int { min, max });
    assert_eq!((columns[3].kind.clone(), columns[3].unit.as_str()), (Kind::Text { chars_max: None }, "UTC"));
    let supply = fact(&opened, "Condition supply");
    assert_eq!((supply.value, supply.unit.as_str()), (ScalarOwned::F64(3.3), "V"));
    assert_eq!(said(&opened, "Table"), PATH);
}

#[test]
fn whole_numbers_too_great_for_a_double_are_told() {
    let captures = session();
    let columns = vec![stored("small", Element::I64), stored("great", Element::I64)];
    let cells = vec![Values::Numbers(vec![5.0]), Values::Numbers(vec![9_007_199_254_740_992.0])];
    put(&captures, columns, cells, None);
    let losses = opened(&captures, &table(PATH)).source().losses();
    assert_eq!(losses.len(), 1, "{losses:?}");
    assert_eq!(losses[0].kind, LossKind::Rounded);
    assert!(losses[0].text.contains("2^53"), "{losses:?}");
}

#[test]
fn a_table_of_many_parts_gives_every_row_once_and_in_order() {
    const ROWS: u32 = 10_000;
    let captures = session();
    let numbers: Vec<f64> = (0..ROWS).map(f64::from).collect();
    put(&captures, vec![stored("n", Element::U32)], vec![Values::Numbers(numbers)], None);
    let (_dir, path) = written(&captures, &table(PATH), "csv");
    let csv = std::fs::read_to_string(path).expect("text");
    let read: Vec<u32> = lines(&csv)[1..].iter().map(|line| line.parse().expect("a whole number")).collect();
    assert_eq!(read, (0..ROWS).collect::<Vec<_>>());
}

#[test]
fn what_is_no_table_is_refused() {
    let captures = session();
    mixed(&captures);
    for path in ["data/nothing", "files/note.txt", "data/sweeps"] {
        assert_eq!(why(&captures, &table(path)), ExportRefused::NoTable, "{path}");
    }
    assert_eq!(why(&captures, &findings(PATH)), ExportRefused::NoFindings);
}

/// A number with its error.
fn measure(value: f64, error: f64) -> RecipeMeasure {
    RecipeMeasure { value, error: Some(error) }
}

/// What a recipe of one step says that found a band, a figure and a limit.
fn fitted() -> RecipeResultOwned {
    let step = RecipeStepOwned {
        module: short("tech.vhrd.scopewright"),
        step: short("bands"),
        says_version: short("1.2.0"),
        is_on: true,
        settings: short(r#"{"bands":{"count":1}}"#),
        inputs: few(Vec::new()),
    };
    let band = RecipeBandOwned {
        says_name: short("G"),
        says_across: short("shift"),
        says_of: short("counts"),
        place: measure(1580.5, 0.25),
        width: measure(20.0, 0.5),
        height: measure(1000.0, 8.0),
        area: RecipeMeasure { value: 31000.0, error: None },
    };
    let figure = RecipeFigureOwned {
        says_name: short("=R²"),
        says_unit: short(""),
        about: RecipeAboutOwned::All,
        number: RecipeMeasure { value: 0.5, error: None },
    };
    let limit = RecipeLimitOwned {
        says_name: short("height"),
        says_unit: short("counts"),
        about: RecipeAboutOwned::Band(Index::new(0)),
        at_most: 12.0,
        confidence: Ppm::new(950_000),
    };
    let note = RecipeNoteOwned {
        level: RecipeLevel::Doubtful,
        about: RecipeAboutOwned::All,
        says_text: short("The fit stopped early."),
    };
    RecipeResultOwned {
        recipe: RecipeOwned { note: short("the usual one"), steps: few(vec![step]) },
        at: Some(short("data/recipes/bands")),
        reads: Vec::new(),
        done: few(vec![RecipeStepDoneOwned {
            step: Index::new(0),
            says_label: short("Fit bands"),
            says_version: short("1.2.0"),
            says_settings: short(r#"{"bands":{"count":1,"shape":"voigt"}}"#),
            notes: few(vec![note]),
            figures: few(vec![figure]),
            bands: few(vec![band]),
            marks: few(Vec::new()),
            left_out: Count::new(3),
            limits: few(vec![limit]),
            band_pairs: few(Vec::new()),
        }]),
    }
}

/// Puts a curve at [PATH] that [fitted] made.
fn curve(captures: &Captures) {
    let columns = vec![
        Column::number("shift", "1/cm").role(ColumnRole::Independent),
        Column::number("counts", ""),
    ];
    let cells = vec![Values::Numbers(vec![1500.0, 1580.0]), Values::Numbers(vec![1.0, 900.0])];
    put(captures, columns, cells, Some(&fitted()));
}

#[test]
fn a_result_goes_out_with_its_recipe_and_what_the_steps_found() {
    let captures = session();
    curve(&captures);
    let opened = opened(&captures, &table(PATH));
    assert_eq!(said(&opened, "Recipe"), "data/recipes/bands");
    assert_eq!(said(&opened, "Recipe note"), "the usual one");
    assert_eq!(said(&opened, "Step 1"), "Fit bands, tech.vhrd.scopewright/bands 1.2.0");
    assert!(said(&opened, "Step 1 settings").contains("voigt"), "the defaults that counted, too");
    assert_eq!(said(&opened, "Step 1 doubt"), "The fit stopped early.");
    let band = said(&opened, "Step 1 G");
    assert!(
        band.starts_with("at 1580.5 ± 0.25 1/cm, width 20 ± 0.5 1/cm, height 1000 ± 8, area 31000"),
        "{band}"
    );
    assert_eq!(said(&opened, "Step 1 =R²"), "0.5");
    assert_eq!(said(&opened, "Step 1 height of G"), "at most 12 counts (95 %)");
    assert_eq!(fact(&opened, "Step 1 findings not kept").value, ScalarOwned::Int(3));
    assert_eq!(said(&opened, "Scopewright"), "0.0.0");
}

#[test]
fn the_findings_are_a_table_with_a_row_a_number() {
    let captures = session();
    curve(&captures);
    let (_dir, path) = written(&captures, &findings(PATH), "csv");
    let csv = std::fs::read_to_string(path).expect("text");
    let rows = lines(&csv);
    // the names of the columns, four numbers of the band, the figure, the limit
    assert_eq!(rows.len(), 7, "{csv}");
    assert_eq!(rows[1], "1,Fit bands,band,G,counts,place,1580.5,0.25,,,1/cm", "{csv}");
    assert_eq!(rows[4], "1,Fit bands,band,G,counts,area,31000,n/a,,,1/cm", "{csv}");
    assert!(rows[5].starts_with("1,Fit bands,figure,'=R²,,value,0.5,n/a,,"), "{csv}");
    assert_eq!(rows[6], "1,Fit bands,limit,height,G,value,,,12,95,counts", "{csv}");
    assert!(csv.contains("data/recipes/bands") && csv.contains("supply"), "{csv}");
}

#[test]
fn the_offers_say_what_goes_and_why_the_rest_does_not() {
    let captures = session();
    mixed(&captures);
    let modules = Modules::built_in().expect("built in");
    let offered = |path: &str| table_offers(&modules, &captures, &DataPathOwned(short(path)));
    let offers = offered(PATH).expect("a table");
    let off = |kind: ExportKind, id: &str| {
        let id = format!("{}/{id}", sw_export::BUILT_IN);
        let offer = offers.iter().find(|offer| offer.kind == kind && offer.format.as_str() == id);
        offer.unwrap_or_else(|| panic!("no {id}")).off.as_ref().map(|off| off.as_str().to_owned())
    };
    for id in ["csv", "xlsx", "json"] {
        assert_eq!(off(ExportKind::Table, id), None, "{id}");
        assert!(off(ExportKind::Findings, id).is_some_and(|why| why.contains("No recipe")), "{id}");
    }
    assert!(off(ExportKind::Table, "vcd").is_some_and(|why| why.contains("rows and columns")));
    assert!(matches!(offered("data/nothing"), Err(OpenError::Refused(ExportRefused::NoTable))));
}

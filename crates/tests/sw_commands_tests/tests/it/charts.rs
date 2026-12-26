//! `charts` through the gate (AI-43): what is read, what is written, and which files an agent reaches.

use crate::Bench;
use crate::project::reach;
use crate::session::refused;
use serde_json::{Value, json};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_capture_api::JsonTextOwned;
use sw_api::sw_data_api::{
    CellKindOwned, ColumnNameOwned, ColumnRoleOwned, Data as _, DataCellOwned, NewCellsOwned, NewColumnOwned, NewDatasetOwned, NewRowOwned,
    NewShapeOwned,
};
use sw_charts_api::{ChartErrorOwned, Charts as _};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Index;

type Answer = Result<Value, CallError<ChartErrorOwned>>;

fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short")
}

fn document(chart: &Value) -> JsonTextOwned {
    JsonTextOwned { json: text(&chart.to_string()) }
}

/// A line through the points of `data`.
fn line(data: &Value) -> Value {
    json!({ "chart": 1, "kind": "fit", "data": data, "input": { "x": "I", "y": "U" } })
}

/// Points that lie in the description.
fn points() -> Value {
    json!({ "columns": { "I (mA)": [1, 2, 3, 4], "U (V)": [0.5, 1.1, 1.4, 2.0] } })
}

fn opened(answer: Result<JsonTextOwned, CallError<ChartErrorOwned>>) -> Answer {
    answer.map(|told| serde_json::from_str(&told.json).expect("JSON"))
}

async fn read(bench: &Bench, cx: &CallContext, chart: &Value) -> Answer {
    opened(bench.served.charts().read(cx, document(chart)).await)
}

/// The agent's `charts.draw`, which the person allows.
async fn agent_draws(bench: &Bench, chart: &Value, path: &str) -> Answer {
    let (served, chart, path) = (bench.served.clone(), document(chart), text(path));
    let call = tokio::spawn(async move { served.charts().draw(&Bench::agent(), chart, path).await });
    bench.approve_next().await;
    opened(call.await.expect("the call runs"))
}

#[tokio::test(start_paused = true)]
async fn every_kind_is_listed_and_described_with_an_example_that_reads() {
    let bench = Bench::new();
    let cx = Bench::agent();
    let kinds = bench.served.charts().kinds(&cx).await.expect("the kinds").into_inner();
    assert_eq!(kinds.len(), sw_charts::kinds().len());
    for kind in kinds {
        assert!(!kind.about.is_empty(), "{kind:?}");
        let told = opened(bench.served.charts().describe(&cx, kind.name.clone()).await).expect("it is described");
        let answer = read(&bench, &cx, &told["kind"]["example"]).await.expect("its example is a chart");
        assert_eq!(answer["kind"], kind.name.as_str());
        let read = &answer["read"];
        assert!(read["facts"] != json!([]) || read["tables"].is_array(), "{kind:?}: {read}");
    }
    let unknown = bench.served.charts().describe(&cx, text("pie")).await;
    assert_eq!(refused(unknown), Some(ChartErrorOwned::UnknownKind));
}

#[tokio::test(start_paused = true)]
async fn a_wrong_field_is_named_with_the_reason() {
    let bench = Bench::new();
    let mut chart = line(&points());
    chart["input"]["shape"] = json!("line");
    let Some(ChartErrorOwned::NotAChart { field, why }) = refused(read(&bench, &Bench::agent(), &chart).await) else {
        panic!("no chart")
    };
    assert_eq!(field.as_str(), "input");
    assert!(why.contains("shape") && why.contains("model"), "it says which there are: {}", *why);
}

#[tokio::test(start_paused = true)]
async fn an_agent_draws_inside_the_projects_folder_alone() {
    let bench = Bench::on_files();
    let chart = line(&points());
    let told = agent_draws(&bench, &chart, "figures/line").await.expect("written");
    let file = bench.root.path().join("projects/figures/line.svg");
    assert_eq!(told["path"].as_str(), file.canonicalize().expect("it is there").to_str());
    let drawn = std::fs::read(&file).expect("the picture");
    assert!(drawn.starts_with(b"<svg"));

    let again = agent_draws(&bench, &chart, "figures/line.svg").await;
    assert_eq!(refused(again), Some(ChartErrorOwned::NotWritten), "it is there already");
    assert_eq!(std::fs::read(&file).expect("the picture"), drawn);
    let outside = bench.root.path().join("line.svg");
    for path in [outside.to_str().expect("text"), "../line.svg", "../untitled/line.svg"] {
        assert_eq!(refused(agent_draws(&bench, &chart, path).await), Some(ChartErrorOwned::PathRefused), "{path}");
    }
    assert!(!outside.exists());
    let hidden = agent_draws(&bench, &chart, ".kept/line.svg").await;
    assert!(matches!(hidden, Err(CallError::Common(_))), "no part begins with a dot: {hidden:?}");
    assert_eq!(refused(agent_draws(&bench, &chart, "line.sh").await), Some(ChartErrorOwned::UnknownFormat));
}

/// A description that makes no chart leaves no file.
#[tokio::test(start_paused = true)]
async fn nothing_is_written_without_a_chart() {
    let bench = Bench::on_files();
    let wrong = json!({ "chart": 1, "kind": "fit" });
    let answer = refused(agent_draws(&bench, &wrong, "none.svg").await);
    assert!(matches!(answer, Some(ChartErrorOwned::NotAChart { .. })), "{answer:?}");
    assert!(!bench.root.path().join("projects/none.svg").exists());
}

#[tokio::test(start_paused = true)]
async fn a_description_reaches_the_files_its_caller_may_read() {
    let bench = Bench::on_files();
    let table = "I (mA),U (V)\n1,0.5\n2,1.1\n3,1.4\n4,2.0\n";
    std::fs::create_dir_all(bench.root.path().join("projects")).expect("a folder");
    std::fs::write(bench.root.path().join("projects/iv.csv"), table).expect("written");
    let outside = bench.root.path().join("secret.csv");
    std::fs::write(&outside, table).expect("written");
    let outside = outside.to_str().expect("text");
    let of = |path: &str| line(&json!({ "csv": path }));

    let agent = Bench::agent();
    reach(&bench, (false, false));
    read(&bench, &agent, &of("iv.csv")).await.expect("a file of the projects folder");
    for path in [outside, "../secret.csv"] {
        let Some(ChartErrorOwned::NotAChart { field, .. }) = refused(read(&bench, &agent, &of(path)).await) else {
            panic!("{path} is out of reach")
        };
        assert_eq!(field.as_str(), "data.csv");
    }
    read(&bench, &Bench::person(), &of(outside)).await.expect("a person reads any file");
    read(&bench, &Bench::person(), &of("iv.csv")).await.expect("a person's path begins there too");
    reach(&bench, (true, false));
    read(&bench, &agent, &of(outside)).await.expect("the setting lets agents read anywhere");
}

/// Makes the table `path` of the project: currents in mA, voltages in V.
pub(crate) async fn make_table(bench: &Bench, path: &str) {
    let rows = [[1.0, 0.5], [2.0, 1.1], [3.0, 1.4], [4.0, 2.0]];
    make_table_of(bench, path, (&[("I", "mA"), ("U", "V")], &rows)).await;
}

/// A table of `columns`, their names and units, with `rows`; the first column is what was set.
pub(crate) async fn make_table_of<const N: usize>(bench: &Bench, path: &str, (columns, rows): (&[(&str, &str); N], &[[f64; N]])) {
    let (data, cx, path) = (bench.served.data(), Bench::person(), DataPathOwned(text(path)));
    let column = |name: &str, unit: &str, role| NewColumnOwned {
        name: ColumnNameOwned(text(name)),
        unit: text(unit),
        kind: CellKindOwned::Number,
        role,
    };
    let role = |at| {
        if at == 0 {
            ColumnRoleOwned::Independent
        } else {
            ColumnRoleOwned::Measured
        }
    };
    let columns: Vec<_> = columns.iter().enumerate().map(|(at, (name, unit))| column(name, unit, role(at))).collect();
    let new = NewDatasetOwned {
        path: path.clone(),
        shape: NewShapeOwned::Table { columns: MaxLen::new(columns).expect("few") },
        conditions: MaxLen::default(),
        note: text(""),
        replace: false,
    };
    data.create(&cx, new).await.expect("made");
    let row = |cells: &[f64; N]| NewRowOwned {
        cells: MaxLen::new(cells.map(DataCellOwned::Number).to_vec()).expect("few"),
    };
    let rows = rows.iter().map(row).collect();
    let rows = NewCellsOwned::Rows(MaxLen::new(rows).expect("few"));
    data.append(&cx, path.clone(), Some(Index::new(0)), rows).await.expect("rows");
    data.finish(&cx, path).await.expect("whole");
}

/// A description names a table of the project its caller is on (DATA-21).
#[tokio::test(start_paused = true)]
async fn a_table_of_the_project_is_read_and_drawn() {
    let bench = Bench::on_files();
    make_table(&bench, "data/bench/iv").await;
    let agent = Bench::agent();
    let of = |path: &str| line(&json!({ "table": path }));
    let from_table = read(&bench, &agent, &of("data/bench/iv")).await.expect("a chart");
    let written = read(&bench, &agent, &line(&points())).await.expect("a chart");
    assert_eq!(from_table["read"], written["read"], "the same numbers in the same units");
    agent_draws(&bench, &of("data/bench/iv"), "figures/iv").await.expect("written");
    assert!(bench.root.path().join("projects/figures/iv.svg").exists());

    let Some(ChartErrorOwned::NotAChart { field, why }) = refused(read(&bench, &agent, &of("data/none")).await) else {
        panic!("nothing lies there")
    };
    assert_eq!(field.as_str(), "data.table");
    assert!(why.contains("no table at this path"), "{}", *why);
}

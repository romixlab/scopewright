//! `charts.open` and `charts.set` for a chart of a table of the project (DATA-21): it stands in the tile of the table, above
//! its rows, where the person has the menu Chart.

use crate::area::{CHART_TASK, CHARTS_MAX, ChartHost, Reply, limited, not_a_chart};
use serde_json::Value;
use std::sync::Arc;
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, ProjectId, WidgetSourceOwned};
use sw_capture_api::JsonTextOwned;
use sw_chart_board::{Board, ChartNumber, ChartTile, TableSpec};
use sw_chart_tables::{ENTRY_VIEW, NotAChart, TableChart};
use sw_charts_api::{ChartErrorOwned, OpenedChartOwned};
use sw_layouts_api::WidgetPlace;
use sw_session_host::host::blocking;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The field of a description that names its table.
const TABLE: &str = "data.table";

/// Whether the description `json` is of a table that a project keeps.
pub(crate) fn is_of_table(json: &str) -> bool {
    serde_json::from_str::<Value>(json).is_ok_and(|chart| chart.pointer("/data/table").is_some())
}

/// The chart of `spec` as `charts.open` takes it.
pub(crate) fn json(spec: &TableSpec) -> Value {
    spec.chart.document()
}

/// The open charts of tables of `project`.
pub(crate) fn of_project(board: &Board<TableSpec>, project: ProjectId) -> Vec<Arc<ChartTile<TableSpec>>> {
    let mut tiles = board.tiles();
    tiles.retain(|tile| tile.shown().chart.is_some_and(|spec| spec.project == project));
    tiles
}

fn wrong(field: &str, why: &str) -> CallError<ChartErrorOwned> {
    CallError::Api(ChartErrorOwned::NotAChart { field: limited(field), why: limited(why) })
}

/// The chart that `json` describes and its table, of the project that the caller of `cx` is on. It is made once, on a
/// thread: what the table lacks is told to the caller, not only in the tile.
async fn described(host: &impl ChartHost, cx: &CallContext, json: &str) -> Reply<(TableSpec, DataPathOwned)> {
    let chart = TableChart::read(json).map_err(|error| match error {
        NotAChart::Document(error) => CallError::Api(not_a_chart(&error)),
        error @ (NotAChart::TooLong | NotAChart::Json(_)) => wrong("", &error.to_string()),
    })?;
    let path = chart
        .table()
        .ok_or_else(|| wrong(TABLE, "the path of a table belongs here, such as data/bench/iv"))?;
    let path = MaxLen::new(path.to_owned()).map_err(|_too_long| wrong(TABLE, "a path of the project is not that long"))?;
    let place = host.charts().place(CHARTS_MAX).ok_or(CallError::Api(ChartErrorOwned::Busy))?;
    let store = host.store(cx)?;
    let spec = TableSpec { project: store.project().id(), chart };
    let to_make = spec.chart.clone();
    let made = blocking(host.tasks(), CHART_TASK, move || {
        let _place = place;
        to_make.make_in(&store).map(drop).map_err(|error| not_a_chart(&error))
    });
    made.await?.map_err(CallError::Api)?;
    Ok((spec, DataPathOwned(path)))
}

/// Opens the tile of the table of `chart` at `place`, with the chart in it.
pub(crate) async fn open(
    host: &impl ChartHost,
    cx: &CallContext,
    (chart, place): (JsonTextOwned, Option<WidgetPlace>),
) -> Reply<OpenedChartOwned> {
    let (spec, path) = described(host, cx, &chart.json).await?;
    let source = WidgetSourceOwned::Data(DataRefOwned { place: DataPlaceOwned::Project, path });
    crate::tiles::opened((host, cx), (host.table_board(), spec), (ENTRY_VIEW, Some(source), place)).await
}

/// Has the chart `number` show `chart`, which is of the same table.
pub(crate) async fn set(host: &impl ChartHost, cx: &CallContext, (number, chart): (u32, JsonTextOwned)) -> Reply<()> {
    let number = ChartNumber(number);
    let project = host.store(cx)?.project().id();
    let not_open = || CallError::Api(ChartErrorOwned::NotOpen);
    let shown = host.table_board().spec(number).filter(|spec| spec.project == project).ok_or_else(not_open)?;
    let (spec, _) = described(host, cx, &chart.json).await?;
    if spec.chart.table() != shown.chart.table() {
        let table = shown.chart.table().unwrap_or_default();
        return Err(wrong(
            TABLE,
            &format!("chart {} is in the tile of {table}: charts.open opens one of another table", number.0),
        ));
    }
    host.table_board().set(number, spec).map_err(|_not_open| not_open())
}

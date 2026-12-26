//! `charts.open`, `charts.set` and `charts.tiles`: the charts of recorded tracks that are open in the app (TL-375).

use crate::area::{ChartHost, Reply, limited, text};
use serde_json::{Value, json};
use sw_api_types::{TrackRef, WidgetSourceOwned};
use sw_capture::eventfull_store::Store;
use sw_capture_api::JsonTextOwned;
use sw_chart_board::{ChartNumber, ChartTile};
use sw_chart_tracks::{CHART_VIEW, Spec, shows};
use sw_charts_api::{ChartErrorOwned, OpenedChartOwned};
use sw_layouts_api::{Layouts as _, WidgetPlace};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;

/// The chart `json` describes, of tracks that `store` holds and that have such a chart.
fn described(store: &Store, json: &str) -> Result<(TrackRef, Spec), ChartErrorOwned> {
    let wrong = |field: &str, why: &str| ChartErrorOwned::NotAChart { field: limited(field), why: limited(why) };
    let spec = Spec::read(json).map_err(|error| wrong(&error.field, &error.why))?;
    for (at, from) in spec.from.iter().enumerate() {
        shows(store, from.track, (spec.kind, &from.fields)).map_err(|lacks| wrong(&format!("tracks.from[{at}]"), &lacks.to_string()))?;
    }
    let first = spec.from.first().map(|from| from.track);
    Ok((first.ok_or_else(|| wrong("tracks.from", "it names no track"))?, spec))
}

/// Opens the chart of `chart` at `place`.
pub(crate) async fn open(
    host: &impl ChartHost,
    cx: &CallContext,
    (chart, place): (JsonTextOwned, Option<WidgetPlace>),
) -> Reply<OpenedChartOwned> {
    let (track, spec) = described(&*host.store(cx)?, &chart.json).map_err(CallError::Api)?;
    let number = host.board().leave(spec);
    let source = Some(WidgetSourceOwned::Track(track));
    match host.layouts().open_widget(cx, limited(CHART_VIEW), source, place, None, None).await {
        Ok(opened) => Ok(OpenedChartOwned { number: number.0, opened }),
        Err(error) => {
            host.board().take_back(number);
            Err(match error {
                CallError::Api(why) => CallError::Api(ChartErrorOwned::NotOpened { why: limited(&why.to_string()) }),
                CallError::Common(common) => CallError::Common(common),
                other => wire_weaver::call::Error::unavailable(other.to_string()).into(),
            })
        }
    }
}

/// Has the chart `number` show `chart`.
pub(crate) fn set(host: &impl ChartHost, cx: &CallContext, (number, chart): (u32, JsonTextOwned)) -> Reply<()> {
    let store = host.store(cx)?;
    let number = ChartNumber(number);
    let foreign = |tile: &ChartTile| tile.number() == number && !is_of(&store, tile);
    if host.board().tiles().iter().any(|tile| foreign(tile)) {
        return Err(CallError::Api(ChartErrorOwned::NotOpen));
    }
    let (_, spec) = described(&store, &chart.json).map_err(CallError::Api)?;
    host.board().set(number, spec).map_err(|_not_open| CallError::Api(ChartErrorOwned::NotOpen))
}

/// The open charts of the caller's project, or the one of `number` with what was read from it.
pub(crate) fn tiles(host: &impl ChartHost, cx: &CallContext, number: Option<u32>) -> Reply<JsonTextOwned> {
    let store = host.store(cx)?;
    let is_asked = |tile: &ChartTile| number.is_none_or(|number| tile.number() == ChartNumber(number));
    let open = host.board().tiles();
    let told: Vec<Value> = open
        .iter()
        .filter(|tile| is_asked(tile) && is_of(&store, tile))
        .map(|tile| told(tile, number))
        .collect();
    if number.is_some() && told.is_empty() {
        return Err(CallError::Api(ChartErrorOwned::NotOpen));
    }
    text(json!({ "tiles": told }).to_string())
}

/// Whether `tile` shows a track of `store`: a caller learns of the charts of its own project only.
fn is_of(store: &Store, tile: &ChartTile) -> bool {
    let shown = tile.shown().chart;
    let first = shown.as_ref().and_then(|spec| spec.from.first());
    first.is_some_and(|from| store.described(from.track.run).is_ok_and(|run| run.track_by_id(from.track.track).is_some()))
}

/// What `tile` shows; asked for by its number, also what was read from it.
fn told(tile: &ChartTile, number: Option<u32>) -> Value {
    let shown = tile.shown();
    let mut told = json!({
        "number": tile.number().0,
        "chart": shown.chart.map(|spec| spec.json()),
        "problem": shown.problem,
    });
    if number.is_some() {
        told["read"] = shown.read.unwrap_or_default();
    }
    told
}

//! `charts.open`, `charts.set` and `charts.tiles`: the charts of recorded tracks that are open in the app (TL-375).
//!
//! A chart of a network is of a file. Its caller must be allowed to read that file: to open it, and to be told of it.

use crate::area::{ChartHost, Reply, limited, text};
use serde_json::{Value, json};
use sw_api_types::{TrackRef, WidgetSourceOwned};
use sw_capture::eventfull_store::Store;
use sw_capture_api::JsonTextOwned;
use sw_chart_board::{Board, ChartNumber, ChartTile, Described};
use sw_chart_tracks::{CHART_VIEW, Spec, shows};
use sw_charts_api::{ChartErrorOwned, OpenedChartOwned};
use sw_layouts_api::{Layouts as _, WidgetPlace};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;

/// The chart `json` describes, of tracks that `store` holds and that have such a chart, or of a file that the caller of `cx`
/// may read. With its first track; none for one of a file.
fn described((host, cx): (&impl ChartHost, &CallContext), store: &Store, json: &str) -> Result<(Option<TrackRef>, Spec), ChartErrorOwned> {
    let wrong = |field: &str, why: &str| ChartErrorOwned::NotAChart { field: limited(field), why: limited(why) };
    let mut spec = Spec::read(json).map_err(|error| wrong(&error.field, &error.why))?;
    if spec.kind.is_of_file() {
        let file = &mut spec.settings.network.file;
        *file = readable((host, cx), file).map_err(|why| wrong("input.touchstone.file", &why))?;
        return Ok((None, spec));
    }
    for (at, from) in spec.from.iter().enumerate() {
        shows(store, from.track, (spec.kind, &from.fields)).map_err(|lacks| wrong(&format!("tracks.from[{at}]"), &lacks.to_string()))?;
    }
    let first = spec.from.first().map(|from| from.track);
    Ok((Some(first.ok_or_else(|| wrong("tracks.from", "it names no track"))?), spec))
}

/// The whole path of `file`, which the caller of `cx` may read; else why not.
#[cfg(not(target_arch = "wasm32"))]
fn readable((host, cx): (&impl ChartHost, &CallContext), file: &str) -> Result<String, String> {
    let named = crate::NamedFile { path: file, extension: crate::NETWORK_EXTENSION, arg: 0 };
    let path = host.file(cx, sw_actors::Access::Read, named);
    let path = path.map_err(|refused| format!("the caller may not read this file: {refused}"))?;
    let path = path.to_str().filter(|path| path.len() <= sw_chart_tracks::PATH_BYTES_MAX);
    path.map(str::to_owned).ok_or_else(|| "the path of this file is too long, or no text".to_owned())
}

/// The browser gives no files.
#[cfg(target_arch = "wasm32")]
fn readable(_caller: (&impl ChartHost, &CallContext), _file: &str) -> Result<String, String> {
    Err("the browser gives no files".to_owned())
}

/// Opens the chart of `chart` at `place`.
pub(crate) async fn open(
    host: &impl ChartHost,
    cx: &CallContext,
    (chart, place): (JsonTextOwned, Option<WidgetPlace>),
) -> Reply<OpenedChartOwned> {
    let (track, spec) = described((host, cx), &*host.store(cx)?, &chart.json).map_err(CallError::Api)?;
    let source = track.map(WidgetSourceOwned::Track);
    opened((host, cx), (host.board(), spec), (CHART_VIEW, source, place)).await
}

/// Opens the widget of `kind` on `source` at `place`, with `spec` left for it on `board`.
pub(crate) async fn opened<S: Described>(
    (host, cx): (&impl ChartHost, &CallContext),
    (board, spec): (&Board<S>, S),
    (kind, source, place): (&str, Option<WidgetSourceOwned>, Option<WidgetPlace>),
) -> Reply<OpenedChartOwned> {
    let number = board.leave(spec);
    match host.layouts().open_widget(cx, limited(kind), source, place, None, None).await {
        Ok(opened) => Ok(OpenedChartOwned { number: number.0, opened }),
        Err(error) => {
            board.take_back(number);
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
    // first: a caller who is asked for the file of the chart may read it once, and a tile of that file is then theirs to change
    let spec = described((host, cx), &store, &chart.json).map_err(CallError::Api);
    let file = |spec: &Spec| spec.kind.is_of_file().then(|| spec.settings.network.file.clone());
    let given = spec.as_ref().ok().and_then(|(_, spec)| file(spec));
    let is_given = |tile: &ChartTile| given.is_some() && tile.shown().chart.as_ref().and_then(file) == given;
    let foreign = |tile: &ChartTile| tile.number() == number && !is_given(tile) && !is_of((host, cx), &store, tile);
    if host.board().tiles().iter().any(|tile| foreign(tile)) {
        return Err(CallError::Api(ChartErrorOwned::NotOpen));
    }
    let (_, spec) = spec?;
    host.board().set(number, spec).map_err(|_not_open| CallError::Api(ChartErrorOwned::NotOpen))
}

/// The open charts of the caller's project, or the one of `number` with what was read from it.
pub(crate) fn tiles(host: &impl ChartHost, cx: &CallContext, number: Option<u32>) -> Reply<JsonTextOwned> {
    let store = host.store(cx)?;
    let is_asked = |at: ChartNumber| number.is_none_or(|number| at == ChartNumber(number));
    let of_tracks = host.board().tiles();
    let of_tracks = of_tracks.iter().filter(|tile| is_asked(tile.number()) && is_of((host, cx), &store, tile));
    let of_tables = crate::table_tiles::of_project(host.table_board(), store.project().id());
    let of_tables = of_tables.iter().filter(|tile| is_asked(tile.number()));
    let mut found: Vec<(ChartNumber, Value)> = of_tracks
        .map(|tile| (tile.number(), told(tile, number, Spec::json)))
        .chain(of_tables.map(|tile| (tile.number(), told(tile, number, crate::table_tiles::json))))
        .collect();
    // in the order they opened, whatever each is of
    found.sort_by_key(|(at, _)| *at);
    let told: Vec<Value> = found.into_iter().map(|(_, told)| told).collect();
    if number.is_some() && told.is_empty() {
        return Err(CallError::Api(ChartErrorOwned::NotOpen));
    }
    text(json!({ "tiles": told }).to_string())
}

/// Whether `tile` shows a track of `store`, or a file that the caller of `cx` may read: a caller learns of no other chart.
fn is_of(caller: (&impl ChartHost, &CallContext), store: &Store, tile: &ChartTile) -> bool {
    let shown = tile.shown().chart;
    if let Some(spec) = shown.as_ref().filter(|spec| spec.kind.is_of_file()) {
        return readable(caller, &spec.settings.network.file).is_ok();
    }
    let first = shown.as_ref().and_then(|spec| spec.from.first());
    first.is_some_and(|from| store.described(from.track.run).is_ok_and(|run| run.track_by_id(from.track.track).is_some()))
}

/// What `tile` shows; asked for by its number, also what was read from it.
fn told<S: Clone>(tile: &ChartTile<S>, number: Option<u32>, json: impl Fn(&S) -> Value) -> Value {
    let shown = tile.shown();
    let mut told = json!({
        "number": tile.number().0,
        "chart": shown.chart.as_ref().map(json),
        "problem": shown.problem,
    });
    if number.is_some() {
        told["read"] = shown.read.unwrap_or_default();
    }
    told
}

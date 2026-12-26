//! `charts`: charts of numbers from their descriptions, read or drawn to a file (AI-43).
//!
//! A chart belongs to no project and needs no window. Making one can take a while, so it runs on a thread of its own, at
//! most [CHARTS_MAX] at once. The files a description names are read as far as the caller reads files (AI-9), and one is
//! written only where the caller may write.

use crate::{DocError, Figure};
use eventfull_dataset::TableSource;
use serde_json::Map;
#[cfg(not(target_arch = "wasm32"))]
use std::cell::RefCell;
#[cfg(not(target_arch = "wasm32"))]
use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use sw_actors::Access;
use sw_actors::clipped;
use sw_capture::eventfull_store::Store;
use sw_capture_api::{JsonTextOwned, READ_REPLY_MAX};
use sw_chart_board::{Board, TableSpec};
use sw_chart_tables::Tables;
use sw_charts_api::{CHART_ABOUT_MAX, CHART_KIND_MAX, CHART_KINDS_MAX, CHART_PATH_MAX, ChartErrorOwned, ChartKindOwned, OpenedChartOwned};
use sw_layouts_api::{Layouts, WidgetPlace};
#[cfg(not(target_arch = "wasm32"))]
use sw_session_api::SessionError;
use sw_session_host::at_once::AtOnce;
use sw_session_host::host::{Tasks, blocking};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// What the thread that makes a chart is called.
pub(crate) const CHART_TASK: &str = "sw-chart";

/// Most charts made at once, for all callers.
pub(crate) const CHARTS_MAX: u8 = 4;

/// What the face puts around an answer, `{"Ok":..}`, in bytes.
const ENVELOPE_JSON_MAX: usize = 64;

/// Longest answer, in bytes.
const ANSWER_JSON_MAX: usize = READ_REPLY_MAX - ENVELOPE_JSON_MAX;

/// What a command on charts answers.
pub(crate) type Reply<T> = Result<T, CallError<ChartErrorOwned>>;

/// What the area needs of the app that serves it; a clone leads to the same app.
pub trait ChartHost: Clone + Send + Sync + 'static {
    /// Where a chart is made.
    fn tasks(&self) -> &dyn Tasks;

    /// The charts being made, of all callers.
    fn charts(&self) -> &AtOnce;

    /// The file `named` for the caller of `cx`, where they may `access` it.
    ///
    /// # Errors
    ///
    /// [SessionError::PathRefused] where they may not, and why the name is none.
    #[cfg(not(target_arch = "wasm32"))]
    fn file(&self, cx: &CallContext, access: Access, named: NamedFile<'_>) -> Result<PathBuf, CallError<SessionError>>;

    /// The open charts of recorded tracks.
    fn board(&self) -> &Board;

    /// The open charts of tables.
    fn table_board(&self) -> &Board<TableSpec>;

    /// The recordings of the project of the caller of `cx`.
    ///
    /// # Errors
    ///
    /// Where the caller is on no project.
    fn store(&self, cx: &CallContext) -> Result<Arc<Store>, Error>;

    /// The `layouts` area, which opens the tile of a chart.
    fn layouts(&self) -> impl Layouts + Send + Sync;
}

/// A file that a call names.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy)]
pub struct NamedFile<'a> {
    /// The path as it was given; a relative one begins in the projects folder.
    pub path: &'a str,
    /// The extension it takes where it has none.
    pub extension: &'a str,
    /// The argument that holds it, from 0.
    pub arg: u8,
}

/// The `charts` area, as the app `H` serves it.
pub struct ChartsArea<H> {
    host: H,
}

impl<H: ChartHost> ChartsArea<H> {
    /// The area on `host`.
    pub fn new(host: H) -> Self {
        Self { host }
    }

    /// What `work` makes of the chart that `chart` describes, on a thread, for the caller of `cx`.
    async fn made(
        &self,
        cx: &CallContext,
        chart: JsonTextOwned,
        work: impl FnOnce(&Figure) -> Result<String, ChartErrorOwned> + Send + 'static,
    ) -> Reply<JsonTextOwned> {
        let place = self.host.charts().place(CHARTS_MAX).ok_or(CallError::Api(ChartErrorOwned::Busy))?;
        let (host, cx) = (self.host.clone(), *cx);
        let answered = blocking(self.host.tasks(), CHART_TASK, move || {
            let _place = place;
            let figure = figure(&host, cx, &chart.json).map_err(|error| not_a_chart(&error))?;
            work(&figure)
        });
        let json = answered.await?.map_err(CallError::Api)?;
        text(json)
    }

    /// The file the caller may write a chart to, and its format.
    #[cfg(not(target_arch = "wasm32"))]
    fn file(&self, cx: &CallContext, path: &str) -> Reply<(PathBuf, crate::Format)> {
        let format = crate::Format::of(std::path::Path::new(path)).ok_or(CallError::Api(ChartErrorOwned::UnknownFormat))?;
        let named = NamedFile { path, extension: format.extension(), arg: 1 };
        let file = self.host.file(cx, Access::Write, named).map_err(|why| match why {
            CallError::Api(_) => CallError::Api(ChartErrorOwned::PathRefused),
            CallError::Common(common) => CallError::Common(common),
            other => Error::unavailable(other.to_string()).into(),
        })?;
        Ok((file, format))
    }
}

/// The chart of the description `json`; the files it names are looked for as the caller of `cx` reads files, the tables in
/// the project that caller is on.
#[cfg(not(target_arch = "wasm32"))]
fn figure(host: &impl ChartHost, cx: CallContext, json: &str) -> Result<Figure, DocError> {
    // a chart may use one file more than once, which the caller was asked about once
    let found = RefCell::new(BTreeMap::<String, PathBuf>::new());
    let find = |name: &str| {
        if let Some(file) = found.borrow().get(name) {
            return Ok(file.clone());
        }
        let named = NamedFile { path: name, extension: crate::TABLE_EXTENSION, arg: 0 };
        let file = host
            .file(&cx, Access::Read, named)
            .map_err(|refused| crate::FileError(format!("the caller may not read this file: {refused}")))?;
        found.borrow_mut().insert(name.to_owned(), file.clone());
        Ok(file)
    };
    let files = crate::Files(find);
    Figure::read(json, &Tables { find: |path: &str| table(host, &cx, path), files })
}

/// The chart of the description `json`; the browser gives no files.
#[cfg(target_arch = "wasm32")]
fn figure(host: &impl ChartHost, cx: CallContext, json: &str) -> Result<Figure, DocError> {
    let files = crate::NoFiles;
    Figure::read(json, &Tables { find: |path: &str| table(host, &cx, path), files })
}

/// The table at `path` of the project that the caller of `cx` is on.
fn table(host: &impl ChartHost, cx: &CallContext, path: &str) -> Result<Arc<dyn TableSource>, crate::FileError> {
    let store = host
        .store(cx)
        .map_err(|error| crate::FileError(format!("no project to look for the table in: {error}")))?;
    sw_chart_tables::stored(&store, path)
}

/// Draws `figure` to the new file `file`, and what was read from it, with the file's path.
#[cfg(not(target_arch = "wasm32"))]
fn drawn(figure: &Figure, (file, format): &(PathBuf, crate::Format)) -> Result<String, ChartErrorOwned> {
    let not_drawn = |error: crate::FigureError| ChartErrorOwned::NotDrawn { why: limited(&error.to_string()) };
    let picture = figure.draw(*format).map_err(not_drawn)?;
    let first = Map::from_iter([
        ("path".to_owned(), file.display().to_string().into()),
        ("names_left_out".to_owned(), picture.names_left_out.into()),
    ]);
    // before it is written: a chart without an answer leaves no file
    let answer = figure.json(&first, ANSWER_JSON_MAX).ok_or(ChartErrorOwned::TooLong)?;
    sw_session_host::new_file::write(file, &picture.bytes).map_err(|error| {
        let why = error.to_string();
        logweaver_marks::warn!(name: "chart.unwritten", "a chart was not written: {why}", why: str = sw_session_host::calls::cut(&why, 96));
        ChartErrorOwned::NotWritten
    })?;
    Ok(answer)
}

/// `value` as a text of the contract, cut where it is longer.
pub(crate) fn limited<const MAX: usize>(value: &str) -> MaxLen<String, MAX> {
    MaxLen::new(clipped(value, MAX)).expect("clipped to its most")
}

/// Why a description is none, as the contract tells it.
pub(crate) fn not_a_chart(error: &DocError) -> ChartErrorOwned {
    ChartErrorOwned::NotAChart {
        field: limited(&error.field),
        why: limited(&error.why.to_string()),
    }
}

/// `json` as an answer.
pub(crate) fn text(json: String) -> Reply<JsonTextOwned> {
    let json = MaxLen::new(json).map_err(|_too_long| CallError::Api(ChartErrorOwned::TooLong))?;
    Ok(JsonTextOwned { json })
}

impl<H: ChartHost> sw_charts_api::Charts for ChartsArea<H> {
    async fn kinds(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<ChartKindOwned>, CHART_KINDS_MAX>> {
        let told = |kind: &crate::Kind| ChartKindOwned {
            name: limited(kind.name),
            group: limited(kind.group),
            about: limited::<CHART_ABOUT_MAX>(kind.text),
        };
        let kinds: Vec<_> = crate::kinds().iter().take(CHART_KINDS_MAX).map(told).collect();
        Ok(MaxLen::new(kinds).expect("cut to CHART_KINDS_MAX"))
    }

    async fn describe(&self, _cx: &CallContext, kind: MaxLen<String, CHART_KIND_MAX>) -> Reply<JsonTextOwned> {
        let told = crate::description(&kind).ok_or(CallError::Api(ChartErrorOwned::UnknownKind))?;
        text(told.to_string())
    }

    async fn read(&self, cx: &CallContext, chart: JsonTextOwned) -> Reply<JsonTextOwned> {
        let told = |figure: &Figure| figure.json(&Map::new(), ANSWER_JSON_MAX).ok_or(ChartErrorOwned::TooLong);
        self.made(cx, chart, told).await
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn draw(&self, cx: &CallContext, chart: JsonTextOwned, path: MaxLen<String, CHART_PATH_MAX>) -> Reply<JsonTextOwned> {
        let file = self.file(cx, &path)?;
        self.made(cx, chart, move |figure| drawn(figure, &file)).await
    }

    #[cfg(target_arch = "wasm32")]
    async fn draw(&self, _cx: &CallContext, _chart: JsonTextOwned, _path: MaxLen<String, CHART_PATH_MAX>) -> Reply<JsonTextOwned> {
        Err(Error::unavailable("the browser gives no files").into())
    }

    async fn open(&self, cx: &CallContext, chart: JsonTextOwned, place: Option<WidgetPlace>) -> Reply<OpenedChartOwned> {
        if crate::table_tiles::is_of_table(&chart.json) {
            return crate::table_tiles::open(&self.host, cx, (chart, place)).await;
        }
        crate::tiles::open(&self.host, cx, (chart, place)).await
    }

    async fn set(&self, cx: &CallContext, number: u32, chart: JsonTextOwned) -> Reply<()> {
        if crate::table_tiles::is_of_table(&chart.json) {
            return crate::table_tiles::set(&self.host, cx, (number, chart)).await;
        }
        crate::tiles::set(&self.host, cx, (number, chart))
    }

    async fn tiles(&self, cx: &CallContext, number: Option<u32>) -> Reply<JsonTextOwned> {
        crate::tiles::tiles(&self.host, cx, number)
    }
}

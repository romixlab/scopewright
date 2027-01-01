//! What the panel asks of the session: the bus on the device of its role, the stream of its frames, a frame sent, and the
//! files of the project it reads and writes.

use egui::{Context, Id};
use futures_lite::{Stream, StreamExt as _, stream};
use std::sync::{Arc, Mutex, PoisonError};
use sw_api::Caller;
use sw_api::sw_api_types::{DataPathOwned, SourceRefOwned};
use sw_api::sw_session_api::{AttachmentId, Can as _, Session as _};
use sw_can::{BusItem, item_path};
use sw_tree::Path;
use sw_tree::device::{self, Reached, Target};
use ve_basics::calls::im_promise::Promise;
use wire_weaver::by_path::PathOp;
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::stream::Positioned;
use ww_api::prelude::MaxLen;
use ww_can_bus::FrameOwned;
use ww_si::Bytes;

use crate::status::{self, Running};

/// Where the bus stands.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Reach {
    /// No device is connected under the role.
    Absent,
    /// The device is connected and has the bus.
    Up(Bus),
}

/// The bus of a connected device.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Bus {
    /// Its device, and the API the paths were read from.
    pub(crate) target: Target,
    /// The path of the stream of its received frames.
    pub(crate) rx: Vec<u32>,
    /// The path of its state; `None` for a device that leaves it out.
    pub(crate) status: Option<Vec<u32>>,
    /// How it runs, or why the device does not tell.
    pub(crate) running: Result<Running, String>,
}

/// What a finished request gave; each the error's text when it failed.
pub(crate) enum Done {
    /// The bus as now reached.
    Loaded(Result<Reach, String>),
    /// The frame was sent.
    Sent(Result<(), String>),
    /// The frame is on a timer.
    Started(Result<(), String>),
    /// The timers were stopped.
    Stopped(Result<(), String>),
    /// The signals are on the timeline: the decoder, and what else is to be said.
    Attached(Result<(AttachmentId, String), String>),
}

/// Reaches the bus at `path` ("can\[0\]") of the device of `role`.
pub(crate) async fn load(api: Caller, role: String, path: String) -> Done {
    Done::Loaded(reach(api, role, &path).await)
}

async fn reach(api: Caller, role: String, path: &str) -> Result<Reach, String> {
    let tagged = match device::reach(api.clone(), role.clone()).await.map_err(|error| error.to_string())? {
        Reached::Absent => return Ok(Reach::Absent),
        Reached::Up { model: None, .. } => return Err("the device answers no introspection of its API".to_owned()),
        Reached::Up { model: Some(tagged), .. } => tagged,
    };
    let model = &tagged.model;
    let target = Target::new(role, &tagged);
    let at = Path::parse(path, model).map_err(|error| format!("{path}: {error}"))?.wire();
    let rx = item_path(model, &at, BusItem::Rx).ok_or_else(|| format!("{path} is no CAN bus"))?;
    let config = item_path(model, &at, BusItem::Config);
    let capabilities = item_path(model, &at, BusItem::Capabilities);
    Ok(Reach::Up(Bus {
        rx,
        status: item_path(model, &at, BusItem::Status),
        running: status::running(&api, &target, config, capabilities).await,
        target,
    }))
}

/// Sends `frame` once on `bus`.
pub(crate) async fn send(api: Caller, bus: SourceRefOwned, frame: FrameOwned) -> Done {
    let session = api.session();
    let sent = session.can().send(&api.cx(), bus, frame).await;
    Done::Sent(sent.map_err(|error| error.to_string()))
}

/// What the bus's `rx` stream gives.
pub(crate) enum Rx {
    /// One of its items.
    Item(Result<Positioned<Vec<u8>>, Error>),
    /// It did not open, for this reason.
    Refused(String),
}

/// Opens the stream at `path` of `target`, then gives its items.
pub(crate) fn rx(api: Caller, target: Target, path: Vec<u32>) -> impl Stream<Item = Rx> + Send + use<> {
    let opened = async move {
        let answer = device::request(api, target, path, PathOp::Open(Vec::new())).await;
        let items = answer.map_err(|error| error.to_string())?.into_positioned();
        items.map_err(|error| error.to_string())
    };
    stream::once_future(opened).flat_map(|opened| match opened {
        Ok(items) => items.map(Rx::Item).boxed(),
        Err(why) => stream::once(Rx::Refused(why)).boxed(),
    })
}

/// `path` as the project's Data names it.
pub(crate) fn data_path(path: &str) -> Result<DataPathOwned, String> {
    MaxLen::new(path.to_owned())
        .map(DataPathOwned)
        .map_err(|_long| format!("the path {path} is too long"))
}

/// The bytes of the file at `path` of the project; `None` when nothing lies there. A file longer than `len_max` is refused.
pub(crate) fn read_file<'a>(api: &'a Caller, path: &'a str, len_max: Bytes<u64>) -> BoxFuture<'a, Result<Option<Vec<u8>>, String>> {
    Box::pin(async move {
        let read = sw_panels::read_file(api, &data_path(path)?, len_max).await;
        read.map_err(|why| why.to_string())
    })
}

/// Puts `bytes` as the file at `path` of the project; unless it may `replace` what lies there, a path in use is refused.
pub(crate) fn put_file<'a>(api: &'a Caller, path: &'a str, bytes: &'a [u8], replace: bool) -> BoxFuture<'a, Result<(), String>> {
    Box::pin(async move {
        let put = sw_panels::put_file(api, &data_path(path)?, bytes, replace).await;
        put.map_err(|why| why.to_string())
    })
}

/// Whether a call left behind is still on its way.
type Going = Box<dyn FnMut() -> bool + Send>;

/// The calls that go on without the panel that made them.
type Outliving = Arc<Mutex<Vec<Going>>>;

/// Keeps `call` in the window of `ctx` until it is answered: a panel that goes would cancel it.
pub(crate) fn outlive<T: Send + 'static, E: Send + 'static>(ctx: &Context, mut call: Promise<T, E>) {
    if !call.is_waiting() {
        return;
    }
    let all: Outliving = ctx.data_mut(|data| data.get_temp_mut_or_default::<Outliving>(Id::unique("sw_can_ui outliving")).clone());
    let mut all = all.lock().unwrap_or_else(PoisonError::into_inner);
    all.retain_mut(|going| going());
    all.push(Box::new(move || call.is_waiting()));
}

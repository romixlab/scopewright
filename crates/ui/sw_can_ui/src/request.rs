//! What the panel asks of the session: the bus on the device of its role, the stream of its frames, a frame sent, and the
//! files of the project it reads and writes.

use egui::{Context, Id};
use futures_lite::{Stream, StreamExt as _, stream};
use std::sync::{Arc, Mutex, PoisonError};
use sw_api::Caller;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, RoleOwned, SourceRefOwned};
use sw_api::sw_data_api::{Data as _, DataError, NewPartOwned, PART_BYTES_MAX, PartContentOwned, PartWanted, PathError};
use sw_api::sw_session_api::{AttachmentId, Can as _, Session as _};
use sw_can::{BusItem, item_path};
use sw_tree::Path;
use sw_tree::device::{self, Reached};
use ve_basics::calls::im_promise::Promise;
use wire_weaver::by_path::PathOp;
use wire_weaver::call::{BoxFuture, CallError, Error};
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

/// The source `path` of the device of `role`, as the session names it.
pub(crate) fn source(role: &str, path: &str) -> Result<SourceRefOwned, String> {
    let role = MaxLen::new(role.to_owned()).map_err(|_long| "the role's name is too long".to_owned())?;
    let path = MaxLen::new(path.to_owned()).map_err(|_long| "the path of the bus is too long".to_owned())?;
    Ok(SourceRefOwned { role: RoleOwned(role), path })
}

/// Reaches the bus at `path` ("can\[0\]") of the device of `role`.
pub(crate) async fn load(api: Caller, role: String, path: String) -> Done {
    Done::Loaded(reach(api, role, &path).await)
}

async fn reach(api: Caller, role: String, path: &str) -> Result<Reach, String> {
    let model = match device::reach(api.clone(), role.clone()).await.map_err(|error| error.to_string())? {
        Reached::Absent => return Ok(Reach::Absent),
        Reached::Up { model: None, .. } => return Err("the device answers no introspection of its API".to_owned()),
        Reached::Up { model: Some(model), .. } => model,
    };
    let at = Path::parse(path, &model).map_err(|error| format!("{path}: {error}"))?.wire();
    let rx = item_path(&model, &at, BusItem::Rx).ok_or_else(|| format!("{path} is no CAN bus"))?;
    let config = item_path(&model, &at, BusItem::Config);
    let capabilities = item_path(&model, &at, BusItem::Capabilities);
    Ok(Reach::Up(Bus {
        rx,
        status: item_path(&model, &at, BusItem::Status),
        running: status::running(&api, &role, config, capabilities).await,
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

/// Opens the stream at `path` of the device of `role`, then gives its items.
pub(crate) fn rx(api: Caller, role: String, path: Vec<u32>) -> impl Stream<Item = Rx> + Send + use<> {
    let opened = async move {
        let answer = device::request(api, role, path, PathOp::Open(Vec::new())).await;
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
        let at = DataRefOwned { place: DataPlaceOwned::Project, path: data_path(path)? };
        let mut bytes = Vec::new();
        let mut wanted = Some(PartWanted::BytesFrom(Bytes::new(0)));
        while let Some(part) = wanted {
            let part = match api.data().read_file(&api.cx(), at.clone(), part).await {
                Ok(part) => part,
                Err(CallError::Api(DataError::Path { why: PathError::NothingThere })) => return Ok(None),
                Err(why) => return Err(why.to_string()),
            };
            match &part.content {
                PartContentOwned::Bytes(more) => bytes.extend_from_slice(more),
                PartContentOwned::Text(more) => bytes.extend_from_slice(more.as_bytes()),
                PartContentOwned::Unknown(_) => return Err("the file came in a form this version does not know".to_owned()),
            }
            if bytes.len() as u64 > len_max.get() {
                return Err(format!("{path} is longer than {len_max}"));
            }
            wanted = part.next;
        }
        Ok(Some(bytes))
    })
}

/// Puts `bytes` as the file at `path` of the project; unless it may `replace` what lies there, a path in use is refused.
pub(crate) fn put_file<'a>(api: &'a Caller, path: &'a str, bytes: &'a [u8], replace: bool) -> BoxFuture<'a, Result<(), String>> {
    Box::pin(async move {
        let path = data_path(path)?;
        let mut at = 0_u64;
        let mut rest = bytes;
        loop {
            // a file without a byte is one empty part
            let (part, after) = rest.split_at(rest.len().min(PART_BYTES_MAX));
            rest = after;
            let content = MaxLen::new(part.to_vec()).map_err(|error| error.to_string())?;
            let new = NewPartOwned {
                path: path.clone(),
                at: Bytes::new(at),
                content: PartContentOwned::Bytes(content),
                is_last: rest.is_empty(),
                replace,
                whole: (at == 0).then_some(Bytes::new(bytes.len() as u64)),
            };
            at = api.data().put_file(&api.cx(), new).await.map_err(|error| error.to_string())?.get();
            if rest.is_empty() {
                break;
            }
        }
        Ok(())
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

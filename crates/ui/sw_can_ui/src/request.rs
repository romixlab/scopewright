//! What the panel asks of the session: the bus on the device of its role, the stream of its frames, and a frame sent.

use futures_lite::{Stream, StreamExt as _, stream};
use sw_api::Caller;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
use sw_api::sw_session_api::{Can as _, Session as _};
use sw_can::{BusItem, item_path};
use sw_tree::Path;
use sw_tree::device::{self, Reached};
use wire_weaver::CallContext;
use wire_weaver::by_path::PathOp;
use wire_weaver::call::Error;
use wire_weaver::stream::Positioned;
use ww_api::prelude::MaxLen;
use ww_can_bus::FrameOwned;

/// Where the bus stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reach {
    /// No device is connected under the role.
    Absent,
    /// The device is connected and has the bus, whose received frames are the stream at this path.
    Up { rx: Vec<u32> },
}

/// What a finished request gave; each the error's text when it failed.
pub(crate) enum Done {
    /// The bus as now reached.
    Loaded(Result<Reach, String>),
    /// The frame was sent.
    Sent(Result<(), String>),
}

/// Reaches the bus at `path` ("can\[0\]") of the device of `role`.
pub(crate) async fn load(api: Caller, role: String, path: String) -> Done {
    Done::Loaded(reach(api, role, &path).await)
}

async fn reach(api: Caller, role: String, path: &str) -> Result<Reach, String> {
    let model = match device::reach(api, role).await.map_err(|error| error.to_string())? {
        Reached::Absent => return Ok(Reach::Absent),
        Reached::Up { model: None, .. } => return Err("the device answers no introspection of its API".to_owned()),
        Reached::Up { model: Some(model), .. } => model,
    };
    let at = Path::parse(path, &model).map_err(|error| format!("{path}: {error}"))?.wire();
    let rx = item_path(&model, &at, BusItem::Rx).ok_or_else(|| format!("{path} is no CAN bus"))?;
    Ok(Reach::Up { rx })
}

/// Sends `frame` once on the bus at `path` of the device of `role`.
pub(crate) async fn send(api: Caller, role: String, path: String, frame: FrameOwned) -> Done {
    let sent = async {
        let role = RoleOwned(MaxLen::new(role).map_err(|_long| "the role's name is too long")?);
        let bus = SourceRefOwned {
            role,
            path: MaxLen::new(path).map_err(|_long| "the path of the bus is too long")?,
        };
        let session = api.session();
        let sent = session.can().send(&CallContext::local(), bus, frame).await;
        sent.map_err(|error| error.to_string())
    };
    Done::Sent(sent.await)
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

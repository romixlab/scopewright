//! `session.can`: a frame sent on a CAN bus, once (CAN-7). [crate::can_timers] sends one again and again.
//!
//! Sending is one item of the bus's `tx` sink, given to the role's slot like any other caller's, so it leaves its act and
//! takes its turn. Nothing here configures a bus.

use crate::host::RecordHost;
use std::sync::Arc;
use sw_api_types::{LookupError, SourceRefOwned};
use sw_can::BusItem;
use sw_session_api::SessionError;
use sw_session_host::calls::{invalid, wrong_state};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath as _, PathOp};
use wire_weaver::call::{CallError, Error, item_source};
use wire_weaver::slot::MountCell;
use ww_can_bus::FrameOwned;

/// What a frame whose device is away is refused with.
const AWAY: &str = "the device of this bus is not connected";

/// Where a frame goes, and its bytes: found and checked once, sent as often as wanted.
pub(crate) struct Sending {
    mount: Arc<MountCell>,
    /// The path of the bus's `tx` sink.
    sink: Vec<u32>,
    /// The item of the sink.
    item: Vec<u8>,
}

impl Sending {
    /// `frame` ready to be sent on `bus`.
    ///
    /// # Errors
    ///
    /// When the frame is none a bus carries, or the bus or its device is not there.
    pub(crate) fn new<H: RecordHost>(process: &H, bus: &SourceRefOwned, frame: FrameOwned) -> Result<Self, CallError<SessionError>> {
        sw_can::check(&frame).map_err(|fault| invalid(1, &fault.to_string()))?;
        let slots = process.devices().mounted();
        let slot = slots.into_iter().find(|(role, _)| role == bus.role.0.as_str());
        let (_, mount) = slot.ok_or_else(|| unknown(LookupError::UnknownRole))?;
        let api = mount.backend().and_then(|backend| backend.api()).ok_or_else(|| wrong_state(AWAY))?;
        let at = sw_tree::Path::parse(bus.path.as_str(), &api).ok();
        let sink = at.and_then(|at| sw_can::item_path(&api, &at.wire(), BusItem::Tx));
        let item = sw_can::tx_item(frame).map_err(|error| Error::internal(error.to_string()))?;
        Ok(Self {
            mount,
            sink: sink.ok_or_else(|| unknown(LookupError::UnknownSource))?,
            item,
        })
    }

    /// Sends the frame once for the caller of `cx`; ready when the device took it.
    ///
    /// # Errors
    ///
    /// Those of the device.
    pub(crate) async fn send(&self, cx: &CallContext) -> Result<(), Error> {
        let op = PathOp::Sink(item_source(futures_lite::stream::iter([self.item.clone()])));
        self.mount.request(cx, &self.sink, op).await.map(drop)
    }
}

/// Sends `frame` once on `bus` for the caller of `cx`.
///
/// # Errors
///
/// When the frame is none a bus carries, the bus or its device is not there, or the device refuses.
pub async fn send<H: RecordHost>(
    process: &H,
    cx: &CallContext,
    bus: &SourceRefOwned,
    frame: FrameOwned,
) -> Result<(), CallError<SessionError>> {
    Sending::new(process, bus, frame)?.send(cx).await?;
    Ok(())
}

fn unknown(lookup: LookupError) -> CallError<SessionError> {
    CallError::Api(SessionError::Lookup { lookup })
}

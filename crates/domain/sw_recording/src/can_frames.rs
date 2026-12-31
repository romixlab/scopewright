//! `session.can`: a frame sent on a CAN bus, once (CAN-7). [crate::can_timers] sends one again and again.
//!
//! Sending is one item of the bus's `tx` sink, given to the role's slot like any other caller's, so it takes its turn.
//! Nothing here configures a bus.

use crate::host::RecordHost;
use std::sync::{Arc, Weak};
use sw_api_types::{LookupError, SourceRefOwned};
use sw_can::BusItem;
use sw_session_api::SessionError;
use sw_session_host::calls::{invalid, wrong_state};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath as _, PathOp};
use wire_weaver::call::{CallError, Error, ErrorKind, item_source};
use wire_weaver::slot::{BuiltFor, MountBackend, MountCell};
use ww_can_bus::FrameOwned;

/// What a frame whose device is away is refused with.
const AWAY: &str = "the device of this bus is not connected";

/// Where a frame goes, and its bytes: found and checked once, sent as often as wanted.
pub(crate) struct Sending {
    mount: Arc<MountCell>,
    /// The device the bus was found on. Weak, so that it closes; a frame never goes to the next one in its slot.
    device: Weak<dyn MountBackend>,
    /// The API the paths were found in: the device takes a frame for no other.
    built_for: BuiltFor,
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
        let device = mount.backend().ok_or_else(|| wrong_state(AWAY))?;
        // the tag before the API: of one that changes in between, the paths are refused
        let built_for = device.api_tag().map_or(BuiltFor::Untagged, BuiltFor::Api);
        let api = device.api().ok_or_else(|| wrong_state(AWAY))?;
        let at = sw_tree::Path::parse(bus.path.as_str(), &api).ok();
        let sink = at.and_then(|at| sw_can::item_path(&api, &at.wire(), BusItem::Tx));
        let item = sw_can::tx_item(frame).map_err(|error| Error::internal(error.to_string()))?;
        Ok(Self {
            mount,
            device: Arc::downgrade(&device),
            built_for,
            sink: sink.ok_or_else(|| unknown(LookupError::UnknownSource))?,
            item,
        })
    }

    /// Checks that the device has the bus, by a read of its state for the caller of `cx`: the API tells an array of buses,
    /// not how many there are. Nothing is sent.
    ///
    /// # Errors
    ///
    /// When there is no such bus, the device left or does not answer.
    pub(crate) async fn check_bus(&self, cx: &CallContext) -> Result<(), CallError<SessionError>> {
        let device = self.device().ok_or_else(|| wrong_state(AWAY))?;
        let api = device.api().ok_or_else(|| wrong_state(AWAY))?;
        let bus = self.sink.split_last().map_or(&[][..], |(_, bus)| bus);
        // a device that leaves its state out is asked nothing
        let Some(status) = sw_can::item_path(&api, bus, BusItem::Status) else {
            return Ok(());
        };
        match device.request_for(cx, self.built_for, &status, PathOp::Read).await {
            Ok(_) => Ok(()),
            Err(error) if error.kind() == ErrorKind::Unimplemented => Err(unknown(LookupError::UnknownSource)),
            Err(error) => Err(error.into()),
        }
    }

    /// The device of the bus while it is still in its slot; `None` once it left, also when it or another came since.
    pub(crate) fn device(&self) -> Option<Arc<dyn MountBackend>> {
        self.mount.backend().filter(|now| Weak::ptr_eq(&Arc::downgrade(now), &self.device))
    }

    /// Whether it goes on the same bus as `other`.
    pub(crate) fn shares_bus(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.mount, &other.mount) && self.sink == other.sink
    }

    /// Sends the frame once for the caller of `cx`; ready when the device took it.
    ///
    /// # Errors
    ///
    /// Those of the device, and [ErrorKind::Unavailable] once it left.
    pub(crate) async fn send(&self, cx: &CallContext) -> Result<(), Error> {
        let op = PathOp::Sink(item_source(futures_lite::stream::iter([self.item.clone()])));
        let device = self.device().ok_or_else(|| Error::unavailable(AWAY))?;
        device.request_for(cx, self.built_for, &self.sink, op).await.map(drop)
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

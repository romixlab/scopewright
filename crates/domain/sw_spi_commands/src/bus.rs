//! An SPI bus of a mounted device, and its monitor.

use std::sync::Arc;
use sw_api_types::{LookupError, SourceRefOwned};
use sw_recording::RecordHost;
use sw_session_api::SessionError;
use sw_session_host::calls::{invalid, wrong_state};
use sw_spi::{SPI_CRATE, SPI_TRAIT};
use wire_weaver::CallContext;
use wire_weaver::by_path::{PathAnswer, PathOp, decode, encode};
use wire_weaver::call::{CallError, Error, ErrorKind, ItemStream};
use wire_weaver::slot::{BuiltFor, MountBackend};
use wire_weaver::stream::Positioned;
use ww_self::{ApiBundleOwned, ApiItemKindOwned};
use ww_spi::{SpiError, SpiMonitorConfig};

/// The stream of `ww_spi::Spi` that sees every transfer on the bus.
const MONITOR: &str = "monitor";

/// What a bus whose device is away is refused with.
const AWAY: &str = "the device of this bus is not connected";
/// What a bus that cannot be watched is refused with.
const NO_MONITOR: &str = "the device has no monitor on this bus";

/// The frames of a monitor, each as its bytes.
pub(crate) type Frames = ItemStream<Positioned<Vec<u8>>>;

/// A bus with a monitor.
pub(crate) struct Bus {
    /// The device; a call after it left fails, and never goes to the next one in its slot.
    device: Arc<dyn MountBackend>,
    /// The API the path was found in: the device takes a call for no other.
    built_for: BuiltFor,
    /// Where the monitor lies.
    monitor: Vec<u32>,
}

impl Bus {
    /// The bus `source` names.
    ///
    /// # Errors
    ///
    /// When there is none, its device is away, or the device cannot watch it.
    pub(crate) fn find<H: RecordHost>(process: &H, source: &SourceRefOwned) -> Result<Self, CallError<SessionError>> {
        let slot = process.devices().mounted().into_iter().find(|(role, _)| role == source.role.0.as_str());
        let (_, mount) = slot.ok_or_else(|| unknown(LookupError::UnknownRole))?;
        let device = mount.backend().ok_or_else(|| wrong_state(AWAY))?;
        // the tag before the API: of one that changes in between, the path is refused
        let built_for = device.api_tag().map_or(BuiltFor::Untagged, BuiltFor::Api);
        let api = device.api().ok_or_else(|| wrong_state(AWAY))?;
        let at = sw_tree::Path::parse(source.path.as_str(), &api).map(|at| at.wire()).ok();
        let monitor = monitor_of(&api, &at.ok_or_else(|| unknown(LookupError::UnknownSource))?)?;
        Ok(Self { device, built_for, monitor })
    }

    /// The device it is on.
    pub(crate) fn device(&self) -> &Arc<dyn MountBackend> {
        &self.device
    }

    /// Opens the monitor, which reads the bus as `config` says until the frames are dropped.
    ///
    /// # Errors
    ///
    /// The device's refusal: the monitor is in use, or cannot read the bus that way.
    pub(crate) async fn watch(&self, cx: &CallContext, config: &SpiMonitorConfig) -> Result<Frames, CallError<SessionError>> {
        let open = PathOp::Open(encode(config)?);
        let answer = self.device.request_for(cx, self.built_for, &self.monitor, open).await;
        let answer = answer.map_err(|error| match error.kind() {
            // an index past the end of an array of buses
            ErrorKind::Unimplemented => unknown(LookupError::UnknownSource),
            _ => error.into(),
        })?;
        match answer {
            PathAnswer::Bytes(refused) => match decode::<Result<(), SpiError>>(&refused)? {
                Err(error) => Err(invalid(1, &format!("the bus says: {error}"))),
                Ok(()) => Err(Error::internal("the device opened no stream").into()),
            },
            opened => Ok(opened.into_positioned()?),
        }
    }
}

/// Where the monitor of the bus at the item path `at` of a device with the API `model` lies.
///
/// # Errors
///
/// When there is no SPI bus, or the device leaves its monitor out.
fn monitor_of(model: &ApiBundleOwned, at: &[u32]) -> Result<Vec<u32>, CallError<SessionError>> {
    let no_bus = || unknown(LookupError::UnknownSource);
    let chain = model.item_chain(at).ok_or_else(no_bus)?;
    let (trait_item, _) = chain.last().ok_or_else(no_bus)?;
    let level = trait_item
        .get_as_level(model)
        .ok()
        .filter(|level| level.trait_name == SPI_TRAIT && model.crate_name(level.crate_idx.0).is_ok_and(|krate| krate == SPI_CRATE));
    let found = level.ok_or_else(no_bus)?.items.iter().find(|item| item.ident == MONITOR);
    let found = found.ok_or_else(|| wrong_state(NO_MONITOR))?;
    if let ApiItemKindOwned::Trait { omitted: Some(omitted), .. } = &trait_item.kind
        && omitted.contains(&found.id)
    {
        return Err(wrong_state(NO_MONITOR));
    }
    Ok(at.iter().copied().chain([found.id.0]).collect())
}

fn unknown(lookup: LookupError) -> CallError<SessionError> {
    CallError::Api(SessionError::Lookup { lookup })
}

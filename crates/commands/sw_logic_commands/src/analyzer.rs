//! An analyzer of a mounted device, and the calls of `ww_logic_analyzer` on it.

use crate::host::LogicHost;
use std::sync::Arc;
use sw_api_types::{LookupError, SourceRefOwned};
use sw_logic::port::{AnalyzerItem, item_path};
use sw_session_api::SessionError;
use sw_session_host::calls::{invalid, wrong_state};
use wire_weaver::CallContext;
use wire_weaver::by_path::{PathOp, decode, encode};
use wire_weaver::call::{CallError, Error, ErrorKind};
use wire_weaver::slot::{BuiltFor, MountBackend};
use ww_api::prelude::*;
use ww_logic_analyzer::{
    CaptureActual, CaptureConfigOwned, CaptureStatus, LaCapabilitiesOwned, LaError, RawChunkOwned, SampleRange, TransitionsChunkOwned,
};
use ww_self::ApiBundleOwned;
use ww_si::Index;
use ww_si::units::{Channel, Sample};

/// What an analyzer whose device is away is refused with.
const AWAY: &str = "the device of this analyzer is not connected";

/// The arguments of `read_transitions`.
#[derive_shrink_wrap(owned)]
#[derive(Debug, Clone, PartialEq)]
struct TransitionsArgsOwned {
    channel: Index<Channel, u8>,
    from: Index<Sample, u32>,
}

/// An analyzer, found once and called again and again.
pub(crate) struct Analyzer {
    /// The device; a call after it left fails, and never goes to the next one in its slot.
    device: Arc<dyn MountBackend>,
    /// The API the paths were found in: the device takes a call for no other.
    built_for: BuiltFor,
    api: Arc<ApiBundleOwned>,
    /// Where the analyzer lies.
    at: Vec<u32>,
}

/// What the analyzer `source` of the caller of `cx` can do.
///
/// # Errors
///
/// When there is no such analyzer, or its device is away or does not answer.
pub async fn capabilities<H: LogicHost>(
    process: &H,
    cx: &CallContext,
    source: &SourceRefOwned,
) -> Result<LaCapabilitiesOwned, CallError<SessionError>> {
    Analyzer::find(process, source)?.capabilities(cx).await
}

impl Analyzer {
    /// The analyzer `source` names.
    ///
    /// # Errors
    ///
    /// When there is none, or its device is away.
    pub(crate) fn find<H: LogicHost>(process: &H, source: &SourceRefOwned) -> Result<Self, CallError<SessionError>> {
        let slot = process.devices().mounted().into_iter().find(|(role, _)| role == source.role.0.as_str());
        let (_, mount) = slot.ok_or_else(|| unknown(LookupError::UnknownRole))?;
        let device = mount.backend().ok_or_else(|| wrong_state(AWAY))?;
        // the tag before the API: of one that changes in between, the paths are refused
        let built_for = device.api_tag().map_or(BuiltFor::Untagged, BuiltFor::Api);
        let api = device.api().ok_or_else(|| wrong_state(AWAY))?;
        let at = sw_tree::Path::parse(source.path.as_str(), &api).map(|at| at.wire()).ok();
        let at = at.filter(|at| item_path(&api, at, AnalyzerItem::Capabilities).is_some());
        Ok(Self {
            at: at.ok_or_else(|| unknown(LookupError::UnknownSource))?,
            device,
            built_for,
            api,
        })
    }

    /// The device it is on.
    pub(crate) fn device(&self) -> &Arc<dyn MountBackend> {
        &self.device
    }

    /// Calls the method `item` with the arguments `args`; its answer in bytes.
    async fn call(&self, cx: &CallContext, item: AnalyzerItem, args: Vec<u8>) -> Result<Vec<u8>, Error> {
        let path = item_path(&self.api, &self.at, item);
        let path = path.ok_or_else(|| Error::unimplemented(format!("the analyzer has no {}", item.name())))?;
        self.device.request_for(cx, self.built_for, &path, PathOp::Call(args)).await?.into_bytes()
    }

    /// What it can do.
    pub(crate) async fn capabilities(&self, cx: &CallContext) -> Result<LaCapabilitiesOwned, CallError<SessionError>> {
        let answer = self.call(cx, AnalyzerItem::Capabilities, Vec::new()).await;
        // an index past the end of an array of analyzers
        let answer = answer.map_err(|error| match error.kind() {
            ErrorKind::Unimplemented => unknown(LookupError::UnknownSource),
            _ => error.into(),
        })?;
        Ok(decode(&answer)?)
    }

    /// Arms it with `config`.
    pub(crate) async fn capture(&self, cx: &CallContext, config: &CaptureConfigOwned) -> Result<CaptureActual, CallError<SessionError>> {
        let answer = self.call(cx, AnalyzerItem::Capture, encode(config)?).await?;
        decode::<Result<CaptureActual, LaError>>(&answer)?.map_err(|error| invalid(1, &format!("the analyzer says: {error}")))
    }

    /// How far its capture is.
    pub(crate) async fn status(&self, cx: &CallContext) -> Result<CaptureStatus, Error> {
        decode(&self.call(cx, AnalyzerItem::Status, Vec::new()).await?)
    }

    /// Samples of `range` as raw words, as many as one answer holds.
    pub(crate) async fn read_raw(&self, cx: &CallContext, range: SampleRange) -> Result<Result<RawChunkOwned, LaError>, Error> {
        decode(&self.call(cx, AnalyzerItem::ReadRaw, encode(&range)?).await?)
    }

    /// The edges of the channel at the place `channel` of the capture, from sample `from` on.
    pub(crate) async fn read_transitions(
        &self,
        cx: &CallContext,
        (channel, from): (Index<Channel, u8>, Index<Sample, u32>),
    ) -> Result<Result<TransitionsChunkOwned, LaError>, Error> {
        let args = encode(&TransitionsArgsOwned { channel, from })?;
        decode(&self.call(cx, AnalyzerItem::ReadTransitions, args).await?)
    }

    /// Stops the capture, and has the device drop it.
    pub(crate) async fn abort(&self, cx: &CallContext) -> Result<(), Error> {
        self.call(cx, AnalyzerItem::Abort, Vec::new()).await.map(drop)
    }
}

fn unknown(lookup: LookupError) -> CallError<SessionError> {
    CallError::Api(SessionError::Lookup { lookup })
}

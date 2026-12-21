//! `session.sources`: the sources the caller's session reads, and the decoders attached to them.

use super::{Reply, SessionArea};
use crate::process::Process;
use crate::sources::{SOUND_SOURCE, sound_of, source_info, streaming};
use std::sync::Arc;
use sw_api_types::{LimitError, SourceRefOwned};
use sw_session_api::{Attached, AttachmentId, ChangeKind, DecoderParamsOwned, SOURCES_MAX, SessionError, SourceInfoOwned, TakeLayoutOwned};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// The `sources` level of `session`, as [Commands](crate::Commands) serves it.
pub struct SourcesLevel<'a> {
    /// The area it is a level of, whose helpers it shares.
    area: SessionArea<'a>,
}

impl<'a> SourcesLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { area: SessionArea::new(process) }
    }
}

impl sw_session_api::sources::Sources for SourcesLevel<'_> {
    // TODO(DEC-1): what decoders and tapes make, once a decoder takes them as inputs.
    async fn list(&self, cx: &CallContext) -> Reply<MaxLen<Vec<SourceInfoOwned>, SOURCES_MAX>> {
        let devices = streaming(self.area.process, cx).await;
        let sources: Vec<_> = devices
            .iter()
            .flat_map(|device| {
                let input = device.sound.as_deref();
                let takes = input.map(|input| crate::take_layout::source(self.area.process, &device.role, input));
                device.streams.iter().map(move |stream| source_info(&device.role, stream, takes.clone()))
            })
            .collect();
        if sources.len() > SOURCES_MAX {
            let max = u32::try_from(SOURCES_MAX).expect("the limit fits u32");
            return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } }));
        }
        Ok(MaxLen::new(sources).expect("checked against SOURCES_MAX"))
    }

    async fn lay_out(&self, _cx: &CallContext, source: SourceRefOwned, layout: TakeLayoutOwned) -> Reply<()> {
        let process = self.area.process;
        let role = source.role.0.as_str();
        let input = sound_of(process, role)
            .filter(|_| source.path.as_str() == SOUND_SOURCE)
            .ok_or(CallError::Api(SessionError::NoChannels))?;
        crate::take_layout::set(process, role, &*input, layout)?;
        process.note(ChangeKind::Sources);
        Ok(())
    }

    async fn attach_decoder(
        &self,
        _cx: &CallContext,
        _decoder: MaxLen<String, 64>,
        _inputs: MaxLen<Vec<SourceRefOwned>, 8>,
        _params: DecoderParamsOwned,
    ) -> Reply<Attached> {
        // TODO(DEC-1): attach a decoder through the decoder host.
        Err(Error::unimplemented("session.sources.attach_decoder").into())
    }

    async fn detach_decoder(&self, _cx: &CallContext, _attachment: AttachmentId) -> Reply<()> {
        // TODO(DEC-1): detach a decoder through the decoder host.
        Err(Error::unimplemented("session.sources.detach_decoder").into())
    }
}

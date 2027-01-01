//! `session.sources`: the sources the caller's session reads, and the decoders attached to them.

use super::{Reply, SessionArea, decoders};
use crate::process::Process;
use crate::state::Session;
use crate::working::{PROJECT_CLOSED, within};
use std::sync::Arc;
use sw_api_types::{LimitError, SourceRefOwned};
use sw_attach::{Asked, At, Decoded, SessionHost, Texts};
use sw_recording::sources::{SOUND_SOURCE, keep_within, listed, sound_of, streaming};
use sw_session_api::{
    Attached, AttachmentId, ChangeKind, DELAYS_MAX, DecodeRate, DecoderParamsOwned, LineWireOwned, MISSING_MAX, MissingSourcesOwned,
    SOURCES_MAX, SessionError, SourceDelayOwned, SourceInfoOwned, TakeLayoutOwned,
};
use sw_session_host::calls::{connection, invalid};
use sw_session_host::host::blocking;
use sw_session_host::recorders::source_ref;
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

/// `session` as the decoders attached in it see it.
pub(crate) fn host_of(session: &Arc<Session>) -> Arc<dyn SessionHost> {
    Arc::clone(session) as Arc<dyn SessionHost>
}

/// Attaches `decoder`, with its parameters, to `inputs` in the project of the caller of `cx`.
pub(super) async fn attach_in(
    process: &Arc<Process>,
    cx: &CallContext,
    (decoder, params): (Decoded, Option<DecoderParamsOwned>),
    (inputs, lines): (Vec<SourceRefOwned>, Vec<LineWireOwned>),
) -> Reply<Attached> {
    let actor = process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?.id;
    let devices = streaming(&**process, cx).await;
    let live = devices
        .iter()
        .flat_map(|device| device.streams.iter().map(|stream| source_ref(&device.role, stream)));
    let asked = Asked { decoder, inputs, lines, params, live: live.collect() };
    let of = process.fixed(cx)?;
    let (key, session) = &of;
    let texts: Arc<dyn Texts> = process.scripts.clone();
    let at = At {
        session: &host_of(session),
        id: session.id,
        texts: &texts,
        closed: &|| (session.key() != *key).then_some(PROJECT_CLOSED),
    };
    within(&of, sw_attach::attach(&process.decoders, at, (actor, asked))).await
}

/// As [attach_in], and has the project keep the decoder as an edit of the caller (DEC-12). One it cannot keep is detached again.
pub(super) async fn attach_kept(
    process: &Arc<Process>,
    cx: &CallContext,
    decoder: (Decoded, Option<DecoderParamsOwned>),
    inputs: (Vec<SourceRefOwned>, Vec<LineWireOwned>),
) -> Reply<Attached> {
    let attached = attach_in(process, cx, decoder, inputs).await?;
    let session = process.session(cx)?;
    if let Err(refused) = decoders::keep(process, cx, (&session, attached.attachment)) {
        sw_attach::detach(&process.decoders, &host_of(&session), attached.attachment).await?;
        return Err(refused);
    }
    Ok(attached)
}

/// The name of the work that reads which sources the tapes hold.
const LISTING: &str = "sw-sources-stored";

impl sw_session_api::sources::Sources for SourcesLevel<'_> {
    // What the devices serve comes first; past the limit a decoder's output or a track of a tape is left out.
    async fn list(&self, cx: &CallContext) -> Reply<MaxLen<Vec<SourceInfoOwned>, SOURCES_MAX>> {
        let mut devices = streaming(&**self.area.process, cx).await;
        keep_within(&mut devices, SOURCES_MAX);
        let mut sources: Vec<_> = devices
            .iter()
            .flat_map(|device| {
                let (process, input) = (&**self.area.process, device.sound.as_deref());
                let takes = input.map(|input| sw_recording::take_layout::source(process, &device.role, input));
                device.streams.iter().map(move |stream| listed(process, device, stream, takes.clone()))
            })
            .collect();
        sources.extend(sw_recording::sources::closed_sound(self.area.process, cx).await);
        for away in self.area.process.inputs.away() {
            // one whose device is back is listed already
            if sources.iter().all(|source| source.source != away.info.source) {
                sources.push(away.info);
            }
        }
        sources.extend(crate::camera_inputs::as_sources(self.area.process, &sources).await);
        crate::source_names::name(self.area.process, &mut sources);
        if sources.len() > SOURCES_MAX {
            let max = u32::try_from(SOURCES_MAX).expect("the limit fits u32");
            return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } }));
        }
        let room = SOURCES_MAX - sources.len();
        let (session, process) = (self.area.session(cx)?, Arc::clone(self.area.process));
        let (listed, more) = blocking(&*Arc::clone(&session.tasks), LISTING, move || {
            let more = sw_attach::sources((&process.decoders, &host_of(&session)), &sources, room);
            (sources, more)
        })
        .await?;
        sources = listed;
        sources.extend(more);
        Ok(MaxLen::new(sources).expect("checked against SOURCES_MAX"))
    }

    async fn missing(&self, cx: &CallContext) -> Reply<MaxLen<Vec<MissingSourcesOwned>, MISSING_MAX>> {
        let missing = sw_recording::sources::missing(&**self.area.process, cx).await;
        Ok(MaxLen::new(missing).expect("cut to MISSING_MAX"))
    }

    async fn lay_out(&self, _cx: &CallContext, source: SourceRefOwned, layout: TakeLayoutOwned) -> Reply<()> {
        let process = self.area.process;
        let role = source.role.0.as_str();
        let input = sound_of(&**process, role)
            .filter(|_| source.path.as_str() == SOUND_SOURCE)
            .ok_or(CallError::Api(SessionError::NoChannels))?;
        let set = sw_recording::take_layout::set(&**process, role, &*input, layout).await;
        // also one that is not kept over a restart holds now
        process.note(ChangeKind::Sources);
        set
    }

    async fn attach_decoder(
        &self,
        cx: &CallContext,
        decoder: MaxLen<String, 64>,
        inputs: MaxLen<Vec<SourceRefOwned>, 8>,
        params: DecoderParamsOwned,
    ) -> Reply<Attached> {
        attach_kept(self.area.process, cx, (Decoded::Named(decoder), Some(params)), (inputs.into_inner(), Vec::new())).await
    }

    async fn attach_lines(
        &self,
        cx: &CallContext,
        decoder: MaxLen<String, 64>,
        lines: MaxLen<Vec<LineWireOwned>, 64>,
        params: DecoderParamsOwned,
    ) -> Reply<Attached> {
        let lines = lines.into_inner();
        let sources = sw_attach::sources_named(&lines);
        if sources.is_empty() {
            return Err(invalid(1, "name a channel for each line of the decoder"));
        }
        attach_kept(self.area.process, cx, (Decoded::Named(decoder), Some(params)), (sources, lines)).await
    }

    async fn decoder_rate(&self, cx: &CallContext, attachment: AttachmentId) -> Reply<DecodeRate> {
        sw_attach::rate(&self.area.process.decoders, &host_of(&self.area.session(cx)?), attachment).await
    }

    async fn delays(&self, cx: &CallContext) -> Reply<MaxLen<Vec<SourceDelayOwned>, DELAYS_MAX>> {
        let session = self.area.session(cx)?;
        let delays = super::delays::delays(&session);
        Ok(MaxLen::new(delays).expect("cut to DELAYS_MAX"))
    }

    async fn detach_decoder(&self, cx: &CallContext, attachment: AttachmentId) -> Reply<()> {
        let session = self.area.session(cx)?;
        let was_kept = decoders::forget(&session, cx, attachment)?;
        match sw_attach::detach(&self.area.process.decoders, &host_of(&session), attachment).await {
            // one the project kept that could not be attached
            Err(CallError::Api(SessionError::UnknownJob)) if was_kept => Ok(()),
            detached => detached,
        }
    }
}

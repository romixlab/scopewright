//! `session.sources`: the sources the caller's session reads, and the decoders attached to them.

mod attached;
mod decoding;
mod host;
mod logged;
mod scripted;
mod unready;

pub(crate) use self::attached::Decoders;
use self::attached::{Asked, At};
pub(crate) use self::host::{SessionHost, Texts};
pub(crate) use self::unready::{Unready, of_text};
use super::{Reply, SessionArea};
use crate::marks;
use crate::process::Process;
use crate::sources::{SOUND_SOURCE, Streaming, sound_of, source_info, streaming};
use crate::state::Session;
use crate::working::{PROJECT_CLOSED, within};
use std::sync::Arc;
use sw_api_types::{LimitError, SourceRefOwned};
use sw_devices::{DeviceStream, Feed};
use sw_session_api::{
    Attached, AttachmentId, ChangeKind, DecodeRate, DecoderParamsOwned, MISSING_MAX, MissingSourcesOwned, SOURCES_MAX, SessionError,
    SourceInfoOwned, TakeLayoutOwned,
};
use sw_session_host::host::blocking;
use sw_session_host::recorders::source_ref;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Count;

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

/// The name of the work that reads which sources the tapes hold.
const LISTING: &str = "sw-sources-stored";

/// Leaves the last observable properties of `devices` out past `max` sources, so that they hide no stream; a stream is
/// never left out.
fn keep_within(devices: &mut [Streaming], max: usize) {
    let is_property = |stream: &DeviceStream| matches!(stream.feed, Feed::Property { .. });
    let streams = devices.iter().flat_map(|device| &device.streams).filter(|stream| !is_property(stream)).count();
    let mut room = max.saturating_sub(streams);
    for device in devices {
        let listed = device.streams.len();
        device.streams.retain(|stream| {
            let kept = !is_property(stream) || room > 0;
            room -= usize::from(kept && is_property(stream));
            kept
        });
        let left_out = listed - device.streams.len();
        if left_out > 0 {
            marks::properties_left_out(&device.role, Count::new(left_out as u64));
        }
    }
}

impl sw_session_api::sources::Sources for SourcesLevel<'_> {
    // What the devices serve comes first; past the limit a decoder's output or a track of a tape is left out.
    async fn list(&self, cx: &CallContext) -> Reply<MaxLen<Vec<SourceInfoOwned>, SOURCES_MAX>> {
        let mut devices = streaming(self.area.process, cx).await;
        keep_within(&mut devices, SOURCES_MAX);
        let mut sources: Vec<_> = devices
            .iter()
            .flat_map(|device| {
                let input = device.sound.as_deref();
                let takes = input.map(|input| crate::take_layout::source(self.area.process, &device.role, input));
                device.streams.iter().map(move |stream| source_info(&device.role, stream, takes.clone()))
            })
            .collect();
        sources.extend(crate::sources::closed_sound(self.area.process, cx).await);
        for away in self.area.process.inputs.away() {
            // one whose device is back is listed already
            if sources.iter().all(|source| source.source != away.info.source) {
                sources.push(away.info);
            }
        }
        crate::source_names::name(self.area.process, &mut sources);
        if sources.len() > SOURCES_MAX {
            let max = u32::try_from(SOURCES_MAX).expect("the limit fits u32");
            return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } }));
        }
        let room = SOURCES_MAX - sources.len();
        let (session, process) = (self.area.session(cx)?, Arc::clone(self.area.process));
        let (listed, more) = blocking(&*Arc::clone(&session.tasks), LISTING, move || {
            let more = attached::sources((&process.decoders, &host_of(&session)), &sources, room);
            (sources, more)
        })
        .await?;
        sources = listed;
        sources.extend(more);
        Ok(MaxLen::new(sources).expect("checked against SOURCES_MAX"))
    }

    async fn missing(&self, cx: &CallContext) -> Reply<MaxLen<Vec<MissingSourcesOwned>, MISSING_MAX>> {
        let missing = crate::sources::missing(self.area.process, cx).await;
        Ok(MaxLen::new(missing).expect("cut to MISSING_MAX"))
    }

    async fn lay_out(&self, _cx: &CallContext, source: SourceRefOwned, layout: TakeLayoutOwned) -> Reply<()> {
        let process = self.area.process;
        let role = source.role.0.as_str();
        let input = sound_of(process, role)
            .filter(|_| source.path.as_str() == SOUND_SOURCE)
            .ok_or(CallError::Api(SessionError::NoChannels))?;
        let set = crate::take_layout::set(process, role, &*input, layout).await;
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
        let actor = self.area.me(cx)?;
        let devices = streaming(self.area.process, cx).await;
        let live = devices
            .iter()
            .flat_map(|device| device.streams.iter().map(|stream| source_ref(&device.role, stream)));
        let asked = Asked {
            decoder,
            inputs: inputs.into_inner(),
            params,
            live: live.collect(),
        };
        let of = self.area.process.fixed(cx)?;
        let (key, session) = &of;
        let texts: Arc<dyn Texts> = self.area.process.scripts.clone();
        let at = At {
            session: &host_of(session),
            id: session.id,
            texts: &texts,
            closed: &|| (session.key() != *key).then_some(PROJECT_CLOSED),
        };
        within(&of, attached::attach(&self.area.process.decoders, at, (actor, asked))).await
    }

    async fn decoder_rate(&self, cx: &CallContext, attachment: AttachmentId) -> Reply<DecodeRate> {
        attached::rate(&self.area.process.decoders, &host_of(&self.area.session(cx)?), attachment).await
    }

    async fn detach_decoder(&self, cx: &CallContext, attachment: AttachmentId) -> Reply<()> {
        attached::detach(&self.area.process.decoders, &host_of(&self.area.session(cx)?), attachment).await
    }
}

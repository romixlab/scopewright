//! How fast an attached decoder decodes, and how far it is behind what arrived.

use crate::attached::{Decoders, is_of};
use crate::chain::{self, Link, Origin};
use crate::decoding::TASK;
use crate::host::SessionHost;
use std::sync::Arc;
use sw_decode::{Arrived, DecodeError, DecoderKind, Source, arrived, find_inputs, lines_behind, ports_for};
use sw_jobs::Reply;
use sw_session_api::{AttachmentId, DecodeRate, SessionError};
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use wire_weaver::call::{CallError, Error};
use ww_si::Nanos;

/// How fast the decoder `id` attached in `session` decodes.
///
/// # Errors
///
/// There is no such attachment, or its inputs do not read.
pub async fn rate(decoders: &Decoders, session: &Arc<dyn SessionHost>, id: AttachmentId) -> Reply<DecodeRate> {
    let found = locked(&decoders.attached)
        .iter()
        .find(|entry| entry.id == id && is_of(entry, session))
        .map(|entry| (Arc::clone(&entry.shared), (entry.origin, entry.sources.clone())));
    let (shared, sources) = found.ok_or(CallError::Api(SessionError::UnknownJob))?;
    let held = Arc::clone(session);
    let now = Nanos::new(session.clock().now().raw());
    let (kind, links) = (shared.kind(), decoders.links(&**session));
    let reach = (now, shared.counts.decoded_to());
    let arrived = blocking(&**session.tasks(), TASK, move || arrived_at((&*held, &links), (&kind, &sources), reach)).await?;
    let rate = shared.counts.rate(&arrived.map_err(|error| Error::internal(error.to_string()))?);
    Ok(DecodeRate {
        decoded: rate.decoded,
        arrived: rate.arrived,
        behind: rate.behind,
        in_decoder: rate.in_decoder,
    })
}

/// What arrived at the inputs of `kind`, in the newest run of them in `session` that holds them all, and what of it waits:
/// `reach` is the session time now and how far it is decoded.
fn arrived_at(
    (session, links): (&dyn SessionHost, &[Link]),
    (kind, (origin, sources)): (&DecoderKind, &(Origin, Vec<Source>)),
    reach: (Nanos<i64>, Option<Nanos<i64>>),
) -> Result<Arrived, DecodeError> {
    let chain::Inputs { captures, runs, sources, .. } = chain::inputs(links, session, (*origin, sources));
    let ports = ports_for(&kind.about, sources.len());
    let inputs = (&*ports, sources.as_slice());
    let newest = runs
        .iter()
        .rev()
        // a run that does not read, or holds other items, is not one it decodes
        .find_map(|run| find_inputs(&captures, *run, inputs).ok().flatten().map(|tracks| (*run, tracks)));
    match newest {
        None => Ok(Arrived::default()),
        Some((run, tracks)) if kind.about.lines.is_empty() => arrived(&captures, (run, &tracks), reach),
        // levels are read as changes, so the bytes stored say nothing of what the decoder is fed
        Some((run, tracks)) => Ok(Arrived {
            behind: lines_behind(&captures, (run, &tracks), reach.1)?,
            ..Arrived::default()
        }),
    }
}

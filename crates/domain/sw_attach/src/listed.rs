//! The sources of a session as decoders find them: how they are listed, and which of them an input takes.

use crate::attached::{Decoders, is_of, refusal, role};
use crate::chain::{self, Link, Origin};
use crate::host::SessionHost;
use crate::logged;
use std::sync::Arc;
use sw_api_types::{LookupError, RoleOwned, SourceRefOwned};
use sw_decode::{DecodeError, DecoderKind, Port, Source, Wire, check_channels, find_inputs, ports_for, sources_of};
use sw_jobs::Reply;
use sw_session_api::{SOURCE_NAME_MAX, SessionError, SourceInfoOwned, SourceKind};
use sw_session_host::calls::cut;
use sw_session_host::lock::locked;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The sources of the devices' tracks on the tapes of `session`; a run that does not read has none.
pub(crate) fn stored(session: &dyn SessionHost) -> Vec<Source> {
    let (captures, runs) = chain::runs(session);
    runs.into_iter()
        .flat_map(|run| {
            sources_of(&captures, run).unwrap_or_else(|error| {
                logged::project_failed("read for its sources", &error);
                Vec::new()
            })
        })
        .collect()
}

/// The outputs of decoders on the timeline of `session`.
pub(crate) fn saved(session: &dyn SessionHost) -> impl Iterator<Item = Source> {
    let captures = session.tapes().captures().clone();
    chain::saved(&captures).into_iter().map(|(_, source)| source)
}

/// `source` as `session.sources.list` lists it: not live, as a recording cannot take it.
pub(crate) fn info(source: &Source, name: &str, kind: SourceKind) -> Option<SourceInfoOwned> {
    Some(SourceInfoOwned {
        source: SourceRefOwned {
            role: RoleOwned(MaxLen::new(source.role.clone()).ok()?),
            path: MaxLen::new(source.path.clone()).ok()?,
        },
        name: MaxLen::new(cut(name, SOURCE_NAME_MAX).to_owned()).ok()?,
        kind,
        live: false,
        blocked: None,
        takes: None,
    })
}

pub(crate) fn source(of: &SourceRefOwned) -> Source {
    Source {
        role: of.role.0.as_str().to_owned(),
        path: of.path.as_str().to_owned(),
    }
}

/// Refuses a source that is neither `live` nor held where the inputs come from, and one whose track holds other items than
/// its input takes.
pub(crate) fn check_sources(
    (session, links, origin): (&dyn SessionHost, &[Link], Origin),
    (kind, wires): (&DecoderKind, &[Wire]),
    (sources, live): (&[Source], &[Source]),
) -> Reply<()> {
    let ports = ports_for(&kind.about, sources.len());
    if origin == Origin::Attached {
        // its runs are its own, so its outputs tell all there is to know
        return check_outputs(links, ports.iter().zip(sources));
    }
    let chain::Inputs { captures, runs, .. } = chain::inputs(links, session, (origin, sources));
    for (port, source) in ports.iter().zip(sources) {
        let mut known = live.contains(source);
        let mut refused = None;
        for run in &runs {
            let one = (core::slice::from_ref(port), core::slice::from_ref(source));
            match find_inputs(&captures, *run, one) {
                Ok(found) => known |= found.is_some(),
                Err(error) => refused = Some(error),
            }
        }
        if !known {
            let unknown = CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownSource });
            return Err(refused.map_or(unknown, refusal));
        }
    }
    // the newest recording of all the lanes tells which channels they have
    let inputs = (&*ports, sources);
    let newest = runs
        .iter()
        .rev()
        .find_map(|run| find_inputs(&captures, *run, inputs).ok().flatten().map(|tracks| (*run, tracks)));
    if let Some((run, tracks)) = newest.filter(|_| !wires.is_empty()) {
        check_channels(&captures, (run, &tracks), wires).map_err(refusal)?;
    }
    Ok(())
}

/// Refuses a source that is no output of the decoders of `links`, and one whose items its input does not take.
fn check_outputs<'a>(links: &[Link], inputs: impl Iterator<Item = (&'a Port, &'a Source)>) -> Reply<()> {
    for (port, source) in inputs {
        match chain::fits(links, source, port) {
            Some(true) => {}
            Some(false) => return Err(refusal(DecodeError::WrongItems { port: port.name.clone().into_owned() })),
            None => return Err(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownSource })),
        }
    }
    Ok(())
}

/// The outputs of the decoders attached in `session`, then what its tapes hold of devices and what earlier decoders left in the
/// project, but for the sources `listed` already; `max` at most.
#[must_use]
pub fn sources((decoders, session): (&Decoders, &Arc<dyn SessionHost>), listed: &[SourceInfoOwned], max: usize) -> Vec<SourceInfoOwned> {
    let decoded: Vec<_> = locked(&decoders.attached)
        .iter()
        .filter(|entry| is_of(entry, session))
        .map(|entry| (entry.id, Arc::clone(&entry.shared)))
        .collect();
    let outputs = decoded.into_iter().flat_map(|(id, shared)| {
        let kind = shared.kind();
        let named = |port: &Port| {
            let source = Source { role: role(id), path: port.name.clone().into_owned() };
            info(&source, &format!("{} {}", kind.about.name, port.name), SourceKind::Decoded)
        };
        kind.about.outputs.iter().filter_map(named).collect::<Vec<_>>()
    });
    let mut all: Vec<SourceInfoOwned> = outputs.take(max).collect();
    let attached = decoders.links(&**session);
    let mut kept = stored(&**session);
    kept.extend(saved(&**session).filter(|source| attached.iter().all(|link| link.role != source.role)));
    for stored in kept {
        let known = |info: &SourceInfoOwned| source(&info.source) == stored;
        if all.len() < max
            && !listed.iter().chain(&all).any(known)
            && let Some(info) = info(&stored, &format!("{} {}", stored.role, stored.path), SourceKind::Tape)
        {
            all.push(info);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_source_is_listed_as_one_no_recording_takes() {
        let bus = Source { role: "pw0".to_owned(), path: "i2c[0]".to_owned() };
        let listed = info(&bus, "pw0 i2c[0]", SourceKind::Tape).expect("a short role and path");
        assert_eq!(source(&listed.source), bus);
        assert_eq!((listed.name.as_str(), listed.kind, listed.live), ("pw0 i2c[0]", SourceKind::Tape, false));
    }

    #[test]
    fn a_source_whose_path_fits_no_reference_is_left_out() {
        let long = Source { role: "pw0".to_owned(), path: "x".repeat(1_000) };
        assert_eq!(info(&long, "long", SourceKind::Tape), None);
    }
}

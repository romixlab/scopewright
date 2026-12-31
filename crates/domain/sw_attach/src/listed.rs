//! The sources of a session as decoders find them: how they are listed, and which of them an input takes.

use crate::attached::refusal;
use crate::decoding;
use crate::host::SessionHost;
use crate::logged;
use sw_api_types::{LookupError, RoleOwned, SourceRefOwned};
use sw_decode::{DecoderKind, Source, Wire, check_channels, find_inputs, ports_for, sources_of};
use sw_jobs::Reply;
use sw_session_api::{SOURCE_NAME_MAX, SessionError, SourceInfoOwned, SourceKind};
use sw_session_host::calls::cut;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The sources of the devices' tracks on the tapes of `session`; a run that does not read has none.
pub(crate) fn stored(session: &dyn SessionHost) -> Vec<Source> {
    let (captures, runs) = decoding::runs(session);
    runs.into_iter()
        .flat_map(|run| {
            sources_of(&captures, run).unwrap_or_else(|error| {
                logged::project_failed("read for its sources", &error);
                Vec::new()
            })
        })
        .collect()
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

/// Refuses a source that is neither `live` nor on a tape of `session`, and one whose track holds other items than its
/// input takes.
pub(crate) fn check_sources(
    session: &dyn SessionHost,
    (kind, wires): (&DecoderKind, &[Wire]),
    (sources, live): (&[Source], &[Source]),
) -> Reply<()> {
    let (captures, runs) = decoding::runs(session);
    let ports = ports_for(&kind.about, sources.len());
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

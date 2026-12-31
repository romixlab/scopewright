//! A decoder that reads what another decoder wrote (DEC-11): where the runs of its input come from, and what a chain of them
//! may be.
//!
//! The runs of a decoder's outputs lie on no tape. Those of one that is attached are the runs it says it wrote ([Link]); those
//! that a saved project brought along show on the timeline, under the name their decoder had then.

use crate::decoding::Shared;
use crate::host::SessionHost;
use crate::kept;
use core::fmt;
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::{RunId, role_is_valid};
use sw_capture::{Captures, runs_on_timeline};
use sw_decode::{DecoderKind, Port, Shape, Source, decoded_by};

/// Most decoders that read one from another, the first and the last among them.
const CHAIN_MAX: usize = 8;

/// The largest number of a saved decoder that new ones count on from: a file may say any.
const SAVED_NUMBER_MAX: u32 = u32::MAX / 2;

/// Where the runs come from that hold the inputs of an attachment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    /// The tapes.
    Recorded,
    /// Another decoder that is attached.
    Attached,
    /// A decoder of an earlier start: what the project keeps of it.
    Saved,
}

/// A decoder attached, as one that reads its outputs knows it.
pub(crate) struct Link {
    /// The role of its outputs: `decoder-1`.
    pub(crate) role: String,
    /// What its tracks say of who wrote them.
    pub(crate) name: String,
    /// What it reads itself.
    pub(crate) sources: Vec<Source>,
    pub(crate) shared: Arc<Shared>,
}

/// The inputs of an attachment as they are now.
pub(crate) struct Inputs {
    pub(crate) captures: Captures,
    /// The runs that may hold them, the oldest first.
    pub(crate) runs: Vec<RunId>,
    /// The sources, by the names their tracks have.
    pub(crate) sources: Vec<Source>,
    /// Why there is nothing to read and will be nothing.
    pub(crate) gone: Option<String>,
}

/// Why sources cannot be read by one decoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChainError {
    /// The decoder would read what is made of its own output.
    Cycle,
    /// More than [CHAIN_MAX] decoders would follow each other.
    TooLong,
    /// The sources are not outputs of one decoder.
    Mixed,
}

impl fmt::Display for ChainError {
    // a refusal takes 64 bytes
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cycle => f.write_str("a decoder cannot read what is made of its own output"),
            Self::TooLong => write!(f, "at most {CHAIN_MAX} decoders can read one from another"),
            Self::Mixed => f.write_str("all inputs have to come from the same decoder"),
        }
    }
}

impl core::error::Error for ChainError {}

/// The store of `session` and the runs of its tapes, by their starts.
pub(crate) fn runs(session: &dyn SessionHost) -> (Captures, Vec<RunId>) {
    let tapes = session.tapes();
    let mut runs: Vec<_> = tapes.list().iter().flat_map(|tape| tape.runs()).map(|run| (run.start(), run.id())).collect();
    runs.sort_by_key(|(start, _)| start.raw());
    (tapes.captures().clone(), runs.into_iter().map(|(_, run)| run).collect())
}

/// Where a decoder with the role `own` reads `sources` from, those attached in the session being `links`; `live` are the
/// sources connected now.
///
/// # Errors
///
/// [ChainError] when it cannot read them.
pub(crate) fn origin_of(
    (links, captures): (&[Link], &Captures),
    own: &str,
    (sources, live): (&[Source], &[Source]),
) -> Result<Origin, ChainError> {
    let link = |role: &str| links.iter().find(|link| link.role == role);
    check(own, sources, |role| link(role).map(|link| link.sources.as_slice()))?;
    let is_one = sources.windows(2).all(|pair| matches!(pair, [one, other] if one.role == other.role));
    let of = |origin| if is_one { Ok(origin) } else { Err(ChainError::Mixed) };
    if sources.iter().any(|source| link(&source.role).is_some()) {
        return of(Origin::Attached);
    }
    if sources.iter().all(|source| live.contains(source)) {
        return Ok(Origin::Recorded);
    }
    let saved = saved(captures);
    if sources.iter().any(|source| saved.iter().any(|(_, saved)| saved == source)) {
        return of(Origin::Saved);
    }
    Ok(Origin::Recorded)
}

/// As [origin_of], for a decoder that comes back with its project: a decoder it read that is not there any more is gone, not a
/// device that may be connected.
///
/// # Errors
///
/// [ChainError] when it cannot read them.
pub(crate) fn origin_again((links, captures): (&[Link], &Captures), own: &str, sources: &[Source]) -> Result<Origin, ChainError> {
    let origin = origin_of((links, captures), own, (sources, &[]))?;
    let is_decoder = sources.iter().any(|source| kept::number(&source.role).is_some());
    Ok(if origin == Origin::Recorded && is_decoder {
        Origin::Attached
    } else {
        origin
    })
}

/// Whether a decoder with the role `own` can read `sources`; `read_by` gives what the attached decoder of a role reads.
fn check<'s>(own: &str, sources: &'s [Source], read_by: impl Fn(&str) -> Option<&'s [Source]>) -> Result<(), ChainError> {
    let mut roles: BTreeSet<&str> = sources.iter().map(|source| source.role.as_str()).collect();
    for _ in 0..CHAIN_MAX {
        if roles.contains(own) {
            return Err(ChainError::Cycle);
        }
        let mut before = roles.iter().filter_map(|role| read_by(role)).peekable();
        if before.peek().is_none() {
            return Ok(());
        }
        roles = before.flatten().map(|source| source.role.as_str()).collect();
    }
    Err(ChainError::TooLong)
}

/// The inputs `sources` from `origin` as they are now in `session`, where `links` are attached.
pub(crate) fn inputs(links: &[Link], session: &dyn SessionHost, (origin, sources): (Origin, &[Source])) -> Inputs {
    let (captures, recorded) = runs(session);
    let role = sources.first().map_or("", |source| source.role.as_str());
    let (runs, sources, is_gone) = match origin {
        Origin::Recorded => (recorded, sources.to_vec(), false),
        Origin::Attached => match links.iter().find(|link| link.role == role) {
            Some(link) => {
                let kind = link.shared.kind();
                let named = |source: &Source| Source { role: link.name.clone(), path: source.path.clone() };
                let has_all = sources.iter().all(|source| output(&kind, source).is_some());
                (link.shared.outputs(), sources.iter().map(named).collect(), !has_all)
            }
            None => (Vec::new(), sources.to_vec(), true),
        },
        Origin::Saved => {
            let mut runs: Vec<RunId> = saved(&captures).into_iter().filter(|(_, saved)| saved.role == role).map(|(run, _)| run).collect();
            // a run has a track for each output
            runs.dedup();
            let is_gone = runs.is_empty();
            (runs, sources.to_vec(), is_gone)
        }
    };
    Inputs {
        captures,
        runs: if is_gone { Vec::new() } else { runs },
        sources,
        gone: is_gone.then(|| format!("its source {role} is gone: detach this decoder too, or attach it to another source")),
    }
}

/// The output of `kind` that `source` names.
fn output<'k>(kind: &'k DecoderKind, source: &Source) -> Option<&'k Port> {
    kind.about.outputs.iter().find(|output| output.name == source.path)
}

/// Whether `source`, an output of the decoder attached among `links`, holds messages that `port` takes; `None` when that
/// decoder has no such output.
pub(crate) fn fits(links: &[Link], source: &Source, port: &Port) -> Option<bool> {
    let kind = links.iter().find(|link| link.role == source.role)?.shared.kind();
    let output = output(&kind, source)?;
    // a value that holds until the next is no message
    Some(output.shape == Shape::Spans && output.item.krate == port.item.krate && output.item.path == port.item.path)
}

/// The outputs of decoders on the timeline of `captures` that a decoder can read, those attached now among them, each with
/// its run.
pub(crate) fn saved(captures: &Captures) -> Vec<(RunId, Source)> {
    let store = captures.store();
    let state = store.project().state();
    let mut found = Vec::new();
    for run in runs_on_timeline(store, &state) {
        // a run that does not read has no output to offer
        let Ok(described) = store.described(run) else { continue };
        for def in described.tracks.values().filter(|def| def.repeat.state().is_none()) {
            if let Some((decoder, output)) = decoded_by(def).filter(|(decoder, _)| role_is_valid(decoder)) {
                found.push((run, Source { role: decoder.to_owned(), path: output.to_owned() }));
            }
        }
    }
    found
}

/// The largest number among the decoders whose outputs show in `session` and those its project keeps or has them read; 0 without
/// one. A new one gets a larger, so its outputs are not taken for those.
pub(crate) fn number_max(session: &dyn SessionHost) -> u32 {
    let captures = session.tapes().captures().clone();
    let kept = session.tapes().decoders_kept().decoders;
    let read = kept
        .values()
        .flat_map(|(_, one)| one.sources.iter())
        .filter_map(|source| kept::number(&source.role));
    let shown = saved(&captures).into_iter().filter_map(|(_, source)| kept::number(&source.role));
    let numbers = shown.chain(read).chain(kept.keys().copied());
    numbers.filter(|number| *number <= SAVED_NUMBER_MAX).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(role: &str) -> Source {
        Source { role: role.to_owned(), path: "out".to_owned() }
    }

    /// Whether `decoder-9` can read `of` where each decoder of `chain` reads the one source beside it.
    fn checked(of: &str, chain: &[(String, Source)]) -> Result<(), ChainError> {
        let read_by = |role: &str| chain.iter().find(|(of, _)| of == role).map(|(_, source)| core::slice::from_ref(source));
        check("decoder-9", &[source(of)], read_by)
    }

    /// Decoders `decoder-10` and on, `count` of them, each of which reads the one before; the first reads `first`.
    fn chain(first: &str, count: usize) -> Vec<(String, Source)> {
        let before = |nth: usize| {
            if nth == 0 {
                first.to_owned()
            } else {
                format!("decoder-{}", nth + 9)
            }
        };
        (0..count).map(|nth| (format!("decoder-{}", nth + 10), source(&before(nth)))).collect()
    }

    #[test]
    fn a_decoder_that_reads_its_own_output_is_refused_however_far_it_is() {
        assert_eq!(checked("decoder-9", &[]), Err(ChainError::Cycle));
        for count in 1..CHAIN_MAX {
            let last = format!("decoder-{}", count + 9);
            assert_eq!(checked(&last, &chain("decoder-9", count)), Err(ChainError::Cycle), "{count} between");
        }
    }

    #[test]
    fn a_circle_among_the_others_ends_too() {
        let circle = [
            ("decoder-1".to_owned(), source("decoder-2")),
            ("decoder-2".to_owned(), source("decoder-1")),
        ];
        assert_eq!(checked("decoder-1", &circle), Err(ChainError::TooLong));
    }

    #[test]
    fn a_chain_is_as_long_as_the_limit_and_no_longer() {
        assert_eq!(checked("la0", &[]), Ok(()));
        let last = |count: usize| format!("decoder-{}", count + 9);
        assert_eq!(checked(&last(CHAIN_MAX - 1), &chain("la0", CHAIN_MAX - 1)), Ok(()));
        assert_eq!(checked(&last(CHAIN_MAX), &chain("la0", CHAIN_MAX)), Err(ChainError::TooLong));
    }

    #[test]
    fn each_refusal_fits_an_answer() {
        for error in [ChainError::Cycle, ChainError::TooLong, ChainError::Mixed] {
            assert!(error.to_string().len() <= 64, "{error}");
        }
    }
}

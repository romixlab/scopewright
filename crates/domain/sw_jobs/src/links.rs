//! The parts of every result lane, whatever their kind: what each reads, covers and writes.

use crate::offers::Known;
use sw_api_types::{TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_session_api::JobId;

/// A part of a result lane: what it reads and what it writes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Link {
    /// What begins the ids of its kind's entries: "rate".
    pub(crate) kind: &'static str,
    pub(crate) input: TrackRef,
    /// The track it reads beside that, for an operator of two (TL-283).
    pub(crate) second: Option<TrackRef>,
    /// The span its lane covers alone; `None`: the whole track.
    pub(crate) span: Option<TimeRange>,
    pub(crate) output: TrackRef,
    pub(crate) job: Option<JobId>,
}

impl Link {
    /// Every track it reads, its input first.
    pub(crate) fn reads(&self) -> impl Iterator<Item = TrackRef> + use<> {
        core::iter::once(self.input).chain(self.second)
    }
}

/// The parts of every result lane of `known`.
pub(crate) fn links(known: &Known) -> Vec<Link> {
    let link = |kind| move |(input, span, output, job)| Link { kind, input, second: None, span, output, job };
    let spectrograms = known.spectrograms.iter().map(|s| (s.input, s.span, s.output, s.job)).map(link("spectrogram"));
    let bursts = known.bursts.iter().map(|b| (b.input, b.span, b.output, b.job)).map(link("bursts"));
    let rates = known.rates.iter().map(|r| (r.input, r.span, r.output, r.job)).map(link("rate"));
    let filters = known.filters.iter().map(|f| (f.input, f.span, f.output, f.job)).map(link("filter"));
    let heat_maps = known.heat_maps.iter().map(|h| (h.input, h.span, h.output, h.job)).map(link("heat_map"));
    let packets = known.packets.iter().map(|p| (p.input, p.span, p.output, p.job)).map(link("packets"));
    let burst_groups = known.burst_groups.iter().map(|b| (b.input, b.span, b.output, b.job)).map(link("burst_groups"));
    let operators = known.operators.iter().map(|o| Link {
        second: o.second,
        ..link("operator")((o.input, o.span, o.output, o.job))
    });
    // each track of a script's result is a lane of its own on the timeline
    let tracks = known
        .scripted
        .iter()
        .flat_map(|s| core::iter::once(&s.output).chain(s.more.iter()).map(move |output| (s, *output)));
    let scripted = tracks.map(|(s, output)| (s.input, s.span, output, s.job)).map(link("script"));
    // so is each of a program's
    let tracks = known
        .programmed
        .iter()
        .flat_map(|p| core::iter::once(&p.output).chain(p.more.iter()).map(move |output| (p, *output)));
    let programmed = tracks.map(|(p, output)| (p.input, p.span, output, p.job)).map(link("program"));
    let events = rates.chain(filters).chain(heat_maps).chain(packets).chain(burst_groups);
    let links = spectrograms.chain(bursts).chain(events).chain(operators);
    links.chain(scripted).chain(programmed).collect()
}

/// The tracks whose items a script or a program gets when the result lane of `track` is computed again with all it reads,
/// however far up: every other producer keeps what it reads to itself.
pub fn handed(known: &Known, track: TrackId) -> Vec<TrackRef> {
    let links = links(known);
    let (mut lanes, mut handed) = (vec![track], Vec::new());
    let mut at = 0;
    while let Some(lane) = lanes.get(at).copied() {
        at += 1;
        for link in links.iter().filter(|link| link.output.track == lane) {
            if matches!(link.kind, "script" | "program") {
                handed.push(link.input);
            }
            for up in link.reads() {
                if !lanes.contains(&up.track) {
                    lanes.push(up.track);
                }
            }
        }
    }
    handed
}

/// The result lanes of `known` whose job runs while `store` does not show what it writes: the result before still
/// shows, or nothing yet. Once the new one shows, the store itself says how far it is.
pub fn computing_unshown(store: &Store, known: &Known) -> Vec<TrackId> {
    let running = links(known).into_iter().filter(|link| link.job.is_some_and(|job| known.running.contains(&job)));
    let unshown = running.filter(|link| !crate::analysis::runs_over(store, link.output.track).contains(&link.output.run));
    unshown.map(|link| link.output.track).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_analyses_api::{ProgrammedInfoOwned, ProgrammedSettingsOwned, ResultLane};
    use sw_api_types::RunId;
    use ww_api::prelude::MaxLen;
    use ww_si::Count;

    fn at(track: u64) -> TrackRef {
        TrackRef {
            run: RunId { record: [1; 16], nonce: track },
            track: TrackId(track),
        }
    }

    fn program(input: TrackRef, output: TrackRef) -> ProgrammedInfoOwned {
        ProgrammedInfoOwned {
            input,
            lane: ResultLane(0),
            settings: ProgrammedSettingsOwned {
                program: MaxLen::default(),
                pipeline: MaxLen::default(),
                settings: MaxLen::default(),
            },
            version: MaxLen::default(),
            job: None,
            written: Count::new(0),
            span: None,
            output,
            more: MaxLen::default(),
        }
    }

    #[test]
    fn a_lane_hands_on_what_each_program_up_from_it_reads() {
        let (camera, first, second) = (at(1), at(2), at(3));
        let known = Known {
            programmed: vec![program(camera, first), program(first, second)],
            ..Known::default()
        };
        assert_eq!(handed(&known, second.track), [first, camera]);
        assert_eq!(handed(&known, first.track), [camera], "not what reads it");
        assert!(handed(&known, camera.track).is_empty(), "a recording");
    }
}

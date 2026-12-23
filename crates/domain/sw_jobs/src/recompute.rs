//! A stale result computed again (TL-330): its producer runs with the settings it was saved with, over what its input
//! holds now.
//!
//! [plan] says which results that takes, for a lane's menu, its light's card and `session.analyses.recompute` alike:
//! the parts of the lane whose input changed since, the stale results the lane reads, however far up, and each result
//! that reads one of those. [run] computes them, inputs before what reads them. No lane is lost on the way: a result
//! shows until its new one does, and one whose new one is refused stays and says why (module `analysis::replace`).

use crate::analysis::replace::Left;
use crate::offer::Offer;
use crate::offers::Known;
use crate::recipes::Recipes;
use crate::work::{Host, Reply};
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::{ActorId, RunId, TrackId, TrackRef};
use sw_capture::eventfull_store::{Stale, StaleInput, Store, StoreError};
use sw_session_api::{JobId, SessionError};
use wire_weaver::call::CallError;

/// What ends the id of the entry that computes a result again; its kind comes first: "rate.recompute".
const SUFFIX: &str = ".recompute";

/// Whether `id` is that of the entry that computes a stale result again.
pub fn is_entry(id: &str) -> bool {
    id.ends_with(SUFFIX)
}

/// A part of a result lane: what it reads and what it writes.
#[derive(Debug, Clone, Copy)]
struct Link {
    /// What begins the ids of its kind's entries: "rate".
    kind: &'static str,
    input: TrackRef,
    output: TrackRef,
    job: Option<JobId>,
}

/// The parts of every result lane of `known`.
fn links(known: &Known) -> Vec<Link> {
    let link = |kind| move |(input, output, job)| Link { kind, input, output, job };
    let spectrograms = known.spectrograms.iter().map(|s| (s.input, s.output, s.job)).map(link("spectrogram"));
    let bursts = known.bursts.iter().map(|b| (b.input, b.output, b.job)).map(link("bursts"));
    let rates = known.rates.iter().map(|r| (r.input, r.output, r.job)).map(link("rate"));
    let filters = known.filters.iter().map(|f| (f.input, f.output, f.job)).map(link("filter"));
    let heat_maps = known.heat_maps.iter().map(|h| (h.input, h.output, h.job)).map(link("heat_map"));
    let operators = known.operators.iter().map(|o| (o.input, o.output, o.job)).map(link("operator"));
    let events = rates.chain(filters).chain(heat_maps);
    spectrograms.chain(bursts).chain(events).chain(operators).collect()
}

/// Why a lane's result is not computed again.
#[derive(Debug)]
pub enum Off {
    /// Nothing it reads changed since.
    Current,
    /// Its input is still recorded.
    Recording,
    /// Its input is gone from its track.
    Gone,
    /// The result it reads was computed again and holds nothing.
    Empty,
    /// Its job runs.
    Running,
    /// Another run lies over its input, or its input counts another clock than its track now.
    Covered,
    /// No analysis of this version computed it.
    Unknown,
    /// The project does not read.
    Unread(StoreError),
}

impl Off {
    /// The reason in a few words, as a refused command answers it.
    pub fn short(&self) -> String {
        match self {
            Self::Unread(error) => format!("the project does not read: {error}"),
            off => off.words().0.to_owned(),
        }
    }

    /// The reason and what would help, as the entry says it on hover.
    fn hover(&self) -> String {
        match self {
            Self::Unread(error) => format!("The project does not read: {error}"),
            off => off.words().1.to_owned(),
        }
    }

    /// The reason in a few words, then with what would help.
    fn words(&self) -> (&'static str, &'static str) {
        match self {
            Self::Current => ("the result is up to date", "Nothing to compute again: what this lane reads has not changed since."),
            Self::Recording => (
                "its input is still recorded: stop the recording first",
                "What this lane reads is still being recorded: stop the recording first.",
            ),
            Self::Gone => (
                "its input is gone from its track",
                "What this lane was computed from is gone from its track: place it there again first.",
            ),
            Self::Empty => (
                "the result it reads holds nothing: compute that again first",
                "The lane this one reads was computed again and holds nothing: compute that one again first.",
            ),
            Self::Running => ("it is being computed", "This lane is being computed: wait until its job ends."),
            Self::Covered => (
                "another run covers its input: the same would come out",
                "Another run lies over what this lane was computed from. The same samples would be read again: move or remove the \
                 run on top.",
            ),
            Self::Unknown => (
                "no analysis of this version computed it",
                "This version of Scopewright has no analysis that computed this lane.",
            ),
            Self::Unread(_) => ("the project does not read", "The project does not read."),
        }
    }
}

/// The results to compute again for one lane.
#[derive(Debug)]
pub struct Plan {
    track: TrackId,
    /// The parts, inputs in no order: [run] sorts them.
    parts: Vec<Link>,
}

impl Plan {
    /// The runs the results read. The writer of one that gets no more is closed before [run], else the new result is
    /// stale at once: its input could be written on.
    pub fn inputs(&self) -> Vec<RunId> {
        self.parts.iter().map(|part| part.input.run).collect()
    }
}

/// What computing the result lane of `track` of `store` again takes.
///
/// # Errors
///
/// [Off]: why nothing can be computed again.
pub fn plan(store: &Store, known: &Known, track: TrackId) -> Result<Plan, Off> {
    let links = links(known);
    if !links.iter().any(|link| link.output.track == track) {
        return Err(Off::Unknown);
    }
    let mut again = BTreeSet::new();
    let mut off = Off::Current;
    for stale in stale_up_from(store, &links, track).map_err(Off::Unread)? {
        match refused(store, known, (&links, &stale)) {
            None => _ = again.insert(stale.run),
            Some(why) if matches!(off, Off::Current) => off = why,
            Some(_) => {}
        }
    }
    if again.is_empty() {
        return Err(if matches!(off, Off::Current) {
            current(known, &links, track)
        } else {
            off
        });
    }
    // what reads a result computed again reads the new one
    while let Some(reader) = links.iter().find(|link| again.contains(&link.input.run) && !again.contains(&link.output.run)) {
        again.insert(reader.output.run);
    }
    let parts = links.into_iter().filter(|link| again.contains(&link.output.run)).collect();
    Ok(Plan { track, parts })
}

/// Why the result lane of `track`, which reads nothing stale, is not computed again: its job runs, or it is up to date.
fn current(known: &Known, links: &[Link], track: TrackId) -> Off {
    let mut jobs = links.iter().filter(|link| link.output.track == track).filter_map(|link| link.job);
    if jobs.any(|job| known.running.contains(&job)) {
        Off::Running
    } else {
        Off::Current
    }
}

/// The stale inputs of `track` and of each result of `links` it reads, however far up.
fn stale_up_from(store: &Store, links: &[Link], track: TrackId) -> Result<Vec<StaleInput>, StoreError> {
    let timeline = store.timeline()?;
    let mut tracks = vec![track];
    let mut stale = Vec::new();
    let mut at = 0;
    while let Some(track) = tracks.get(at).copied() {
        at += 1;
        stale.extend(timeline.stale(track)?);
        for link in links.iter().filter(|link| link.output.track == track) {
            let up = link.input.track;
            if !tracks.contains(&up) && links.iter().any(|other| other.output.track == up) {
                tracks.push(up);
            }
        }
    }
    // a run of no known result, shown over the same lane, is not this version's to compute
    stale.retain(|stale| links.iter().any(|link| link.output.run == stale.run));
    Ok(stale)
}

/// Why the part `stale` names is not computed again; `None`: it can be.
fn refused(store: &Store, known: &Known, (links, stale): (&[Link], &StaleInput)) -> Option<Off> {
    let on = crate::analysis::runs_over(store, stale.track);
    let part = links.iter().find(|link| link.output.run == stale.run && link.input.track == stale.track);
    if let Some(anew) = part.map(|part| part.input.run).filter(|run| *run != stale.input) {
        // what it read was computed again: it reads the run written in its place
        return (!on.contains(&anew) && !store.is_written(anew)).then_some(Off::Empty);
    }
    if !on.contains(&stale.input) {
        return Some(Off::Gone);
    }
    match stale.why {
        Stale::Grew | Stale::RangeUnknown => (known.recording == Some(stale.input)).then_some(Off::Recording),
        Stale::NoPointer => Some(Off::Gone),
        Stale::Replaced(_) | Stale::OtherClock { .. } => Some(Off::Covered),
    }
}

/// The entry of the lane of `track` of `store` that computes it again; `None` for a lane that is no result, or one of
/// a producer this version does not know that is not stale.
pub(crate) fn entry(store: &Store, known: &Known, track: TrackId) -> Option<Offer> {
    let off = plan(store, known, track).err();
    let kind = links(known).iter().find(|link| link.output.track == track).map(|link| link.kind);
    if kind.is_none() {
        store.timeline().ok()?.stale(track).ok().filter(|stale| !stale.is_empty())?;
    }
    Some(Offer {
        id: format!("{}{SUFFIX}", kind.unwrap_or("unknown")),
        label: "Compute again".to_owned(),
        hover: "Computes this lane again with the settings it has, over what its input holds now. A stale result it reads is \
                computed first, and what reads this lane after it."
            .to_owned(),
        off: off.map(|off| off.hover()),
        menu: Vec::new(),
        checked: None,
    })
}

/// Computes the results of `plan` again as jobs of `actor`, each in place of the one before once it shows: the job of
/// the lane the plan is for. Where that lane's new part follows once what it reads is computed, the job of that.
///
/// A result whose new one is refused stays as it was, and its lane says why.
///
/// # Errors
///
/// What the begin of that lane's part answers, or of the result it reads; a refusal no job of the full list could say.
pub fn run<H: Host>((session, actor): (&Arc<H>, ActorId), plan: &Plan) -> Reply<JobId> {
    let runs: BTreeSet<RunId> = plan.parts.iter().map(|part| part.output.run).collect();
    let anew = Recipes::of(&**session).only(&runs).run((session, actor), |_| false);
    let mut follow: BTreeSet<RunId> = BTreeSet::new();
    let mut untold = None;
    for (runs, error) in anew.refused {
        match crate::kinds::left((session, actor), &runs, &error) {
            Some(Left::Follows) => follow.extend(runs),
            Some(Left::Told) if !runs.iter().any(|run| own(plan).any(|part| part.output.run == *run)) => {}
            _ => untold = Some(error),
        }
    }
    crate::kinds::fill(session, actor);
    let job = |run| anew.runs.get(&run).copied().flatten().map(|(job, _)| job);
    let follows = || own(plan).filter(|part| follow.contains(&part.output.run)).find_map(|part| job(part.input.run));
    let begun = own(plan).find_map(|part| job(part.output.run)).or_else(follows);
    match (begun, untold) {
        (Some(job), None) => Ok(job),
        (_, error) => Err(error.unwrap_or(CallError::Api(SessionError::NotFound))),
    }
}

/// The parts of the lane `plan` is for.
fn own(plan: &Plan) -> impl Iterator<Item = &Link> {
    plan.parts.iter().filter(|part| part.output.track == plan.track)
}

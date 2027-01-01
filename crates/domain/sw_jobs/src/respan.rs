//! Another span for a result lane (TL-361): the whole track, or the selection.
//!
//! The lane keeps its place, its settings and its track; what it showed stays until its new result shows.
//! `offers` lists the entries of the lane's menu, and of the card over the part the lane does not cover.
//! `session.analyses.set_span` runs them; [refused] says why it would not.

use crate::analysis::span::shown_covers;
use crate::analysis::{lane, runs_over, several};
use crate::links::{Link, links};
use crate::offer::Offer;
use crate::offers::Known;
use crate::work::{Host, Reply};
use std::sync::Arc;
use sw_api_types::{ActorId, TimeRange, TrackId, TrackRef};
use sw_capture::Captures;
use sw_session_api::JobId;

/// What an entry of a result lane does with its span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// Computes the lane over the whole track.
    Whole,
    /// Computes the lane over the selection.
    Selection,
    /// Shows the span the lane covers.
    Show,
}

impl Entry {
    /// Every entry, in the menu's order.
    const ALL: [Self; 3] = [Self::Whole, Self::Selection, Self::Show];

    /// What ends its id; the lane's kind comes first: "rate.span.whole".
    fn suffix(self) -> &'static str {
        match self {
            Self::Whole => ".span.whole",
            Self::Selection => ".span.selection",
            Self::Show => ".span.show",
        }
    }

    /// The entry `id` names; `None` for another's id.
    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|entry| id.ends_with(entry.suffix()))
    }

    /// What it says, and what it does.
    fn words(self) -> (&'static str, &'static str) {
        match self {
            Self::Whole => (
                "Compute the whole track",
                "Computes this lane over all of its track, with the settings it has. What it shows now stays until then.",
            ),
            Self::Selection => (
                "Compute the selection",
                "Computes this lane over the selected span in place of what it covers now, with the settings it has. What it \
                 shows now stays until then.",
            ),
            Self::Show => ("Show it", "Zooms the timeline to the span this lane covers."),
        }
    }
}

/// Why a lane does not take a span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// No analysis of this version computed the lane.
    Unknown,
    /// It covers the whole track already.
    Whole,
    /// It covers that span already.
    Same,
    /// The span holds no run of its track.
    Uncovered,
}

impl Refused {
    /// The reason in a few words, as a refused command answers it.
    pub fn short(self) -> &'static str {
        match self {
            Self::Unknown => "no analysis of this version computed it",
            Self::Whole => "the lane covers the whole track already",
            Self::Same => "the lane covers that span already",
            Self::Uncovered => "the span holds no run of its track",
        }
    }

    /// The reason and what would help, as the entry says it on hover.
    fn hover(self) -> &'static str {
        match self {
            Self::Unknown => "This version of Scopewright has no analysis that computed this lane.",
            Self::Whole => "This lane covers its whole track already.",
            Self::Same => "This lane covers the selection already: select another span.",
            Self::Uncovered => "The selection holds no run of this lane's track: select a span over one of its files or recordings.",
        }
    }
}

/// Why the result lane of `track` in `captures` would not take `span`; `None`: it can.
pub fn refused(captures: &Captures, known: &Known, (track, span): (TrackId, Option<TimeRange>)) -> Option<Refused> {
    let Some(link) = newest(&links(known), track) else {
        return Some(Refused::Unknown);
    };
    refused_by(captures, &link, span)
}

/// [refused] for the lane of `link`.
fn refused_by(captures: &Captures, link: &Link, span: Option<TimeRange>) -> Option<Refused> {
    let Some(over) = span else {
        return link.span.is_none().then_some(Refused::Whole);
    };
    if link.span == span {
        return Some(Refused::Same);
    }
    let track = link.input.track;
    let covered = runs_over(captures.store(), track)
        .into_iter()
        .any(|run| shown_covers(captures, TrackRef { run, track }, over));
    (!covered).then_some(Refused::Uncovered)
}

/// The newest part of the result lane of `track` among `links`: the lane's span is its.
fn newest(links: &[Link], track: TrackId) -> Option<Link> {
    links.iter().rfind(|link| link.output.track == track).copied()
}

/// The span the result lane of `track` covers alone; `None` for one over its whole track, or a track of no result.
pub fn span_of(known: &Known, track: TrackId) -> Option<TimeRange> {
    newest(&links(known), track)?.span
}

/// The entries about the span of the result lane of `track` in `captures`, `selection` the span selected; none for a
/// lane that is no result. All of them always, those that do nothing now off with the reason.
pub(crate) fn offers(captures: &Captures, track: TrackId, (known, selection): (&Known, Option<TimeRange>)) -> Vec<Offer> {
    let Some(link) = newest(&links(known), track) else {
        return Vec::new();
    };
    let off = |entry| match entry {
        Entry::Whole => refused_by(captures, &link, None).map(Refused::hover),
        Entry::Selection if selection.is_none() => Some("Nothing is selected: drag over a stretch of time first."),
        Entry::Selection => refused_by(captures, &link, selection).map(Refused::hover),
        Entry::Show => link.span.is_none().then_some("This lane covers its whole track: there is no span to show."),
    };
    let offer = |entry: Entry| {
        let (label, hover) = entry.words();
        Offer {
            id: format!("{}{}", link.kind, entry.suffix()),
            label: label.to_owned(),
            hover: hover.to_owned(),
            off: off(entry).map(str::to_owned),
            menu: Vec::new(),
            checked: None,
        }
    };
    Entry::ALL.into_iter().map(offer).collect()
}

/// Lets the result lane of `track` cover `span` from now on, the whole track with `None`, computed as jobs of the
/// actor with the settings it has: the job of its first part. What it showed stays until its new result shows, and
/// comes back where that fails. `None` for a track of no result.
pub fn set<H: Host>(session: (&Arc<H>, ActorId), on: (TrackId, Option<TimeRange>)) -> Option<Reply<JobId>> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(begun) = lane::respan(&crate::spectrogram::KIND, session, on, crate::spectrogram::part) {
        return Some(begun);
    }
    lane::respan(&crate::bursts::KIND, session, on, crate::bursts::part)
        .or_else(|| lane::respan(&crate::rate::KIND, session, on, crate::follow::part::<eventfull_rate::Producer, H>))
        .or_else(|| lane::respan(&crate::filter::KIND, session, on, crate::follow::part::<eventfull_filter::Producer, H>))
        .or_else(|| lane::respan(&crate::heat_map::KIND, session, on, crate::follow::part::<eventfull_histogram::Producer, H>))
        .or_else(|| lane::respan(&crate::packets::KIND, session, on, crate::packets::part))
        .or_else(|| {
            let part = crate::follow::part::<sw_producers::burst_groups::Producer, H>;
            lane::respan(&crate::burst_groups::KIND, session, on, part)
        })
        .or_else(|| lane::respan(&crate::operator::KIND, session, on, crate::operator::part))
        .or_else(|| several::respan(&crate::scripted::KIND, session, on, crate::scripted::part))
        .or_else(|| several::respan(&crate::programmed::KIND, session, on, crate::programmed::part_later))
}

//! Links that outlast the session (PLAT-86): a target written as a place of [sw_address], and such a place found in a
//! session and shown.
//!
//! A place keeps its times on the clock of its track, or on UTC without one, as the time of a session starts anew at each
//! open. What the project no longer has is told, and the rest is shown.

use super::{Followed, LinkHost, LinkedSession as _, Look, show_place};
use std::sync::Arc;
use sw_address::{Clock, ClockId, Place, Span, Time, Track};
use sw_api_types::{ItemRef, LookupError, SessionId, SessionTime, TargetOwned, TimeRange, TrackRef};
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{Captures, ClockKey, ClockPlace, Tick};
use sw_session::{Mover, Run, Tape};
use sw_session_api::ChangeKind;
use sw_track_reads::TrackHost as _;
use sw_view_api::ViewError;
use wire_weaver::call::CallError;
use ww_si::units::Item;
use ww_si::{Index, Nanos};

/// The place of `target` in `session`, whose project is called `name`: the track when it is on one, its time, its item and
/// what the timeline shows. Neither a layout nor a path is in it.
///
/// # Errors
///
/// [LookupError] when the session closed or the target is not there.
pub fn place_in<H: LinkHost>(host: &H, session: SessionId, (name, target): (&str, &TargetOwned)) -> Result<Place, LookupError> {
    let look = Look::of(host, session).ok_or(LookupError::NoSession)?;
    let spot = look.spot(target)?;
    let shown = look.session.view().get().visible.range;
    let captures = &look.captures;
    let track = match spot.tracks.as_slice() {
        [track] => Some(*track),
        _ => None,
    };
    let (clock, on) = track.and_then(|track| run_clock(captures, track)).unwrap_or_else(|| utc(captures));
    let off_session = |range: TimeRange| {
        let tick = |at: SessionTime| on.tick_floor(Tick(at.raw()));
        span_of(tick(range.start)?, tick(range.end)?)
    };
    let time = Time {
        clock,
        at: (!spot.is_whole).then(|| off_session(spot.range)).flatten(),
        // a view that showed nothing yet stands at one moment
        view: (shown.start < shown.end).then(|| off_session(shown)).flatten(),
    };
    Ok(Place {
        track: track.map(|at| Track { name: look.label(at).unwrap_or_default(), at: Some(at) }),
        item: spot.items.first().and_then(|item| lasting_item(*item, track)),
        time: (time.at.is_some() || time.view.is_some()).then_some(time),
        ..Place::of(captures.store().project().id(), name)
    })
}

/// The number of `item` on its track, as a link gives it beside `track`. `None` for one that came late: another run holds it, and
/// its number there is that of another item of the track. Such a link leads to the item's time.
fn lasting_item(item: ItemRef, track: Option<TrackRef>) -> Option<Index<Item, u64>> {
    track.is_none_or(|track| track.run == item.run).then_some(Index::new(item.ordinal))
}

/// Shows, as `by`, what of `place` is in `session`, as a click on a link to it does; what is not there, in words.
///
/// The project is the caller's to compare: a place of another one finds nothing here.
///
/// # Errors
///
/// When the session closed, or `by` may not move the view.
pub fn show_lasting<H: LinkHost>(host: &H, session: SessionId, by: Mover, place: &Place) -> Result<Vec<String>, CallError<ViewError>> {
    let session = host.session(session).ok_or_else(|| super::lookup(LookupError::NoSession))?;
    let look = Look::new(host, Arc::clone(&session));
    let Reached { target, view, notes } = reached(&look, place);
    if let Some(target) = &target {
        show_place(host, &session, by, (&look, target))?;
    }
    if let Some(view) = view {
        session.change_view(|shown| shown.show(by, view, None)).map_err(CallError::Api)?;
        if target.is_none() {
            host.links().followed.insert(session.id(), Followed::waiting(TargetOwned::Range(view), None));
            host.reveal_timeline(session.id());
        }
        // after it is kept: the timeline that reads the view on this finds it
        session.note(ChangeKind::View);
        session.publish_presence();
    }
    Ok(notes)
}

/// What of a place a session has.
struct Reached {
    target: Option<TargetOwned>,
    view: Option<TimeRange>,
    /// What it has not, in words.
    notes: Vec<String>,
}

/// Looks `place` up: the item when it is there, else the time on the track, else the time or the track alone.
fn reached<H: LinkHost>(look: &Look<'_, H>, place: &Place) -> Reached {
    let mut notes = Vec::new();
    let track = place.track.as_ref().and_then(|track| track_of(look, track, &mut notes));
    let (at, view) = place.time.map_or((None, None), |time| times_of(look, (time, track), &mut notes));
    let is_same = track.is_some() && track == place.track.as_ref().and_then(|track| track.at);
    let item = place.item.zip(track.filter(|_| is_same)).and_then(|(ordinal, TrackRef { run, track })| {
        let item = TargetOwned::Item(ItemRef { run, track, ordinal: ordinal.get() });
        look.spot(&item).is_ok().then_some(item)
    });
    if place.item.is_some() && item.is_none() {
        notes.push("The item of the link is not in the project any more".to_owned());
    }
    let target = item.or(match (track, at) {
        (Some(track), Some(range)) => Some(TargetOwned::Stretch { track, range }),
        (Some(track), None) => Some(TargetOwned::Track(track)),
        (None, Some(TimeRange { start, end })) if start == end => Some(TargetOwned::Time(start)),
        (None, Some(range)) => Some(TargetOwned::Range(range)),
        (None, None) => None,
    });
    Reached { target, view, notes }
}

/// The track a link names: itself, else the only one of its name.
fn track_of<H: LinkHost>(look: &Look<'_, H>, track: &Track, notes: &mut Vec<String>) -> Option<TrackRef> {
    if let Some(at) = track.at.filter(|at| look.track(*at).is_ok()) {
        return Some(at);
    }
    let name = track.name.as_str();
    if name.is_empty() {
        notes.push("The track of the link is not in the project any more".to_owned());
        return None;
    }
    let named = named(look, name);
    match (named.as_slice(), track.at) {
        ([one], None) => Some(*one),
        ([one], Some(_)) => {
            notes.push(format!("The track of the link is not there any more: another one called {name} is shown"));
            Some(*one)
        }
        ([], _) => {
            notes.push(format!("The project has no track called {name}"));
            None
        }
        _ => {
            notes.push(format!("Several tracks are called {name}, and none of them is the one of the link"));
            None
        }
    }
}

/// The tracks called `name`, at most two: those whose lane shows it, else those of the tapes that no lane shows, such as the acts
/// of a closed run. A track without a lane is called by its label, in a link too.
fn named<H: LinkHost>(look: &Look<'_, H>, name: &str) -> Vec<TrackRef> {
    let lanes = look.captures.lanes().ok();
    let shown = lanes
        .iter()
        .flat_map(|lanes| lanes.facts())
        .filter(|lane| lane.project.is_none() && lane.display == name);
    let shown: Vec<TrackRef> = shown.map(|lane| TrackRef { run: lane.run, track: lane.id }).take(2).collect();
    if !shown.is_empty() {
        return shown;
    }
    let runs: Vec<_> = look.session.tapes().list().iter().flat_map(Tape::runs).map(Run::id).collect();
    let mut found: Vec<TrackRef> = Vec::new();
    for run in runs {
        let Ok(described) = look.captures.store().described(run) else {
            continue;
        };
        for def in described.tracks.values().filter(|def| def.label == name) {
            let at = TrackRef { run, track: track_def_id(def) };
            // a lane that shows it has another name
            if found.iter().any(|known| known.track == at.track) || look.captures.lane_name(at.track).is_some() {
                continue;
            }
            found.push(at);
            if found.len() > 1 {
                return found;
            }
        }
    }
    found
}

/// The times of a link in the time of the session of `look`: the one it is about, and what the view shows.
fn times_of<H: LinkHost>(
    look: &Look<'_, H>,
    (time, track): (Time, Option<TrackRef>),
    notes: &mut Vec<String>,
) -> (Option<TimeRange>, Option<TimeRange>) {
    let captures = &look.captures;
    let place = match time.clock {
        Clock::Utc => Some(utc(captures).1),
        Clock::Run(ClockId(key)) => {
            let of_track = || track.and_then(|track| run_clock(captures, track)).map(|(_, place)| place);
            captures.placement().place(ClockKey(key)).or_else(of_track)
        }
    };
    let Some(place) = place else {
        notes.push("The project does not know the clock of the link's time".to_owned());
        return (None, None);
    };
    let on_session = |span: Span| {
        let at = |at: Nanos<i64>| place.checked_to_session(Tick(at.get()));
        span_of(at(span.from())?, at(span.to())?).map(range_of)
    };
    let (at, view) = (time.at.and_then(on_session), time.view.and_then(on_session));
    if at.is_some() != time.at.is_some() {
        notes.push("The time of the link lies beyond any recording".to_owned());
    }
    // a view of no length shows nothing
    (at, view.filter(|view| view.start < view.end))
}

/// `span` as a range of session time.
fn range_of(span: Span) -> TimeRange {
    TimeRange {
        start: SessionTime::new(span.from()),
        end: SessionTime::new(span.to()),
    }
}

/// The span of a link from `start` to `end`.
fn span_of(start: Tick, end: Tick) -> Option<Span> {
    Span::new(Nanos::new(start.0), Nanos::new(end.0))
}

/// The clock of the run of `track`, and where it sits on the session's; `None` for a run on no placed clock.
fn run_clock(captures: &Captures, track: TrackRef) -> Option<(Clock, ClockPlace)> {
    let place = captures.place_of(track.run).ok()??;
    // TODO(FILE-38): S8 writes the times of a clock of other steps, until then such a link tells UTC
    let at = place.at.of_nanoseconds("a link").ok()?;
    Some((Clock::Run(ClockId(place.clock.0)), at))
}

/// UTC, and where it sits on the session's clock.
fn utc(captures: &Captures) -> (Clock, ClockPlace) {
    (Clock::Utc, ClockPlace::starting_at(Tick(captures.session().wall_zero().0.saturating_neg())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_late_testkit::LateTrack;

    #[test]
    fn a_lasting_link_gives_no_number_of_an_item_that_came_late() {
        let made = LateTrack::of_texts().close();
        let [(holder, ordinal)] = made.late()[..] else {
            panic!("one item came late")
        };
        let track = TrackRef {
            run: sw_compare::home_of(&made.captures, holder),
            track: made.track,
        };
        assert_eq!(track.run, made.run, "its track is that of the run it came late to");
        let item = |run, ordinal| ItemRef { run, track: made.track, ordinal };
        assert_eq!(lasting_item(item(holder, ordinal), Some(track)), None);
        assert_eq!(lasting_item(item(made.run, 1), Some(track)), Some(Index::new(1)));
    }
}

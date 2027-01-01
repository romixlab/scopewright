//! What a new marker is put on (TL-377): the selection, the item under the pointer or the cursor's time.

use super::along;
use core::ops::Range;
use egui::{Pos2, Rect, Ui};
use eventfull_time::Rounding;
use eventfull_timeline::widget::Timeline;
use eventfull_view::{Orientation, Selection, ViewState, Viewport};
use sw_api_types::eventfull_core::{AnchorOwned, OnOwned, Place};
use sw_api_types::ww_si::units::Item;
use sw_api_types::ww_si::{Count, Nanos};
use sw_api_types::{ItemRef, RunId, SELECTION_MAX, SessionTime, TargetOwned, TimeRange, TrackId};
use sw_capture::eventfull_store::{JoinedReads, StoreError};
use sw_capture::{Captures, RunWithLate, Tick, TickSpan, home_of};
use sw_commands::Commands;
use sw_linked_ui::linked::session_span;
use sw_linked_ui::names::lane_name;

/// Why items apart take no marker.
const ITEMS_APART: &str = "Select one item, items in a row on one lane, or a range: a marker goes on one place";
/// Why no marker is placed without a place.
const NOWHERE: &str = "Click a lane to set the cursor, or point at one: the marker goes there";

/// A place a marker can go on.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Aim {
    /// The place, as `view.mark` takes it.
    pub(super) target: TargetOwned,
    /// When it starts, where the editor stands; `None` when that does not read.
    pub(super) at: Option<Tick>,
    /// The place in words: `at 5 s`.
    pub(super) what: String,
}

/// What lies under the pointer on the lanes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Pointed {
    /// The items under it, drawn as one there.
    pub(super) items: Option<Under>,
    /// The time under it.
    pub(super) at: Tick,
}

/// Items of a track in a row, as the lane shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Under {
    /// The first one.
    pub(super) first: ItemRef,
    /// How many they are.
    pub(super) count: Count<Item, u32>,
    /// The time they cover, on the session's clock, where one that came late is among several: no run holds them in a row, so the
    /// first and a count do not name them.
    pub(super) mixed: Option<TickSpan>,
}

/// The session a marker is put in: its commands and its data.
#[derive(Clone, Copy)]
pub(crate) struct Session<'a> {
    pub(crate) commands: &'a Commands,
    pub(crate) captures: &'a Captures,
}

/// The time under the pointer of `ui` on the lanes in `area`; `None` beside the lanes or under another window.
pub(super) fn tick_at(ui: &Ui, (view, area, o): (&ViewState, Rect, Orientation)) -> Option<Tick> {
    let at: Pos2 = ui.input(|input| input.pointer.latest_pos())?;
    let is_over = ui
        .ctx()
        .layer_id_at(at)
        .is_none_or(|layer| layer == ui.layer_id() || layer.order == egui::Order::Tooltip);
    if !area.contains(at) || !is_over {
        return None;
    }
    let viewport = Viewport::new(f64::from(along(area.size().to_pos2(), o)))?;
    let px = along(at, o) - along(area.min, o);
    view.tick_at_px(f64::from(px), viewport, Rounding::NearestEven).ok()
}

/// What lies under the pointer of `ui` on the lanes `aimed` at, as last read; `None` beside the lanes or under another window.
/// It reads the track pointed at: for a click or a key, not for each frame.
pub(super) fn pointed(ui: &Ui, captures: &Captures, (timeline, view, area, o): super::Aimed<'_>) -> Option<Pointed> {
    let at = tick_at(ui, (view, area, o))?;
    let items = timeline.hovered().and_then(|(lane, places, _)| {
        let run = timeline.tracks().get(lane)?.run;
        under(captures, (run, lane.track), places).ok().flatten()
    });
    Some(Pointed { items, at })
}

/// The items at `places` of `track` of `run`, each named by the run that holds it; `None` where none is.
fn under(captures: &Captures, (run, track): (RunId, TrackId), places: Range<u64>) -> Result<Option<Under>, StoreError> {
    let Some(count) = places.end.checked_sub(places.start).and_then(|count| u32::try_from(count).ok()) else {
        return Ok(None);
    };
    let held = RunWithLate::open(captures.store(), run)?;
    let Some(reads) = held.events(track)? else { return Ok(None) };
    let named = |place| reads.item(place).map(|item| item.map(|(run, ordinal)| ItemRef { run, track, ordinal }));
    let Some(last) = places.end.checked_sub(1).filter(|_| count > 0) else {
        return Ok(None);
    };
    let (Some(first), Some(last)) = (named(places.start)?, named(last)?) else {
        return Ok(None);
    };
    let apart = last.ordinal.checked_sub(first.ordinal).and_then(|between| between.checked_add(1));
    let is_row = count == 1 || (first.run == run && last.run == run && apart == Some(u64::from(count)));
    let mixed = if is_row { None } else { covered(captures, (run, &reads), places)? };
    Ok(Some(Under { first, count: Count::new(count), mixed }))
}

/// The time from the start of the first item at `places` of `reads`, a track of `run`, to the end of the last, on the session's
/// clock; `None` for a run without a place on it.
fn covered(captures: &Captures, (run, reads): (RunId, &JoinedReads<'_>), places: Range<u64>) -> Result<Option<TickSpan>, StoreError> {
    let Ok(Some(place)) = captures.place_of(run) else { return Ok(None) };
    let last = places.end.saturating_sub(1);
    let (Some(first), Some(last)) = (reads.times(places.start)?, reads.times(last)?) else {
        return Ok(None);
    };
    let on_session = |tick: i64| Tick(tick.saturating_add(place.shift.0));
    Ok(TickSpan::new(on_session(first.start), on_session(last.end)))
}

/// Where the marker of a key goes: on the selection, else what is `pointed` at, else at the cursor.
///
/// # Errors
///
/// Why there is no one place, for the person.
pub(super) fn by_key(session: Session<'_>, view: &ViewState, pointed: Option<Pointed>) -> Result<Aim, &'static str> {
    if let Some(aim) = on_selection(session, view.selection()) {
        return aim;
    }
    if let Some(aim) = pointed.and_then(|pointed| on_pointed(session, pointed)) {
        return Ok(aim);
    }
    at_time(view, pointed)
}

/// Where the marker of a lane's menu goes: on the item that was `clicked`, else on the selection, else at the cursor.
///
/// # Errors
///
/// As [by_key].
pub(super) fn by_lane(session: Session<'_>, view: &ViewState, clicked: Option<Pointed>) -> Result<Aim, &'static str> {
    if let Some(aim) = clicked.and_then(|clicked| on_pointed(session, clicked)) {
        return Ok(aim);
    }
    on_selection(session, view.selection()).unwrap_or_else(|| at_time(view, clicked))
}

/// The place of `selection`, or why it is not one place; `None` when nothing is selected.
pub(super) fn on_selection(session: Session<'_>, selection: &Selection) -> Option<Result<Aim, &'static str>> {
    if let Some(range) = selection.range() {
        return Some(Ok(on_range(session, range, selection.tracks())));
    }
    let (first, last) = (selection.items().first()?, selection.items().last()?);
    let is_one_lane = first.run == last.run && first.track == last.track;
    let count = u64::try_from(selection.items().len()).ok();
    // they are sorted, each once
    let is_row = is_one_lane && last.ordinal.checked_sub(first.ordinal).and_then(|between| between.checked_add(1)) == count;
    let count = count.filter(|_| is_row).and_then(|count| u32::try_from(count).ok());
    Some(match count {
        Some(count) => Ok(on_items(session, (*first, Count::new(count)), start_of(session.captures, *first))),
        None => match mixed_row(session.captures, selection.items()) {
            Some(range) => Ok(on_range(session, range, Some(&[first.track]))),
            None => Err(ITEMS_APART),
        },
    })
}

/// The time that `items` cover, which are in a row on one track with some that came late to it; `None` for others, and for more
/// than a selection of the session holds.
fn mixed_row(captures: &Captures, items: &[ItemRef]) -> Option<TickSpan> {
    let (first, last) = (items.first()?, items.last()?);
    // all of one run are in a row by their ordinals, or are not
    if first.run == last.run || items.len() > SELECTION_MAX {
        return None;
    }
    let run = home_of(captures.store(), first.run);
    let held = RunWithLate::open(captures.store(), run).ok()?;
    let reads = held.events(first.track).ok()??;
    covered(captures, (run, &reads), row_of(&reads, first.track, items)?).ok()?
}

/// The places of `items` in `reads`, the track `track`; `None` where they are not in a row there.
fn row_of(reads: &JoinedReads<'_>, track: TrackId, items: &[ItemRef]) -> Option<Range<u64>> {
    let place = |item: &ItemRef| {
        let item = Some(item).filter(|item| item.track == track)?;
        reads.place_of(item.run, item.ordinal).ok()?
    };
    let mut places = items.iter().map(place).collect::<Option<Vec<u64>>>()?;
    places.sort_unstable();
    let row = *places.first()?..places.last()?.checked_add(1)?;
    let held = row.end.checked_sub(row.start)?;
    (usize::try_from(held).ok()? == items.len()).then_some(row)
}

/// The place `range` is: a stretch of the track when `tracks` names one, else the time on every lane.
fn on_range(session: Session<'_>, range: TickSpan, tracks: Option<&[TrackId]>) -> Aim {
    let at = Some(range.start());
    let Some(span) = session_span(range).filter(|span| span.start < span.end) else {
        return at_tick(range.start());
    };
    let named = tracks.and_then(|tracks| match tracks {
        [track] => Some((stretch(session, range, *track)?, *track)),
        _ => None,
    });
    let when = when(span);
    match named {
        Some((target, track)) => Aim {
            target,
            at,
            what: format!("on {}, {when}", lane_name(session.captures, track)),
        },
        None => Aim { target: TargetOwned::Range(span), at, what: format!("on {when}") },
    }
}

/// `range` on `track`, as the session's commands name it.
fn stretch(session: Session<'_>, range: TickSpan, track: TrackId) -> Option<TargetOwned> {
    let clock = session.captures.saved_clock();
    let anchor = AnchorOwned {
        clock: clock.key,
        run: clock.run,
        place: Place::Span(range),
        on: OnOwned::Track(track),
    };
    session.commands.targets_of(&[anchor]).into_iter().next().flatten()
}

/// The items `pointed` at; `None` where none is.
fn on_pointed(session: Session<'_>, pointed: Pointed) -> Option<Aim> {
    let under = pointed.items?;
    Some(match under.mixed {
        Some(range) => on_range(session, range, Some(&[under.first.track])),
        None => on_items(session, (under.first, under.count), Some(pointed.at)),
    })
}

/// The items `first` and those after it, `count` together, which start `at`.
fn on_items(session: Session<'_>, (first, count): (ItemRef, Count<Item, u32>), at: Option<Tick>) -> Aim {
    let lane = lane_name(session.captures, first.track);
    if count.get() == 1 {
        let what = format!("on an item of {lane}");
        return Aim { target: TargetOwned::Item(first), at, what };
    }
    Aim {
        target: TargetOwned::Items { first, count },
        at,
        what: format!("on {} items of {lane}", count.get()),
    }
}

/// The cursor's time; without a cursor the time `pointed` at.
fn at_time(view: &ViewState, pointed: Option<Pointed>) -> Result<Aim, &'static str> {
    let at = view.cursor().or(pointed.map(|pointed| pointed.at)).ok_or(NOWHERE)?;
    Ok(at_tick(at))
}

fn at_tick(at: Tick) -> Aim {
    let time = Nanos::new(at.0);
    Aim {
        target: TargetOwned::Time(SessionTime::new(time)),
        at: Some(at),
        what: format!("at {time:#}"),
    }
}

/// When `item` starts, on the session's clock; `None` when that does not read: the editor then stands at the edge.
fn start_of(captures: &Captures, item: ItemRef) -> Option<Tick> {
    let run = home_of(captures.store(), item.run);
    let shift = captures.place_of(run).ok()??.shift;
    let times = RunWithLate::open(captures.store(), run).ok()?.times_of(item).ok()??;
    Some(Tick(times.start.saturating_add(shift.0)))
}

fn when(span: TimeRange) -> String {
    let at = |time: SessionTime| Nanos::new(time.raw());
    format!("{:#} to {:#}", at(span.start), at(span.end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_late_testkit::LateTrack;

    #[test]
    fn an_item_that_came_late_is_pointed_at_by_the_run_that_holds_it() {
        let made = LateTrack::of_texts().close();
        let [(holder, ordinal)] = made.late()[..] else {
            panic!("one item came late")
        };
        let of = (made.run, made.track);
        let item = |run, ordinal| ItemRef { run, track: made.track, ordinal };
        let at = |places| under(&made.captures, of, places).expect("the track reads").expect("items are there");
        let late = Under { first: item(holder, ordinal), count: Count::new(1), mixed: None };
        assert_eq!(at(1..2), late);
        let own = Under { first: item(made.run, 1), count: Count::new(2), mixed: None };
        assert_eq!(at(2..4), own, "two of the run in a row");
        let mixed = Under {
            first: item(made.run, 0),
            count: Count::new(3),
            mixed: TickSpan::new(Tick(10), Tick(30)),
        };
        assert_eq!(at(0..3), mixed, "no run holds the three in a row");
        assert_eq!(start_of(&made.captures, item(holder, ordinal)), Some(Tick(20)));
        assert_eq!(start_of(&made.captures, item(made.run, 1)), Some(Tick(30)));
    }

    #[test]
    fn items_in_a_row_with_one_that_came_late_cover_their_time() {
        let made = LateTrack::of_texts().close();
        let [(holder, ordinal)] = made.late()[..] else {
            panic!("one item came late")
        };
        let item = |run, ordinal| ItemRef { run, track: made.track, ordinal };
        let covers = |mut items: Vec<ItemRef>| {
            items.sort_unstable();
            mixed_row(&made.captures, &items)
        };
        let late = item(holder, ordinal);
        assert_eq!(covers(vec![late, item(made.run, 1)]), TickSpan::new(Tick(20), Tick(30)));
        assert_eq!(covers(vec![late, item(made.run, 2)]), None, "one between them is not selected");
        assert_eq!(covers(vec![item(made.run, 0), item(made.run, 2)]), None);
    }
}

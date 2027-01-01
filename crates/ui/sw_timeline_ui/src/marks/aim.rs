//! What a new marker is put on (TL-377): the selection, the item under the pointer or the cursor's time.

use super::along;
use egui::{Pos2, Rect, Ui};
use eventfull_time::Rounding;
use eventfull_timeline::widget::Timeline;
use eventfull_view::{Orientation, Selection, ViewState, Viewport};
use sw_api_types::eventfull_core::{AnchorOwned, OnOwned, Place};
use sw_api_types::ww_si::{Count, Nanos};
use sw_api_types::{ItemRef, SessionTime, TargetOwned, TimeRange, TrackId};
use sw_capture::{Captures, Tick, TickSpan};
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
    /// The first item under it and how many it stands for there.
    pub(super) items: Option<(ItemRef, Count<sw_api_types::ww_si::units::Item, u32>)>,
    /// The time under it.
    pub(super) at: Tick,
}

/// The session a marker is put in: its commands and its data.
#[derive(Clone, Copy)]
pub(crate) struct Session<'a> {
    pub(crate) commands: &'a Commands,
    pub(crate) captures: &'a Captures,
}

/// What lies under the pointer of `ui` on the lanes in `area` of `timeline`, as last read; `None` beside the lanes or
/// under another window.
pub(super) fn pointed(ui: &Ui, timeline: &Timeline, (view, area, o): (&ViewState, Rect, Orientation)) -> Option<Pointed> {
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
    let tick = view.tick_at_px(f64::from(px), viewport, Rounding::NearestEven).ok()?;
    let items = timeline.hovered().and_then(|(lane, ordinals, _)| {
        let count = u32::try_from(ordinals.end.checked_sub(ordinals.start)?).ok().filter(|count| *count > 0)?;
        let run = timeline.tracks().get(lane)?.run;
        let first = ItemRef { run, track: lane.track, ordinal: ordinals.start };
        Some((first, Count::new(count)))
    });
    Some(Pointed { items, at: tick })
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
        None => Err(ITEMS_APART),
    })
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
    Some(on_items(session, pointed.items?, Some(pointed.at)))
}

/// The items `first` and those after it, `count` together, which start `at`.
fn on_items(session: Session<'_>, (first, count): (ItemRef, Count<sw_api_types::ww_si::units::Item, u32>), at: Option<Tick>) -> Aim {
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
    let shift = captures.place_of(item.run).ok()??.shift;
    let run = captures.store().read_run(item.run).ok()?;
    let times = run.events.event_reads(item.track).ok()?.times(item.ordinal).ok()??;
    Some(Tick(times.start.saturating_add(shift.0)))
}

fn when(span: TimeRange) -> String {
    let at = |time: SessionTime| Nanos::new(time.raw());
    format!("{:#} to {:#}", at(span.start), at(span.end))
}

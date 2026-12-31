//! Ask an agent (AI-29): a line on the agent's prompt with a link to a lane or to the span selected, by dragging either
//! onto the agent's tile. The lane's menu is in `lane_asks`, the selection's in [crate::selected].

use crate::drawn::Drawn;
use crate::hints::time_at;
use egui::{CursorIcon, Pos2, Rect, Ui};
use eventfull_timeline::widget::{LaneId, Timeline};
use eventfull_view::lanes::Entry;
use eventfull_view::{LayoutOwned, Selection};
use std::sync::Arc;
use sw_agent::TileId;
use sw_api_types::{TimeRange, TrackId};
use sw_commands::{Commands, HandOver};
use sw_linked_ui::linked::session_span;
use sw_linked_ui::names::lane_name;
use sw_panels::carry::{self, Carried, Load};

/// What a notice of a refusal is headed.
const REFUSED: &str = "Not handed over";

/// Gives the keyboard to the tile that was `asked`, where the person goes on typing, or tells in a notice why nothing
/// was handed over.
pub(crate) fn tell(ctx: &egui::Context, asked: Result<TileId, String>) {
    match asked {
        Ok(tile) => carry::give_keys(ctx, tile),
        Err(why) => sw_panels::notice::raise(ctx, REFUSED, why),
    }
}

/// Hands `tracks` over a span, or whole, to the agent in `tile`; that tile.
pub(crate) fn hand(commands: &Commands, tile: TileId, what: (&[TrackId], Option<TimeRange>)) -> Result<TileId, String> {
    let what = handed(commands, what)?;
    commands.hand_over(tile, what).map_err(|why| why.to_string())?;
    Ok(tile)
}

/// What to hand over of `tracks` over a span, or whole, by the names their lanes have; the reason for a lane without
/// data.
pub(crate) fn handed(commands: &Commands, (tracks, span): (&[TrackId], Option<TimeRange>)) -> Result<HandOver, String> {
    let captures = commands.captures();
    let what = commands.handed(tracks, |track| lane_name(&captures, track), span);
    what.ok_or_else(|| "the lane holds no data".to_owned())
}

/// A drag of a lane's head or of the selected span, from its press until the frame after its release.
#[derive(Clone)]
struct Held {
    tracks: Vec<TrackId>,
    /// The span dragged; `None` for a whole lane.
    span: Option<TimeRange>,
    /// The timeline moves other lanes along with the one held, all selected by their heads. That one alone goes over.
    is_one_of_several: bool,
    /// The selection and the layout before the drag: the timeline moves the one along time and the lane among the
    /// others with the same drag.
    selection: Selection,
    layout: LayoutOwned,
    /// What is under the pointer, once it left the timeline.
    carried: Option<Arc<Carried>>,
    is_released: bool,
}

/// Lets the person drag a lane by its head, or the selected span, out of the timeline `drawn` in `ui` onto the tile of
/// an agent. Inside the timeline the drag goes on moving the lane or the span; a drop on a tile puts both back where
/// they were. Called each frame, after the timeline drew.
pub(crate) fn dragged(ui: &Ui, commands: &Commands, drawn: &mut Drawn) {
    let ctx = ui.ctx();
    let key = egui::Id::unique(("sw-timeline-ask-drag", drawn.timeline.id()));
    let mut held = ctx.data(|data| data.get_temp::<Held>(key));
    ctx.data_mut(|data| data.remove::<Held>(key));
    if ctx.input(|input| input.pointer.primary_pressed()) {
        held = pressed(ctx, commands, drawn);
    }
    let Some(mut held) = held else { return };
    if held.is_released {
        if held.carried.is_some_and(|carried| carried.is_taken()) {
            put_back(drawn, held.span.is_some(), (held.selection, held.layout));
        }
        return;
    }
    if held.carried.is_none() && has_left(ui) {
        held.carried = Some(carry::carry(ctx, load(commands, &held)));
    }
    if let Some(carried) = &held.carried {
        carried.keep_pointer(ctx);
    }
    if !ctx.input(|input| input.pointer.primary_down()) {
        if held.carried.is_none() {
            return;
        }
        // The tile may draw after the timeline: whether it took the drop is known in the next frame.
        held.is_released = true;
        ctx.request_repaint();
    }
    ctx.data_mut(|data| data.insert_temp(key, held));
}

/// What the drag `held` takes to a tile.
fn load(commands: &Commands, held: &Held) -> Load {
    let what = handed(commands, (&held.tracks, held.span));
    let one = what.as_ref().ok().filter(|_| held.is_one_of_several);
    let aside = one.map(|one| format!("{} alone, the lane you held. Select a span over several lanes to hand them over", one.name));
    Load { what, aside }
}

/// Puts the selection back where a drag of the span found it, or the lanes where a drag of a head did.
fn put_back(drawn: &mut Drawn, is_span: bool, (selection, layout): (Selection, LayoutOwned)) {
    if is_span {
        drawn.view.select(selection);
    } else {
        drawn.layout = layout;
    }
}

/// Whether a drag that moves something of the timeline in `ui` has the pointer outside it. The timeline shows such a
/// drag with the grabbing pointer; one that selects, scrubs or resizes takes nothing along.
fn has_left(ui: &Ui) -> bool {
    let is_moving = ui.ctx().output(|output| output.cursor_icon) == CursorIcon::Grabbing;
    let at = ui.input(|input| input.pointer.latest_pos());
    is_moving && at.is_some_and(|at| !ui.max_rect().contains(at))
}

/// What a press at the pointer may drag out of the timeline; `None` elsewhere and while no agent would take it.
fn pressed(ctx: &egui::Context, commands: &Commands, drawn: &Drawn) -> Option<Held> {
    let at = ctx.input(|input| input.pointer.press_origin())?;
    let (tracks, span) = grabbed(ctx, (drawn, at))?;
    if commands.agents_here().is_empty() {
        return None;
    }
    Some(Held {
        is_one_of_several: span.is_none() && tracks.iter().any(|track| moves_others(&drawn.timeline, *track)),
        tracks,
        span,
        selection: drawn.view.selection().clone(),
        layout: drawn.layout.clone(),
        carried: None,
        is_released: false,
    })
}

/// The lane whose head is at `at`, or the selected span when `at` is on it, with the tracks it covers.
pub(crate) fn grabbed(ctx: &egui::Context, (drawn, at): (&Drawn, Pos2)) -> Option<(Vec<TrackId>, Option<TimeRange>)> {
    let timeline = &drawn.timeline;
    let is_at = |rect: Option<Rect>| rect.is_some_and(|rect| rect.contains(at));
    if let Some(own) = own_lanes(timeline).find(|own| is_at(timeline.head_rect(own.lane))) {
        return Some((vec![own.track], None));
    }
    let selection = drawn.view.selection();
    let span = selection.range().and_then(session_span)?;
    let is_on_span = time_at(ctx, at).is_some_and(|time| span.contains(time))
        && own_lanes(timeline).any(|own| selection.covers(own.track) && is_at(timeline.lane_rect(own.lane)));
    is_on_span.then(|| (shown_of(timeline, |track| selection.covers(track)), Some(span)))
}

/// Whether a drag of `track`'s head in `timeline` takes other lanes along: it is one of several selected.
fn moves_others(timeline: &Timeline, track: TrackId) -> bool {
    let is_it =
        |lane: &LaneId| matches!(lane, LaneId::Track(lane) if lane.project.is_none() && timeline.tracks().track_of(*lane).track == track);
    timeline.selected_lanes().any(is_it) && timeline.selected_lanes().nth(1).is_some()
}

/// The tracks of [own_lanes] that `is_meant`, each once, in the order their lanes are shown: the first are the ones a
/// line names.
pub(crate) fn shown_of(timeline: &Timeline, is_meant: impl Fn(TrackId) -> bool) -> Vec<TrackId> {
    let mut shown = Vec::new();
    for own in own_lanes(timeline).filter(|own| is_meant(own.track)) {
        // the graphs of one track's numbers are lanes of it
        if !shown.contains(&own.track) {
            shown.push(own.track);
        }
    }
    shown
}

/// A lane of a track of the session's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OwnLane {
    /// What the timeline finds the lane by: the track, or a number's own id for a graph of its items (TL-378).
    pub(crate) lane: TrackId,
    /// The track that holds what the lane draws.
    pub(crate) track: TrackId,
}

/// The lanes of tracks in `timeline`, without those of a project compared with the session's: a link leads into the
/// session's own. In the order shown, the pinned ones first.
pub(crate) fn own_lanes(timeline: &Timeline) -> impl Iterator<Item = OwnLane> + '_ {
    let groups = &timeline.lanes().groups;
    let pinned = groups.iter().flat_map(|group| &group.pinned);
    pinned.chain(groups.iter().flat_map(|group| &group.entries)).filter_map(|entry| match entry {
        Entry::Track { track, .. } if track.project.is_none() => Some(OwnLane {
            lane: track.track,
            track: timeline.tracks().track_of(*track).track,
        }),
        _ => None,
    })
}

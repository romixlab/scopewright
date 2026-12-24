//! Ask an agent (AI-29): a line on the agent's prompt with a link to a lane or to the span selected. From the menu of
//! the lane or of the selection, or by dragging either onto the agent's tile.

use crate::drawn::Drawn;
use crate::hints::time_at;
use crate::names::track_name;
use crate::spans::session_span;
use egui::{CursorIcon, Pos2, Ui};
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions, LaneId, SelectionActions, Timeline};
use eventfull_view::lanes::Entry;
use eventfull_view::{LayoutOwned, Selection};
use std::sync::Arc;
use sw_agent::TileId;
use sw_api_types::{TimeRange, TrackId};
use sw_capture::TickSpan;
use sw_commands::{Commands, HandOver};
use sw_panels::carry::{self, Carried, Load};

/// The submenu, with an entry per agent.
const ASK: &str = "Ask";
/// What the id of an entry starts with; the tile's number follows, and after a point the tracks the entry is about.
const ENTRY: &str = "ask.";
/// What a notice of a refusal is headed.
const REFUSED: &str = "Not handed over";

/// The entries of `rest` in the selection's menu and after them one per agent of the session `commands` shows; none
/// without a selected range.
pub(crate) fn offered(commands: Commands, rest: SelectionActions) -> SelectionActions {
    Box::new(move |selection| {
        let mut entries = rest(selection);
        if selection.range().and_then(session_span).is_some() {
            let tracks = selection.tracks().unwrap_or_default();
            let agents = commands.agents_here().into_iter();
            entries.extend(agents.map(|(tile, name)| entry(id_of(tile, tracks), name, "the span")));
        }
        entries
    })
}

/// The entries of `rest` in a lane's menu and after them one per agent of the session `commands` shows.
pub(crate) fn offered_on_lane(commands: Commands, rest: LaneActions) -> LaneActions {
    Box::new(move |lane| {
        let mut entries = rest(lane);
        let agents = commands.agents_here().into_iter();
        entries.extend(agents.map(|(tile, name)| {
            LaneAction {
                off: lane
                    .project
                    .map(|_| "The lane is of a compared project: the agent's links lead into its own".to_owned()),
                ..entry(id_of(tile, &[]), name, "the lane")
            }
        }));
        entries
    })
}

/// The entry `id` of the agent `name`, which hands it `what`.
fn entry(id: String, name: String, what: &str) -> LaneAction {
    LaneAction {
        id,
        hover: format!("Put a link to {what} on {name}'s prompt; you add the question and press Enter"),
        label: name,
        menu: vec![ASK.to_owned()],
        ..LaneAction::default()
    }
}

/// The id of the entry of the agent in `tile` about `tracks`; about every track with none.
fn id_of(tile: TileId, tracks: &[TrackId]) -> String {
    let tracks: Vec<String> = tracks.iter().map(|track| format!("{:x}", track.0)).collect();
    format!("{ENTRY}{}.{}", tile.0, tracks.join(","))
}

/// The tile and the tracks of entry `id`, as [id_of] wrote them; `None` for another entry's id.
fn read_id(id: &str) -> Option<(TileId, Vec<TrackId>)> {
    let (tile, tracks) = id.strip_prefix(ENTRY)?.split_once('.')?;
    let tracks = tracks.split(',').filter(|track| !track.is_empty());
    let tracks = tracks.map(|track| u64::from_str_radix(track, 16).ok().map(TrackId)).collect::<Option<_>>()?;
    Some((TileId(tile.parse().ok()?), tracks))
}

/// Hands `range` to the agent of entry `id` of the selection's menu over `timeline`; `None` for another entry's id, else
/// the agent's tile, or the reason when it was not handed over.
pub(crate) fn chosen(commands: &Commands, (id, range): (&str, TickSpan), timeline: &Timeline) -> Option<Result<TileId, String>> {
    let (tile, tracks) = read_id(id)?;
    let Some(span) = session_span(range) else {
        return Some(Err("the selection is an instant".to_owned()));
    };
    let tracks = shown_of(timeline, |track| tracks.is_empty() || tracks.contains(&track));
    Some(hand(commands, tile, (&tracks, Some(span))))
}

/// Hands a lane to the agent of the entry `chosen` in its menu; `None` for another entry, else the agent's tile, or the
/// reason when it was not handed over.
pub(crate) fn chosen_on_lane(commands: &Commands, chosen: &LaneActionChosen) -> Option<Result<TileId, String>> {
    let (tile, _) = read_id(&chosen.id)?;
    Some(hand(commands, tile, (&[chosen.track.track], None)))
}

/// Gives the keyboard to the tile that was `asked`, where the person goes on typing, or tells in a notice why nothing
/// was handed over.
pub(crate) fn tell(ctx: &egui::Context, asked: Result<TileId, String>) {
    match asked {
        Ok(tile) => carry::give_keys(ctx, tile),
        Err(why) => sw_panels::notice::raise(ctx, REFUSED, why),
    }
}

/// Hands `tracks` over a span, or whole, to the agent in `tile`; that tile.
fn hand(commands: &Commands, tile: TileId, what: (&[TrackId], Option<TimeRange>)) -> Result<TileId, String> {
    let what = handed(commands, what)?;
    commands.hand_over(tile, what).map_err(|why| why.to_string())?;
    Ok(tile)
}

/// What to hand over of `tracks` over a span, or whole, by the names their lanes have; the reason for a lane without
/// data.
fn handed(commands: &Commands, (tracks, span): (&[TrackId], Option<TimeRange>)) -> Result<HandOver, String> {
    let captures = commands.captures();
    let what = commands.handed(tracks, |track| track_name(commands, captures.store(), track), span);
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
    let key = egui::Id::new(("sw-timeline-ask-drag", drawn.timeline.id()));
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
fn grabbed(ctx: &egui::Context, (drawn, at): (&Drawn, Pos2)) -> Option<(Vec<TrackId>, Option<TimeRange>)> {
    let timeline = &drawn.timeline;
    let is_at = |rect: Option<egui::Rect>| rect.is_some_and(|rect| rect.contains(at));
    if let Some(track) = own_lanes(timeline).find(|track| is_at(timeline.head_rect(*track))) {
        return Some((vec![track], None));
    }
    let selection = drawn.view.selection();
    let span = selection.range().and_then(session_span)?;
    let is_on_span = time_at(ctx, at).is_some_and(|time| span.contains(time))
        && own_lanes(timeline).any(|track| selection.covers(track) && is_at(timeline.lane_rect(track)));
    is_on_span.then(|| (shown_of(timeline, |track| selection.covers(track)), Some(span)))
}

/// Whether a drag of `track`'s head in `timeline` takes other lanes along: it is one of several selected.
fn moves_others(timeline: &Timeline, track: TrackId) -> bool {
    let is_it = |lane: &LaneId| matches!(lane, LaneId::Track(lane) if lane.project.is_none() && lane.track == track);
    timeline.selected_lanes().any(is_it) && timeline.selected_lanes().nth(1).is_some()
}

/// The tracks of [own_lanes] that `is_meant`, in the order their lanes are shown: the first are the ones a line names.
fn shown_of(timeline: &Timeline, is_meant: impl Fn(TrackId) -> bool) -> Vec<TrackId> {
    own_lanes(timeline).filter(|track| is_meant(*track)).collect()
}

/// The tracks with a lane in `timeline`, without those of a project compared with the session's: a link leads into the
/// session's own. In the order shown, the pinned ones first.
fn own_lanes(timeline: &Timeline) -> impl Iterator<Item = TrackId> + '_ {
    let groups = &timeline.lanes().groups;
    let pinned = groups.iter().flat_map(|group| &group.pinned);
    pinned.chain(groups.iter().flat_map(|group| &group.entries)).filter_map(|entry| match entry {
        Entry::Track { track, .. } if track.project.is_none() => Some(track.track),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::{entry, id_of, read_id};
    use sw_agent::TileId;
    use sw_api_types::TrackId;

    #[test]
    fn an_entry_names_its_agent_and_its_tracks() {
        let tracks = vec![TrackId(0xab), TrackId(u64::MAX)];
        let id = id_of(TileId(7), &tracks);
        assert_eq!(read_id(&id), Some((TileId(7), tracks)));
        assert_eq!(read_id(&id_of(TileId(7), &[])), Some((TileId(7), Vec::new())), "no track stands for all");
    }

    #[test]
    fn an_entry_of_another_menu_is_none_of_an_agent() {
        for id in ["span.5/rate", "ask.", "ask.x.5", "ask.7.zz", ""] {
            assert_eq!(read_id(id), None, "{id}");
        }
    }

    #[test]
    fn an_entry_says_who_is_asked_and_who_presses_enter() {
        let entry = entry("ask.7.".to_owned(), "Claude".to_owned(), "the lane");
        assert_eq!((entry.label.as_str(), entry.menu.as_slice()), ("Claude", ["Ask".to_owned()].as_slice()));
        assert!(entry.hover.contains("the lane") && entry.hover.contains("press Enter"), "{}", entry.hover);
    }
}

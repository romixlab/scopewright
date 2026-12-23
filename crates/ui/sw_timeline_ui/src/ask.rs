//! Ask an agent, in the selection's menu (AI-29): a line on the agent's prompt with a link to the span selected.

use crate::spans::session_span;
use eventfull_timeline::widget::{LaneAction, SelectionActions};
use sw_agent::TileId;
use sw_api_types::TargetOwned;
use sw_capture::TickSpan;
use sw_commands::{Commands, HandOver};

/// The submenu, with an entry per agent.
const ASK: &str = "Ask";
/// What the id of an entry starts with; the tile's number follows.
const ENTRY: &str = "ask.";

/// The entries of `rest` and after them one per agent of the session `commands` shows; none without a selected range.
pub(crate) fn offered(commands: Commands, rest: SelectionActions) -> SelectionActions {
    Box::new(move |selection| {
        let mut entries = rest(selection);
        if selection.range().and_then(session_span).is_some() {
            entries.extend(commands.agents_here().into_iter().map(entry));
        }
        entries
    })
}

/// The entry of the agent `name` in `tile`.
fn entry((tile, name): (TileId, String)) -> LaneAction {
    LaneAction {
        id: format!("{ENTRY}{}", tile.0),
        hover: format!("Put a link to the span on {name}'s prompt; you add the question and press Enter"),
        label: name,
        menu: vec![ASK.to_owned()],
        ..LaneAction::default()
    }
}

/// Hands `range` to the agent of entry `id`; `None` for another entry's id, the reason when it was not handed over.
pub(crate) fn chosen(commands: &Commands, id: &str, range: TickSpan) -> Option<Result<(), String>> {
    let tile = TileId(id.strip_prefix(ENTRY)?.parse().ok()?);
    let Some(span) = session_span(range) else {
        return Some(Err("Nothing asked: the selection is an instant".to_owned()));
    };
    // TODO(AI-29): the names of the lanes selected, the span in the axis' own unit, and how many items it holds.
    let (name, what) = ("span".to_owned(), "the selected span".to_owned());
    let what = HandOver { target: TargetOwned::Range(span), name, what };
    Some(commands.hand_over(tile, what).map_err(|why| format!("Nothing asked: {why}")))
}

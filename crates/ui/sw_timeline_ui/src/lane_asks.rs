//! The agents in a lane's menu (AI-29): an entry each, which puts a link to the lane on the agent's prompt.

use crate::ask::hand;
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions};
use sw_agent::TileId;
use sw_commands::Commands;

/// The submenu of a lane's menu, with an entry per agent.
const ASK: &str = "Ask";
/// What the id of such an entry starts with; the tile's number follows.
const ENTRY: &str = "ask.";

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
                ..entry(tile, name)
            }
        }));
        entries
    })
}

/// The entry of a lane's menu that hands the lane to the agent `name` in `tile`.
fn entry(tile: TileId, name: String) -> LaneAction {
    LaneAction {
        id: format!("{ENTRY}{}", tile.0),
        hover: format!("Put a link to the lane on {name}'s prompt; you add the question and press Enter"),
        label: name,
        menu: vec![ASK.to_owned()],
        ..LaneAction::default()
    }
}

/// The tile of entry `id`, as [entry] wrote it; `None` for another entry's id.
fn read_id(id: &str) -> Option<TileId> {
    id.strip_prefix(ENTRY)?.parse().ok().map(TileId)
}

/// Hands a lane to the agent of the entry `chosen` in its menu; `None` for another entry, else the agent's tile, or the
/// reason when it was not handed over.
pub(crate) fn chosen_on_lane(commands: &Commands, chosen: &LaneActionChosen) -> Option<Result<TileId, String>> {
    let tile = read_id(&chosen.id)?;
    Some(hand(commands, tile, (&[chosen.track.track], None)))
}

#[cfg(test)]
mod tests {
    use super::{entry, read_id};
    use sw_agent::TileId;

    #[test]
    fn an_entry_of_a_lane_names_its_agent_and_who_presses_enter() {
        let entry = entry(TileId(7), "Claude".to_owned());
        assert_eq!(read_id(&entry.id), Some(TileId(7)));
        assert_eq!((entry.label.as_str(), entry.menu.as_slice()), ("Claude", ["Ask".to_owned()].as_slice()));
        assert!(entry.hover.contains("the lane") && entry.hover.contains("press Enter"), "{}", entry.hover);
    }

    #[test]
    fn an_entry_of_another_menu_is_none_of_an_agent() {
        for id in ["span.5/rate", "ask.", "ask.x", "ask.7.zz", ""] {
            assert_eq!(read_id(id), None, "{id}");
        }
    }
}

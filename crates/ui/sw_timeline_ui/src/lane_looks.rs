//! The looks in a lane's menu (SCR-12): an entry per script of the project that shows items, and one for the plain fields.

use crate::analysis_calls::{Call, Done};
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions};
use sw_api::Caller;
use sw_api::sw_script_api::{ScriptId, ScriptInfoOwned};
use sw_api::sw_session_api::Looks as _;
use sw_api_types::TrackId;
use sw_commands::Commands;

/// The submenu of a lane's menu that holds them.
const LOOK: &str = "Look";
/// The id of the entry that shows the plain fields.
const PLAIN: &str = "look.plain";
/// The id of the entry that says how a project gets a look: never chosen.
const NONE: &str = "look.none";
/// What the id of a script's entry starts with; its number follows.
const SCRIPT: &str = "look.script.";

/// The entries of `rest` in a lane's menu and after them how its items may be shown, by the scripts of the project that
/// `commands` shows.
pub(crate) fn offered_on_lane(commands: Commands, rest: LaneActions) -> LaneActions {
    Box::new(move |lane| {
        let mut entries = rest(lane);
        let holds_items = sw_chart_tracks::holds_items(commands.captures().store(), lane.track);
        let off = if lane.project.is_some() {
            Some("The lane is of a compared project: it has the looks of its own window")
        } else if holds_items == Some(true) {
            None
        } else {
            Some("The lane holds samples: a look shows events")
        };
        let (scripts, chosen) = commands.looks_for(lane.track);
        entries.extend(offered(&scripts, chosen, off));
        entries
    })
}

/// The entries for `scripts`, of which `chosen` shows the lane; none can be chosen where `off` says why.
fn offered(scripts: &[ScriptInfoOwned], chosen: Option<ScriptId>, off: Option<&str>) -> Vec<LaneAction> {
    let off = off.map(str::to_owned);
    let plain = LaneAction {
        id: PLAIN.to_owned(),
        label: "Plain fields".to_owned(),
        hover: "Shows each item by its fields, without a script".to_owned(),
        off: off.clone(),
        menu: vec![LOOK.to_owned()],
        checked: Some(chosen.is_none()),
        ..LaneAction::default()
    };
    let mut entries = vec![plain];
    entries.extend(scripts.iter().map(|script| of_script(script, chosen, off.clone())));
    if scripts.is_empty() {
        entries.push(LaneAction {
            id: NONE.to_owned(),
            label: "A script".to_owned(),
            hover: "Shows each item as a script of the project says".to_owned(),
            off: off
                .or_else(|| Some("The project has no look: add a script of that kind in the Scripts panel, or ask an agent".to_owned())),
            menu: vec![LOOK.to_owned()],
            ..LaneAction::default()
        });
    }
    entries
}

/// The entry that has `script` show the lane.
fn of_script(script: &ScriptInfoOwned, chosen: Option<ScriptId>, off: Option<String>) -> LaneAction {
    let old = || {
        let why = "The script is from an older version: bring it in on the Data page";
        script.is_old.then(|| why.to_owned())
    };
    let hover = if script.waits {
        "Shows each item as this script says, after its first Run: the script came with someone else's project"
    } else {
        "Shows each item as this script says: label, colour, row, value and card. Chosen again, it runs again after a failure"
    };
    LaneAction {
        id: format!("{SCRIPT}{}", script.script.0),
        label: script.name.as_str().to_owned(),
        hover: hover.to_owned(),
        off: off.or_else(old),
        menu: vec![LOOK.to_owned()],
        checked: Some(chosen == Some(script.script)),
        ..LaneAction::default()
    }
}

/// What an entry of the submenu asks for: a script, or `None` for the plain fields.
type Asked = Option<ScriptId>;

/// What the entry `id` asks for; `None` for an entry of another submenu.
fn read_id(id: &str) -> Option<Asked> {
    if id == PLAIN {
        return Some(None);
    }
    id.strip_prefix(SCRIPT)?.parse().ok().map(|script| Some(ScriptId(script)))
}

/// The command of the entry `chosen`, said in words, as a call to send; `None` for an entry of another submenu.
pub(crate) fn command(api: Caller, chosen: &LaneActionChosen) -> Option<(String, Call)> {
    let asked = read_id(&chosen.id)?;
    let what = "Look".to_owned();
    Some((what.clone(), Box::pin(sent(api, chosen.track.track, asked, what))))
}

async fn sent(api: Caller, track: TrackId, asked: Asked, what: String) -> Done {
    let (cx, session) = (api.cx(), api.session());
    let result = match asked {
        Some(script) => session.looks().choose(&cx, track, script).await,
        None => session.looks().clear(&cx, track).await,
    };
    Done::Sent { what, result: result.map_err(|error| error.to_string()) }
}

#[cfg(test)]
mod tests {
    use super::{offered, read_id};
    use sw_api::sw_script_api::{ScriptId, ScriptInfoOwned, ScriptRevision, ScriptUse};
    use ww_api::prelude::MaxLen;

    fn script(number: u32, name: &str) -> ScriptInfoOwned {
        ScriptInfoOwned {
            script: ScriptId(number),
            name: MaxLen::new(name.to_owned()).expect("short"),
            used_as: ScriptUse::Look,
            revision: ScriptRevision(1),
            changed_by: None,
            waits: false,
            is_old: false,
        }
    }

    #[test]
    fn the_look_of_the_lane_is_ticked_and_each_entry_names_its_script() {
        let entries = offered(&[script(3, "gps"), script(5, "bus")], Some(ScriptId(5)), None);
        let told: Vec<_> = entries.iter().map(|entry| (entry.label.as_str(), entry.checked, read_id(&entry.id))).collect();
        let expected = [
            ("Plain fields", Some(false), Some(None)),
            ("gps", Some(false), Some(Some(ScriptId(3)))),
            ("bus", Some(true), Some(Some(ScriptId(5)))),
        ];
        assert_eq!(told, expected);
        assert!(entries.iter().all(|entry| entry.off.is_none() && entry.menu == ["Look"]), "{entries:?}");
        let plain = offered(&[script(3, "gps")], None, None);
        assert_eq!(plain[0].checked, Some(true), "no script is chosen");
    }

    #[test]
    fn an_entry_that_cannot_be_chosen_says_why() {
        let old = ScriptInfoOwned { is_old: true, ..script(3, "gps") };
        let entries = offered(&[old], None, None);
        assert!(entries[1].off.as_deref().is_some_and(|why| why.contains("older version")), "{entries:?}");
        let entries = offered(&[], None, None);
        assert!(entries[1].off.as_deref().is_some_and(|why| why.contains("no look")), "{entries:?}");
        assert_eq!(read_id(&entries[1].id), None, "it is no command");
        let entries = offered(&[script(3, "gps")], None, Some("samples"));
        assert!(entries.iter().all(|entry| entry.off.as_deref() == Some("samples")), "{entries:?}");
    }

    #[test]
    fn a_script_that_waits_can_be_chosen_and_says_so() {
        let waits = ScriptInfoOwned { waits: true, ..script(3, "gps") };
        let entries = offered(&[waits], None, None);
        assert_eq!(entries[1].off, None);
        assert!(entries[1].hover.contains("first Run"), "{}", entries[1].hover);
    }

    #[test]
    fn an_entry_of_another_submenu_is_no_look() {
        for id in ["ask.7", "look.", "look.script.", "look.script.x", ""] {
            assert_eq!(read_id(id), None, "{id}");
        }
    }
}

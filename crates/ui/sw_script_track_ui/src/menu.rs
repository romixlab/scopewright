//! The entries of a lane's menu that put a script on the timeline, and the menu of a script's flag.

use crate::flags;
use crate::track::{Ask, Shared, lock};
use egui::{Response, ScrollArea, Ui};
use eventfull_timeline::widget::{LaneAction, LaneActions};
use sw_api_types::EntryRef;
use sw_capture::Tick;
use sw_commands::Commands;
use sw_script_api::{EntryPasses, EntryRuns, EntryWays, EntryWhen, ScriptEntryChangeOwned, ScriptEntryInfoOwned, ScriptId};

/// The submenu that puts a script at the time under the pointer.
pub const PUT_MENU: &str = "Run a script here";
/// The entry of it that makes a script.
pub const NEW_SCRIPT: &str = "New script";
/// The highest the menu of several scripts grows, in points; past it the menu scrolls.
const MENU_PX: f32 = 320.0;
/// What the ids of the entries begin with.
const PUT: &str = "script.put:";
const NEW: &str = "script.new";
/// Why nothing is put without a place.
const NOWHERE: &str = "Click a lane to set the cursor: the script goes there";

/// What a person chose of [PUT_MENU].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Put {
    Script(ScriptId),
    New,
}

/// The entries of [PUT_MENU] for the time `at` in the session of `commands`; off with the reason where there is none.
pub(crate) fn offered(commands: &Commands, at: Option<Tick>) -> Vec<LaneAction> {
    let off = commands.no_scripts().or_else(|| at.is_none().then_some(NOWHERE)).map(str::to_owned);
    let when = at.map(when).unwrap_or_default();
    let entry = |id: String, label: String, hover: String| LaneAction {
        id,
        label,
        hover,
        off: off.clone(),
        menu: vec![PUT_MENU.to_owned()],
        ..LaneAction::default()
    };
    let programs = commands.programs_shown().into_iter().map(|info| {
        let does = format!("Starts it whenever play crosses {when}. Playing asks first and lists what it does");
        entry(format!("{PUT}{}", info.script.0), info.name.to_string(), does)
    });
    let new = format!("Makes an empty script, puts it at {when} and opens it");
    std::iter::once(entry(NEW.to_owned(), NEW_SCRIPT.to_owned(), new)).chain(programs).collect()
}

/// What `id` of a lane's menu chose of [PUT_MENU], if it is of it.
pub(crate) fn chosen(id: &str) -> Option<Put> {
    if id == NEW {
        return Some(Put::New);
    }
    id.strip_prefix(PUT)?.parse().ok().map(ScriptId).map(Put::Script)
}

/// `at` in session time, for a sentence.
pub(crate) fn when(at: Tick) -> String {
    format!("{:#}", ww_si::Nanos::new(at.0))
}

/// The entries `rest` of a lane's menu and those that put a script.
pub(crate) fn on_lanes(shared: Shared, rest: Option<LaneActions>) -> LaneActions {
    Box::new(move |lane| {
        let mut entries = rest.as_ref().map(|rest| rest(lane)).unwrap_or_default();
        entries.extend(lock(&shared).offered.iter().cloned());
        entries
    })
}

/// The menu of the flag `response` of `entries`; `no_scripts` says why this app runs none.
pub(crate) fn of_flag(response: &Response, entries: &[&ScriptEntryInfoOwned], no_scripts: Option<&'static str>) -> Option<Ask> {
    let mut asked = None;
    response.context_menu(|ui| {
        asked = match entries {
            [entry] => of_one(ui, entry, no_scripts),
            _ => {
                let several = ScrollArea::vertical().max_height(MENU_PX).show(ui, |ui| {
                    let mut asked = None;
                    for entry in entries {
                        ui.push_id(entry.entry, |ui| {
                            let one = ui.menu_button(flags::name(entry), |ui| of_one(ui, entry, no_scripts));
                            one.response.on_hover_text("Run it, change when it runs, or take it away");
                            asked = asked.take().or(one.inner.flatten());
                        });
                    }
                    asked
                });
                several.inner
            }
        };
        if asked.is_some() {
            ui.close();
            ui.ctx().request_repaint();
        }
    });
    asked
}

/// The entries for the script `entry`; the one chosen.
fn of_one(ui: &mut Ui, entry: &ScriptEntryInfoOwned, no_scripts: Option<&'static str>) -> Option<Ask> {
    let mut asked = None;
    let gone = entry.name.is_none().then_some("Its script is gone from the project");
    let run = ui.add_enabled(no_scripts.or(gone).is_none(), egui::Button::new("Run now"));
    let run = run.on_hover_text("Runs it wherever the playhead is");
    if run.on_disabled_hover_text(no_scripts.or(gone).unwrap_or_default()).clicked() {
        asked = Some(Ask::Run(entry.entry));
    }
    let (label, does) = if entry.is_on {
        ("Switch off", "Play goes past it. It stays on the timeline")
    } else {
        ("Switch on", "Play starts it again")
    };
    if ui.button(label).on_hover_text(does).clicked() {
        asked = Some(change(entry, ScriptEntryChangeOwned::Switch(!entry.is_on)));
    }
    let edit = ui.add_enabled(gone.is_none(), egui::Button::new("Edit script"));
    let edit = edit.on_hover_text("Opens its tile. All places of the timeline with this script run what it says then");
    if edit.on_disabled_hover_text(gone.unwrap_or_default()).clicked() {
        asked = Some(Ask::Open(entry.script));
    }
    if entry.when.runs == EntryRuns::InPlay {
        let when = ui.menu_button("When it runs", |ui| when_menu(ui, entry));
        when.response.on_hover_text("Which plays start it");
        asked = asked.or(when.inner.flatten());
    }
    ui.separator();
    if ui
        .button("Delete")
        .on_hover_text("Takes it off the timeline; Undo brings it back. The script stays")
        .clicked()
    {
        asked = Some(Ask::Remove(entry.entry));
    }
    asked
}

fn when_menu(ui: &mut Ui, entry: &ScriptEntryInfoOwned) -> Option<Ask> {
    let when = entry.when;
    let mut is_both = when.ways == EntryWays::Both;
    let both = ui.checkbox(&mut is_both, "Also backwards");
    if both
        .on_hover_text("Starts it too when play crosses it backwards. A script that drives a device runs forwards only")
        .changed()
    {
        let ways = if is_both { EntryWays::Both } else { EntryWays::Forwards };
        return Some(change(entry, ScriptEntryChangeOwned::When(EntryWhen { ways, ..when })));
    }
    let mut is_once = when.passes == EntryPasses::Once;
    let once = ui.checkbox(&mut is_once, "Once per play");
    if once.on_hover_text("Starts it at the first pass of a loop only").changed() {
        let passes = if is_once { EntryPasses::Once } else { EntryPasses::Each };
        return Some(change(entry, ScriptEntryChangeOwned::When(EntryWhen { passes, ..when })));
    }
    None
}

/// The change of `entry` to `to`, as it was read.
pub(crate) fn change(entry: &ScriptEntryInfoOwned, to: ScriptEntryChangeOwned) -> Ask {
    Ask::Change(entry.entry, entry.version, to)
}

/// The entry of `entries` with the id `of`.
pub(crate) fn find(entries: &[ScriptEntryInfoOwned], of: EntryRef) -> Option<&ScriptEntryInfoOwned> {
    entries.iter().find(|entry| entry.entry == of)
}

#[cfg(test)]
mod tests {
    use super::{Put, chosen};
    use sw_script_api::ScriptId;

    #[test]
    fn an_entry_of_the_menu_names_its_script() {
        assert_eq!(chosen("script.put:12"), Some(Put::Script(ScriptId(12))));
        assert_eq!(chosen("script.new"), Some(Put::New));
        assert_eq!(chosen("script.put:x"), None);
        assert_eq!(chosen("marker.place"), None);
    }
}

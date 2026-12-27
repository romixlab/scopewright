//! The entries of a lane's menu that put a script on the timeline, and the menu of a script's flag.

use crate::calls::{Call, SpanCall};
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

/// A submenu that puts a script somewhere.
pub(crate) struct Offer<'a> {
    pub(crate) menu: &'a str,
    /// What the id of a new script is, and what those of the others begin with.
    pub(crate) ids: (&'a str, &'a str),
    /// Why nothing of it can be chosen.
    pub(crate) off: Option<&'a str>,
    /// What each script does there.
    pub(crate) does: String,
    /// What a new one does there.
    pub(crate) new: String,
}

/// The entries of [PUT_MENU] for the time `at` in the session of `commands`; off with the reason where there is none.
pub(crate) fn offered(commands: &Commands, at: Option<Tick>) -> Vec<LaneAction> {
    let when = at.map(when).unwrap_or_default();
    let offer = Offer {
        menu: PUT_MENU,
        ids: (NEW, PUT),
        off: commands.no_scripts().or_else(|| at.is_none().then_some(NOWHERE)),
        does: format!("Starts it whenever play crosses {when}. Playing asks first and lists what it does"),
        new: format!("Makes an empty script, puts it at {when} and opens it"),
    };
    listed(commands, &offer)
}

/// The entries of `offer`: a new script, then those of the session of `commands`.
pub(crate) fn listed(commands: &Commands, offer: &Offer<'_>) -> Vec<LaneAction> {
    let entry = |id: String, label: String, hover: String| LaneAction {
        id,
        label,
        hover,
        off: offer.off.map(str::to_owned),
        menu: vec![offer.menu.to_owned()],
        ..LaneAction::default()
    };
    let (new, put) = offer.ids;
    let programs = commands
        .programs_shown()
        .into_iter()
        .map(|info| entry(format!("{put}{}", info.script.0), info.name.to_string(), offer.does.clone()));
    std::iter::once(entry(new.to_owned(), NEW_SCRIPT.to_owned(), offer.new.clone()))
        .chain(programs)
        .collect()
}

/// What `id` of a lane's menu chose of [PUT_MENU], if it is of it.
pub(crate) fn chosen(id: &str) -> Option<Put> {
    chosen_of(id, (NEW, PUT))
}

/// What `id` chose of the submenu with the ids `new` and those that begin with `put`, if it is of it.
pub(crate) fn chosen_of(id: &str, (new, put): (&str, &str)) -> Option<Put> {
    if id == new {
        return Some(Put::New);
    }
    id.strip_prefix(put)?.parse().ok().map(ScriptId).map(Put::Script)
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

/// Why the script of an entry cannot be run by hand; `None` where it can.
pub(crate) type NoRun<'a> = &'a dyn Fn(&ScriptEntryInfoOwned) -> Option<&'static str>;

/// The menu of the flag or bar `response` of `entries`.
pub(crate) fn of_flag(response: &Response, entries: &[&ScriptEntryInfoOwned], no_run: NoRun<'_>) -> Option<Ask> {
    let mut asked = None;
    response.context_menu(|ui| {
        asked = match entries {
            [entry] => of_one(ui, entry, no_run),
            _ => {
                let several = ScrollArea::vertical().max_height(MENU_PX).show(ui, |ui| {
                    let mut asked = None;
                    for entry in entries {
                        ui.push_id(entry.entry, |ui| {
                            let one = ui.menu_button(flags::name(entry), |ui| of_one(ui, entry, no_run));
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
fn of_one(ui: &mut Ui, entry: &ScriptEntryInfoOwned, no_run: NoRun<'_>) -> Option<Ask> {
    let mut asked = None;
    let gone = entry.name.is_none().then_some("Its script is gone from the project");
    let no_run = no_run(entry).or(gone);
    let is_check = entry.when.runs == EntryRuns::AsCheck;
    let (label, does, ask) = match flags::stretch(entry).filter(|_| is_check) {
        Some(span) => {
            let verify = Ask::Send(Call::Span(SpanCall::Verify(Some(span))));
            ("Check now", "Runs this check and the others that lie in its span. Nothing plays", verify)
        }
        None => ("Run now", "Runs it wherever the playhead is", Ask::Run(entry.entry)),
    };
    let run = ui.add_enabled(no_run.is_none(), egui::Button::new(label)).on_hover_text(does);
    if run.on_disabled_hover_text(no_run.unwrap_or_default()).clicked() {
        asked = Some(ask);
    }
    let (label, does) = match (entry.is_on, is_check) {
        (true, false) => ("Switch off", "Play goes past it. It stays on the timeline"),
        (false, false) => ("Switch on", "Play starts it again"),
        (true, true) => ("Switch off", "Check all leaves it out. It stays on the timeline"),
        (false, true) => ("Switch on", "Check all runs it again"),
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
    let (meets, passes) = if flags::stretch(entry).is_some() {
        ("enters it", "Starts it as play enters it first, not again at the next pass of a loop")
    } else {
        ("crosses it", "Starts it at the first pass of a loop only")
    };
    let mut is_both = when.ways == EntryWays::Both;
    let both = ui.checkbox(&mut is_both, "Also backwards");
    if both
        .on_hover_text(format!(
            "Starts it too when play {meets} backwards. A script that drives a device runs forwards only"
        ))
        .changed()
    {
        let ways = if is_both { EntryWays::Both } else { EntryWays::Forwards };
        return Some(change(entry, ScriptEntryChangeOwned::When(EntryWhen { ways, ..when })));
    }
    let mut is_once = when.passes == EntryPasses::Once;
    let once = ui.checkbox(&mut is_once, "Once per play");
    if once.on_hover_text(passes).changed() {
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

//! The entries of a lane's menu that put a script on the timeline, and the menu of a script's flag.

use crate::calls::{Call, SpanCall};
use crate::flags;
use crate::needs::Missing;
use crate::track::{Ask, Shared, lock};
use crate::when::{self, WHEN_MENU};
use egui::{Response, ScrollArea, Ui};
use eventfull_timeline::widget::{LaneAction, LaneActions};
use sw_api_types::EntryRef;
use sw_capture::Tick;
use sw_commands::Commands;
use sw_script_api::{EntryRuns, ScriptEntryChangeOwned, ScriptEntryInfoOwned, ScriptId};
use ve_theme::Tip;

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

/// The entries of [PUT_MENU] for the time `at` in the session of `commands`; off with the reason where there is none, and for a
/// script with what is `missing`.
pub(crate) fn offered(commands: &Commands, at: Option<Tick>, missing: &Missing) -> Vec<LaneAction> {
    let when = at.map(when).unwrap_or_default();
    let offer = Offer {
        menu: PUT_MENU,
        ids: (NEW, PUT),
        off: commands.no_scripts().or_else(|| at.is_none().then_some(NOWHERE)),
        does: format!("Starts it whenever play crosses {when}. Playing asks first and lists what it does"),
        new: format!("Makes an empty script, puts it at {when} and opens it"),
    };
    listed(commands, &offer, missing)
}

/// The entries of `offer`: a new script, then those of the session of `commands`, each off for what is `missing` of it.
pub(crate) fn listed(commands: &Commands, offer: &Offer<'_>, missing: &Missing) -> Vec<LaneAction> {
    let entry = |id: String, label: String, hover: String| LaneAction {
        id,
        label,
        hover,
        off: offer.off.map(str::to_owned),
        menu: vec![offer.menu.to_owned()],
        ..LaneAction::default()
    };
    let (new, put) = offer.ids;
    let programs = commands.programs_shown().into_iter().map(|info| {
        let mut put = entry(format!("{put}{}", info.script.0), info.name.to_string(), offer.does.clone());
        put.off = put.off.or_else(|| missing.get(&info.script).cloned());
        put
    });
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
    let gone = entry.name.is_none().then_some("Its script is gone from the project");
    let asked = run(ui, entry, no_run(entry).or(gone));
    let mut asked = asked.or(switch(ui, entry));
    let edit = ui.add_enabled(gone.is_none(), egui::Button::new("Edit script"));
    let does = "Opens its tile. All places of the timeline with this script run what it says then";
    if Tip::new("Edit script").text(does).off_because(gone).show(edit).clicked() {
        asked = Some(Ask::Open(entry.script));
    }
    let runs = ui.menu_button(WHEN_MENU, |ui| when::menu(ui, entry));
    let does = "Whether play starts it, a recording, or a check of its track";
    Tip::new(WHEN_MENU).text(does).show(runs.response);
    asked = asked.or(runs.inner.flatten());
    if entry.when.runs == EntryRuns::WhileRecording {
        let show = ui.button("Show what it does");
        let does = "Lists what the scripts of the timeline do. None starts with a recording before you agreed there";
        if Tip::new("Show what it does").text(does).show(show).clicked() {
            asked = Some(Ask::Show);
        }
    }
    ui.separator();
    let does = "Takes it off the timeline; Undo brings it back. The script stays";
    // spirit-level: allow(ui-destructive-unconfirmed) it is one change of the project, which Undo takes back, as its tip says
    if Tip::new("Delete").text(does).show(ui.button("Delete")).clicked() {
        asked = Some(Ask::Remove(entry.entry));
    }
    asked
}

/// The entry that runs `entry` now, off for the reason `no_run`.
fn run(ui: &mut Ui, entry: &ScriptEntryInfoOwned, no_run: Option<&'static str>) -> Option<Ask> {
    let is_check = entry.when.runs == EntryRuns::AsCheck;
    let (label, does, ask) = match flags::stretch(entry).filter(|_| is_check) {
        Some(span) => {
            let verify = Ask::Send(Call::Span(SpanCall::Verify(Some(span))));
            ("Check now", "Runs this check and the others that lie in its span. Nothing plays", verify)
        }
        None => ("Run now", "Runs it wherever the playhead is", Ask::Run(entry.entry)),
    };
    let run = ui.add_enabled(no_run.is_none(), egui::Button::new(label));
    let run = Tip::new(label).text(does).off_because(no_run).show(run);
    run.clicked().then_some(ask)
}

/// The entry that switches `entry` off or on.
fn switch(ui: &mut Ui, entry: &ScriptEntryInfoOwned) -> Option<Ask> {
    let (label, does) = match (entry.is_on, entry.when.runs) {
        (true, EntryRuns::AsCheck) => ("Switch off", "Check all leaves it out. It stays on the timeline"),
        (false, EntryRuns::AsCheck) => ("Switch on", "Check all runs it again"),
        (true, EntryRuns::WhileRecording) => ("Switch off", "A recording does not start it. It stays on the timeline"),
        (false, EntryRuns::WhileRecording) => ("Switch on", "The next recording starts it again"),
        (true, _) => ("Switch off", "Play goes past it. It stays on the timeline"),
        (false, _) => ("Switch on", "Play starts it again"),
    };
    let button = Tip::new(label).text(does).show(ui.button(label));
    let to = ScriptEntryChangeOwned::Switch(!entry.is_on);
    button.clicked().then(|| change(entry, to))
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

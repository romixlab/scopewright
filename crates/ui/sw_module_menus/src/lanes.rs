//! The entries of modules in the menu of a lane and in that of a selection.

use crate::words::{about, label, title};
use eventfull_timeline::widget::{LaneAction, LaneActions, SelectionActions};
use eventfull_view::Selection;
use std::collections::BTreeSet;
use sw_api::sw_api_types::{TimeRange, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_capture::{Captures, TrackId};
use sw_commands::Commands;
use sw_data_api::{ModuleClickedOwned, ModuleEntryPlaceOwned, NewModuleCallOwned, StepRefOwned};
use sw_module_entries::{Entry, Runs};
use ww_api::prelude::MaxLen;
use ww_tape::TrackDefOwned;

/// What begins the id of an entry that exports a lane; the id of the format follows.
const EXPORT: &str = "export.with/";
/// What begins the id of an entry that exports a lane over the span selected; its track and the id of the format follow.
const SPAN_EXPORT: &str = "export.span/";

/// What begins the id of an entry that calls its module about a lane; the module and the entry follow.
const CALL: &str = "module.call/";
/// What begins the id of an entry that calls its module about the span selected; its track, the module and the entry follow.
const SPAN_CALL: &str = "module.call.span/";

/// Why a lane of a compared project does not go out as data.
const COMPARED: &str = "The lane is of a compared project: open that project to export it";
/// Why no module is called about a lane of a compared project.
const COMPARED_CALL: &str = "The lane is of a compared project: open that project to use it there";
/// Why a decoder is off where the app has no entry of its own for it.
const NOT_TAKEN: &str = "It does not take this lane";
/// Why a decoder is off over a span of a lane.
const NOT_TAKEN_OVER: &str = "It does not take this lane: the entry in the menu of the lane says why";
/// Why nothing runs on items picked one by one.
const NO_SPAN: &str = "It takes a span of time: drag along a lane to select one";

/// How the lane of a track is called.
pub type LaneNames = fn(&Captures, TrackId) -> String;

/// The format that the entry `id` of a lane's menu exports in; `None` for another entry.
#[must_use]
pub fn lane_export(id: &str) -> Option<&str> {
    id.strip_prefix(EXPORT)
}

/// The track and the entry of its lane's menu that the entry `id` of a selection's menu stands for, where it exports; `None` for
/// another entry.
#[must_use]
pub fn span_export(id: &str) -> Option<(TrackId, String)> {
    let (track, format) = id.strip_prefix(SPAN_EXPORT)?.split_once('/')?;
    Some((TrackId(track.parse().ok()?), format!("{EXPORT}{format}")))
}

/// The call that the entry `id` of the menu of the lane of `track` stands for, over the session of `commands`; `None` for another
/// entry, and an error with why where the lane holds nothing to call it for.
#[must_use]
pub fn lane_call(commands: &Commands, (id, track): (&str, TrackId)) -> Option<Result<NewModuleCallOwned, String>> {
    let entry = reference(id.strip_prefix(CALL)?)?;
    let track = input(commands, track);
    Some(track.map(|track| NewModuleCallOwned { entry, on: ModuleClickedOwned::Lane { track } }))
}

/// The same of the entry `id` of the menu of a selection over `range`.
#[must_use]
pub fn span_call(commands: &Commands, (id, range): (&str, TimeRange)) -> Option<Result<NewModuleCallOwned, String>> {
    let (track, entry) = id.strip_prefix(SPAN_CALL)?.split_once('/')?;
    let entry = reference(entry)?;
    let track = input(commands, TrackId(track.parse().ok()?));
    Some(track.map(|track| NewModuleCallOwned { entry, on: ModuleClickedOwned::Selection { track, range } }))
}

/// The module and the entry that `text` names.
fn reference(text: &str) -> Option<StepRefOwned> {
    let (module, id) = text.split_once('/')?;
    Some(StepRefOwned {
        module: MaxLen::new(module.to_owned()).ok()?,
        id: MaxLen::new(id.to_owned()).ok()?,
    })
}

/// `track` in the first run that shows it, as [def_of] takes it.
fn input(commands: &Commands, track: TrackId) -> Result<TrackRef, String> {
    let input = sw_jobs::programmed::input_of(commands.captures().store(), track);
    input.ok_or_else(|| "the lane holds no recording yet".to_owned())
}

/// The entries of `rest` in a lane's menu and after them those of the modules in use that fit its track.
#[must_use]
pub fn offered_on_lane(commands: Commands, rest: LaneActions) -> LaneActions {
    Box::new(move |lane| {
        let mut actions = rest(lane);
        let all = commands.module_entries();
        if all.is_empty() {
            return actions;
        }
        let captures = commands.captures();
        let Some(def) = def_of(captures.store(), lane.track) else {
            return actions;
        };
        let own = |entry: &Entry| {
            let place = entry.on_lane(&def)?;
            Some(match entry.runs() {
                Some(Runs::Pipeline(named)) => {
                    let id = sw_jobs::programmed::entry_id_of(named.module.as_str(), named.id.as_str());
                    as_the_apps(entry, place, (id, &actions, NOT_TAKEN))
                }
                Some(Runs::Export(format)) => LaneAction {
                    id: format!("{EXPORT}{format}"),
                    off: off(place).or_else(|| lane.project.is_some().then(|| COMPARED.to_owned())),
                    ..plain(entry, place)
                },
                Some(Runs::Call(named)) => LaneAction {
                    id: format!("{CALL}{}/{}", named.module.as_str(), named.id.as_str()),
                    off: off(place).or_else(|| lane.project.is_some().then(|| COMPARED_CALL.to_owned())),
                    ..plain(entry, place)
                },
                _ => plain(entry, place),
            })
        };
        let own: Vec<LaneAction> = all.iter().filter_map(own).collect();
        actions.extend(own);
        actions
    })
}

/// The entries of `rest` in a selection's menu and after them those of the modules in use that fit a track of it. Those of
/// one of several tracks stand in a submenu that `names` calls after its lane.
#[must_use]
pub fn offered_on_selection(commands: Commands, rest: SelectionActions, names: LaneNames) -> SelectionActions {
    Box::new(move |selection| {
        let mut actions = rest(selection);
        let all = commands.module_entries();
        if all.is_empty() {
            return actions;
        }
        let captures = commands.captures();
        let tracks = tracks_of(captures.store(), selection);
        let is_one = tracks.len() == 1;
        let mut own = Vec::new();
        for track in tracks {
            let Some(def) = def_of(captures.store(), track) else { continue };
            for entry in &all {
                let Some(place) = entry.on_selection(&def) else { continue };
                let action = over_span(entry, place, (track, selection), &actions);
                let lane = (!is_one).then(|| names(&captures, track));
                own.push(LaneAction { menu: action.menu.into_iter().chain(lane).collect(), ..action });
            }
        }
        actions.extend(own);
        actions
    })
}

/// `entry` on the lane of `track` over what is selected, among `actions` that the app has there.
fn over_span(
    entry: &Entry,
    place: &ModuleEntryPlaceOwned,
    (track, selection): (TrackId, &Selection),
    actions: &[LaneAction],
) -> LaneAction {
    let no_span = selection.range().is_none().then(|| NO_SPAN.to_owned());
    let action = match entry.runs() {
        Some(Runs::Pipeline(named)) => {
            let id = sw_jobs::programmed::entry_id_of(named.module.as_str(), named.id.as_str());
            let why = if no_span.is_some() { NO_SPAN } else { NOT_TAKEN_OVER };
            return as_the_apps(entry, place, (sw_jobs::offers::span_id(track, &id), actions, why));
        }
        Some(Runs::Export(format)) => LaneAction {
            id: format!("{SPAN_EXPORT}{}/{format}", track.0),
            ..plain(entry, place)
        },
        Some(Runs::Call(named)) => LaneAction {
            id: format!("{SPAN_CALL}{}/{}/{}", track.0, named.module.as_str(), named.id.as_str()),
            ..plain(entry, place)
        },
        _ => plain(entry, place),
    };
    LaneAction { off: action.off.or(no_span), ..action }
}

/// `entry` that starts what the app's own entry `id` among `actions` starts: the same id, on and off with it. Without one it is
/// off for the reason `missing`.
fn as_the_apps(entry: &Entry, place: &ModuleEntryPlaceOwned, (id, actions, missing): (String, &[LaneAction], &str)) -> LaneAction {
    let own = plain(entry, place);
    let Some(app) = actions.iter().find(|action| action.id == id) else {
        return LaneAction { id, off: own.off.or_else(|| Some(missing.to_owned())), ..own };
    };
    LaneAction {
        id,
        hover: format!("{}\n{}", own.hover, app.hover),
        off: own.off.or_else(|| app.off.clone()),
        ..own
    }
}

/// `entry` as a line under the name of its module. Its id is one that no command has.
fn plain(entry: &Entry, place: &ModuleEntryPlaceOwned) -> LaneAction {
    LaneAction {
        id: format!("module/{}/{}", entry.told.entry.module.as_str(), entry.told.entry.id.as_str()),
        label: label(entry),
        hover: about(entry),
        off: off(place),
        menu: vec![title(entry)],
        ..LaneAction::default()
    }
}

fn off(place: &ModuleEntryPlaceOwned) -> Option<String> {
    place.off.as_ref().map(|off| off.as_str().to_owned())
}

/// The tracks of `selection`: those of its range, all where it names none, else those of the items picked.
fn tracks_of(store: &Store, selection: &Selection) -> Vec<TrackId> {
    if selection.range().is_none() {
        let tracks: BTreeSet<TrackId> = selection.items().iter().map(|item| item.track).collect();
        return tracks.into_iter().collect();
    }
    selection.tracks().map_or_else(|| store.all_layers().into_keys().collect(), <[TrackId]>::to_vec)
}

/// The definition of `track` in the first run that shows it, which is the one a program would start on.
fn def_of(store: &Store, track: TrackId) -> Option<TrackDefOwned> {
    let input = sw_jobs::programmed::input_of(store, track)?;
    store.described(input.run).ok()?.track_by_id(track).cloned()
}

#[cfg(test)]
mod tests {
    use super::{lane_export, reference, span_export};
    use sw_capture::TrackId;

    #[test]
    fn a_call_names_its_module_and_its_entry() {
        let entry = reference("org.example.bench/erase").expect("both");
        assert_eq!((entry.module.as_str(), entry.id.as_str()), ("org.example.bench", "erase"));
        assert!(reference("org.example.bench").is_none());
    }

    #[test]
    fn an_export_over_a_span_names_its_track_and_the_entry_of_its_lane() {
        let track = TrackId("7".parse().expect("a number"));
        let id = format!("export.span/{}/org.example.bench/log", track.0);
        let (found, entry) = span_export(&id).expect("an export");
        assert_eq!((found, lane_export(&entry)), (track, Some("org.example.bench/log")));
        assert!(span_export("span/7/analyse.program.a/b").is_none() && lane_export("export").is_none());
        assert!(span_export("export.span/seven/a/b").is_none());
    }
}

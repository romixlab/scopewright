//! The scopes of a file of a simulation, for the person to pick which of them are taken in (FILE-38).

use super::super::controls::{Field, cell, row_height};
use super::readers::Readers;
use super::words::{counted, sentence};
use egui::{Checkbox, Label, Role, ScrollArea, Ui, WidgetInfo};
use eventfull_reader_api::{FoundOwned, FoundTrackOwned};
use std::collections::BTreeSet;
use sw_items::wave::{WAVE_PATH_MAX, WAVE_SCOPES_MAX, WAVE_SCOPES_PATH, WaveScopeOwned, WaveScopesOwned};
use ve_theme::props::{hint, notice};
use ve_theme::{Tip, Tokens, Tone};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_si::Count;
use ww_si::units::Item;
use ww_tape::TrackKindOwned;

/// How many scopes are in view at once.
const SCOPES_IN_VIEW: usize = 9;
/// Widths of the cells of a scope, in points.
const NAME_WIDTH: f32 = 420.0;
const SIGNALS_WIDTH: f32 = 110.0;
/// How far a scope stands to the right of the one around it, in points.
const DEPTH_WIDTH: f32 = 12.0;
/// The deepest scope that stands further to the right than the one around it.
const DEPTH_SHOWN_MAX: u8 = 12;

/// The scopes of a file, as its reader lists them.
pub(super) struct Waves {
    listed: WaveScopesOwned,
    /// The signals that are taken in as the file was looked at.
    taken: Count<Item, u64>,
    /// What the names of the scopes shown have in them.
    find: String,
}

/// The scopes in what was `found`; `None` for a file of another kind. What the person looked for `before` stays.
pub(super) fn of(found: &FoundOwned, before: Option<&Waves>) -> Option<Waves> {
    let [recording] = found.recordings.as_slice() else {
        return None;
    };
    let about = recording.about.as_ref().filter(|about| about.ty.path == WAVE_SCOPES_PATH)?;
    Some(Waves {
        listed: WaveScopesOwned::from_ww_bytes_owned(&about.value).ok()?,
        taken: Count::new(recording.tracks.iter().map(lanes).sum()),
        find: before.map_or_else(String::new, |before| before.find.clone()),
    })
}

/// How many lanes `track` becomes: one for each signal of a bank.
fn lanes(track: &FoundTrackOwned) -> u64 {
    match &track.def.kind {
        TrackKindOwned::Levels(bank) => bank.signals.len() as u64,
        _ => 1,
    }
}

/// The scope of `picks` that the one at `path` lies in.
fn around<'p>(picks: &'p BTreeSet<String>, path: &str) -> Option<&'p String> {
    let is_inside = |pick: &&String| path.strip_prefix(pick.as_str()).is_some_and(|rest| rest.starts_with('.'));
    picks.iter().find(is_inside)
}

/// Picks the scope at `path`, or no longer. Those inside it come with it, so they need no pick of their own.
fn toggle(picks: &mut BTreeSet<String>, path: &str) {
    if !picks.remove(path) {
        picks.insert(path.to_owned());
        let only = BTreeSet::from([path.to_owned()]);
        picks.retain(|pick| around(&only, pick).is_none());
    }
}

/// Draws the scopes of `waves` with those that the reader chosen of `readers` is to take in. Whether the person picked others.
pub(super) fn show(ui: &mut Ui, waves: &mut Waves, readers: &mut Readers) -> bool {
    let picks = readers.scopes();
    head(ui, waves);
    let mut picked = all_ui(ui, &picks).then(BTreeSet::new);
    let find = Field {
        id: ("sw_import_ui.scopes", 0),
        label: "Find a scope".to_owned(),
        hint: "cpu",
        about: "Shows the scopes with this in their names",
        width: NAME_WIDTH,
        bytes_max: WAVE_PATH_MAX,
        off: None,
    };
    if let Some(typed) = find.show(ui, &waves.find) {
        waves.find = typed;
    }
    picked = list(ui, waves, &picks).or(picked);
    if waves.listed.is_folded {
        hint(
            ui,
            "The list has the outer scopes alone, as the file has too many. Each comes with those inside it.",
        );
    }
    let Some(picked) = picked else {
        return false;
    };
    readers.pick_scopes(&picked);
    true
}

/// How many signals there are, and how many of them are taken in.
fn head(ui: &mut Ui, waves: &Waves) {
    let signals = waves.listed.signals.get();
    let heading = ui.strong(format!("The file has {}", counted(signals, "signal")));
    Tip::new("Signals")
        .text("Wires, registers and variables of a simulation, or the inputs of a logic analyzer. A second name of a signal counts too")
        .show(heading);
    let lanes = counted(waves.taken.get(), "lane");
    hint(ui, format!("They become {lanes} on the timeline as the scopes are picked, from now on."));
    if waves.taken.get() >= u64::from(waves.listed.signals_max.get()) && signals > waves.taken.get() {
        let most = waves.listed.signals_max.get();
        notice(ui, Tone::Warn, format!("At most {most} signals are taken in at once. Pick the scopes you need."));
    }
}

/// Whether the person takes every scope.
fn all_ui(ui: &mut Ui, picks: &BTreeSet<String>) -> bool {
    let mut is_all = picks.is_empty();
    let off = is_all.then_some("Every scope is taken in. Pick one below to take that alone");
    let check = ui.add_enabled(off.is_none(), Checkbox::new(&mut is_all, "All scopes"));
    let is_clicked = check.changed() && is_all;
    Tip::new("All scopes").text("Takes in the whole file").off_because(off).show(check);
    is_clicked
}

/// The scopes in rows. The picks where the person changed them.
fn list(ui: &mut Ui, waves: &Waves, picks: &BTreeSet<String>) -> Option<BTreeSet<String>> {
    let find = waves.find.trim().to_lowercase();
    let is_found = |scope: &&WaveScopeOwned| find.is_empty() || scope.path.as_str().to_lowercase().contains(&find);
    let shown: Vec<&WaveScopeOwned> = waves.listed.scopes.iter().filter(is_found).collect();
    if shown.is_empty() {
        let why = if find.is_empty() {
            "The signals lie in no scope."
        } else {
            "No scope has this in its name."
        };
        hint(ui, why);
        return None;
    }
    let height = row_height(ui);
    let gap = Tokens::of_ui(ui).space.xs;
    let mut clicked = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = gap;
        let area = ScrollArea::vertical()
            .id_salt("sw_import_ui.scope_list")
            .max_height((height + gap) * SCOPES_IN_VIEW as f32);
        area.show_rows(ui, height, shown.len(), |ui, seen| {
            for scope in shown.get(seen).unwrap_or_default() {
                ui.horizontal(|ui| {
                    if row(ui, scope, picks) {
                        clicked = Some(scope.path.to_string());
                    }
                });
            }
        });
    });
    let mut picks = picks.clone();
    toggle(&mut picks, &clicked?);
    Some(picks)
}

/// One scope: whether it is taken in, its path and its signals. Whether it was clicked.
fn row(ui: &mut Ui, scope: &WaveScopeOwned, picks: &BTreeSet<String>) -> bool {
    let around = around(picks, scope.path.as_str());
    let is_picked = picks.contains(scope.path.as_str());
    let off = match around {
        Some(around) => Some(format!("It comes with {}, which is picked", sw_panels::shown_name(around))),
        None if !is_picked && picks.len() >= WAVE_SCOPES_MAX => Some("No more scopes can be picked".to_owned()),
        None => None,
    };
    let name = sw_panels::shown_name(scope.path.as_str());
    let label = format!("Take in {name}");
    let is_clicked = cell(ui, NAME_WIDTH, |ui| {
        ui.add_space(f32::from(scope.depth.get().min(DEPTH_SHOWN_MAX)) * DEPTH_WIDTH);
        let mut is_on = is_picked || around.is_some();
        let check = ui.add_enabled(off.is_none(), Checkbox::new(&mut is_on, name.as_str()));
        check.widget_info(|| WidgetInfo::selected(Role::CheckBox, check.enabled(), is_on, &label));
        let is_clicked = check.changed();
        Tip::new(sentence(scope.path.as_str()))
            .text("Takes in its signals and those of the scopes inside it, and no others that are not picked")
            .off_because(off.as_deref())
            .show(check);
        is_clicked
    });
    cell(ui, SIGNALS_WIDTH, |ui| {
        let signals = counted(scope.signals.get(), "signal");
        let label = ui.add(Label::new(signals.as_str()).truncate());
        Tip::new(signals).text("In it and in the scopes inside it").show(label);
    });
    is_clicked
}

#[cfg(test)]
mod tests {
    use super::{around, toggle};
    use std::collections::BTreeSet;

    #[test]
    fn a_scope_takes_the_place_of_those_inside_it() {
        let mut picks = BTreeSet::new();
        for path in ["top.cpu.alu", "top.cpu.pc", "top.cpus"] {
            toggle(&mut picks, path);
        }
        toggle(&mut picks, "top.cpu");
        assert_eq!(picks, BTreeSet::from(["top.cpu".to_owned(), "top.cpus".to_owned()]));
        assert_eq!(around(&picks, "top.cpu.alu").map(String::as_str), Some("top.cpu"));
        assert_eq!(around(&picks, "top.cpu"), None, "it lies not in itself");
        toggle(&mut picks, "top.cpu");
        assert_eq!(picks, BTreeSet::from(["top.cpus".to_owned()]));
    }
}

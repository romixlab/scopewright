//! When the script of an entry runs: the choice in its menu, and the words of its card.

use crate::flags;
use crate::left::{Ask, change};
use egui::{Checkbox, RadioButton, Ui};
use sw_script_api::{EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, ScriptEntryChangeOwned, ScriptEntryInfoOwned};
use ve_theme::Tip;

/// The submenu of an entry that says when its script runs.
pub const WHEN_MENU: &str = "When it runs";
/// The choice for a script that a recording starts.
pub const WHILE_RECORDING: &str = "While recording";
/// The choice for a script that an item of a recording starts.
pub(crate) const ON_ITEM: &str = "When an item matches";
/// The choice for a script that play starts.
const IN_PLAY: &str = "In play";
/// The choice for a script that checks a track.
const AS_CHECK: &str = "As a check";

/// Why an entry that sits on no track is no check.
const NEEDS_TRACK: &str = "a check sits on the stretch of a track. Drag over one lane, then right click: Check this";
/// Why an entry on a track is nothing but a check.
const ONLY_CHECK: &str = "it sits on a track, and only a check does. Put the script at a time or over a span instead";
/// Why the ways and the passes of play do not count.
const NOT_IN_PLAY: &str = "play does not start it. Choose \"In play\" first";

/// What each choice is called, and what it does.
const CHOICES: [(EntryRuns, &str, &str); 4] = [
    (EntryRuns::InPlay, IN_PLAY, "Play starts it as it meets its place"),
    (
        EntryRuns::WhileRecording,
        WHILE_RECORDING,
        "Each recording starts it, wherever it stands on the timeline, and stops it at its end",
    ),
    (
        EntryRuns::OnItem,
        ON_ITEM,
        "Opens a form for the track and the condition. While you record, each item that matches starts it",
    ),
    (EntryRuns::AsCheck, AS_CHECK, "Check all runs it over its stretch, without playing"),
];

/// Why the script of `entry` cannot run as `runs` says, where it sits now.
fn off(entry: &ScriptEntryInfoOwned, runs: EntryRuns) -> Option<&'static str> {
    let is_on_track = match entry.place {
        Some(EntryPlace::OnTrack { .. }) => true,
        // the track of a check may be gone
        None => entry.when.runs == EntryRuns::AsCheck,
        _ => false,
    };
    match (is_on_track, runs == EntryRuns::AsCheck) {
        (true, false) => Some(ONLY_CHECK),
        (false, true) => Some(NEEDS_TRACK),
        _ => None,
    }
}

/// When the script of an entry with `when` runs, for its card.
pub(crate) fn said(when: EntryWhen) -> String {
    let runs = match when.runs {
        EntryRuns::InPlay => "runs in play",
        EntryRuns::WhileRecording => return "runs while recording".to_owned(),
        EntryRuns::AsCheck => return "runs as a check".to_owned(),
        EntryRuns::OnItem => return "runs when an item of a recording matches".to_owned(),
        EntryRuns::Unknown(_) => return "runs at a time this version does not know".to_owned(),
    };
    let ways = if when.ways == EntryWays::Both { ", also backwards" } else { "" };
    let passes = if when.passes == EntryPasses::Once { ", once per play" } else { "" };
    format!("{runs}{ways}{passes}")
}

/// The contents of [WHEN_MENU] for `entry`; the change chosen.
pub(crate) fn menu(ui: &mut Ui, entry: &ScriptEntryInfoOwned) -> Option<Ask> {
    let when = entry.when;
    let to = |when| change(entry, ScriptEntryChangeOwned::When(when));
    let mut asked = None;
    for (runs, label, does) in CHOICES {
        let off = off(entry, runs);
        let choice = ui.add_enabled(off.is_none(), RadioButton::new(when.runs == runs, label));
        let choice = Tip::new(label).text(does).off_because(off).show(choice);
        if choice.clicked() && runs == EntryRuns::OnItem {
            // chosen already or not: its form says what it waits for
            asked = Some(Ask::Wait(entry.entry));
        } else if choice.clicked() && when.runs != runs {
            asked = Some(to(EntryWhen { runs, ..when }));
        }
    }
    ui.separator();
    asked.or(in_play(ui, entry).map(to))
}

/// The choices that count in play only; what `entry` runs at after a click on one.
fn in_play(ui: &mut Ui, entry: &ScriptEntryInfoOwned) -> Option<EntryWhen> {
    let when = entry.when;
    let off = (when.runs != EntryRuns::InPlay).then_some(NOT_IN_PLAY);
    let (meets, passes) = if flags::stretch(entry).is_some() {
        ("enters it", "Starts it as play enters it first, not again at the next pass of a loop")
    } else {
        ("crosses it", "Starts it at the first pass of a loop only")
    };
    let mut choice = |(label, does): (&str, String), mut is_so: bool| {
        let response = ui.add_enabled(off.is_none(), Checkbox::new(&mut is_so, label));
        let is_changed = Tip::new(label).text(does).off_because(off).show(response).changed();
        is_changed.then_some(is_so)
    };
    let backwards = format!("Starts it too when play {meets} backwards. A script that drives a device runs forwards only");
    let both = choice(("Also backwards", backwards), when.ways == EntryWays::Both);
    let once = choice(("Once per play", passes.to_owned()), when.passes == EntryPasses::Once);
    let ways = both.map(|is_both| EntryWhen {
        ways: if is_both { EntryWays::Both } else { EntryWays::Forwards },
        ..when
    });
    ways.or_else(|| {
        once.map(|is_once| EntryWhen {
            passes: if is_once { EntryPasses::Once } else { EntryPasses::Each },
            ..when
        })
    })
}

#[cfg(test)]
mod tests {
    use super::{NEEDS_TRACK, ONLY_CHECK, off, said};
    use crate::flags::tests::{at, entry, over};
    use sw_api_types::{RunId, TimeRange, TrackId, TrackRef};
    use sw_script_api::{EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen};

    const ALL: [EntryRuns; 4] = [EntryRuns::InPlay, EntryRuns::WhileRecording, EntryRuns::OnItem, EntryRuns::AsCheck];

    #[test]
    fn only_an_entry_on_a_track_is_a_check() {
        let track = TrackRef { run: RunId { record: [1; 16], nonce: 0 }, track: TrackId(1) };
        let range = TimeRange { start: at(0), end: at(10) };
        let on_track = entry(EntryPlace::OnTrack { track, range });
        assert_eq!(ALL.map(|runs| off(&on_track, runs)), [Some(ONLY_CHECK), Some(ONLY_CHECK), Some(ONLY_CHECK), None]);
        for free in [entry(EntryPlace::Moment(at(0))), over(0, 10)] {
            assert_eq!(ALL.map(|runs| off(&free, runs)), [None, None, None, Some(NEEDS_TRACK)]);
        }
    }

    #[test]
    fn a_check_whose_track_is_gone_stays_a_check() {
        let mut gone = over(0, 10);
        gone.place = None;
        assert_eq!(off(&gone, EntryRuns::AsCheck), Some(NEEDS_TRACK));
        gone.when.runs = EntryRuns::AsCheck;
        assert_eq!(ALL.map(|runs| off(&gone, runs)), [Some(ONLY_CHECK), Some(ONLY_CHECK), Some(ONLY_CHECK), None]);
    }

    #[test]
    fn the_card_says_when_it_runs() {
        let when = EntryWhen {
            runs: EntryRuns::InPlay,
            ways: EntryWays::Both,
            passes: EntryPasses::Once,
        };
        assert_eq!(said(when), "runs in play, also backwards, once per play");
        assert_eq!(said(EntryWhen { runs: EntryRuns::WhileRecording, ..when }), "runs while recording");
    }
}

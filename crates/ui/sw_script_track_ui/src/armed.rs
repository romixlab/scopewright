//! How an entry stands whose script a recording starts, in words for its flag and its card.

use crate::flags::{Look, Told};
use sw_script_api::{EntriesSwitch, EntryRuns, EntrySkipped, ScriptEntryInfoOwned, ScriptEntryStateOwned};
use ww_si::Count;
use ww_si::units::Item;

/// What the flag says while the person has not agreed.
pub(crate) const WAITS_FOR_YES: &str = "waits for your yes";

/// Whether a recording starts the script of `entry`, or started it.
fn is_armed(entry: &ScriptEntryInfoOwned) -> bool {
    entry.when.runs == EntryRuns::WhileRecording || matches!(entry.state, ScriptEntryStateOwned::Armed { .. })
}

/// Whether the script of `entry` waits for the person to agree, as `told` says.
pub(crate) fn waits_for_yes(entry: &ScriptEntryInfoOwned, told: Told<'_>) -> bool {
    use ScriptEntryStateOwned::{Idle, Ran, Skipped, Stopped};
    let is_at_rest = matches!(entry.state, Idle | Ran(_) | Stopped(_) | Skipped(EntrySkipped::Changed));
    let is_asked = match told.switch {
        EntriesSwitch::On => told.is_agreed == Some(false),
        EntriesSwitch::Foreign => true,
        _ => false,
    };
    is_armed(entry) && entry.is_on && is_at_rest && is_asked
}

/// Whether the person switched `entry` off, or all of them.
const fn is_off(entry: &ScriptEntryInfoOwned, told: Told<'_>) -> bool {
    !entry.is_on || matches!(told.switch, EntriesSwitch::Off | EntriesSwitch::Circling { .. })
}

/// The state of `entry` in words; `None` for one that no recording starts.
pub(crate) fn word(entry: &ScriptEntryInfoOwned, told: Told<'_>) -> Option<(String, Look)> {
    if !is_armed(entry) {
        return None;
    }
    let (word, look) = match &entry.state {
        ScriptEntryStateOwned::Failed { .. } => ("failed", Look::Fails),
        ScriptEntryStateOwned::Refused { .. } => ("failed to start", Look::Fails),
        ScriptEntryStateOwned::Armed { fired, .. } => return Some((format!("waiting, fired {}", times(*fired)), Look::Live)),
        ScriptEntryStateOwned::Running(_) => ("runs", Look::Runs),
        ScriptEntryStateOwned::Ending(_) => ("ending", Look::Runs),
        ScriptEntryStateOwned::Waiting => ("waits for a free place", Look::Warns),
        _ => at_rest(entry, told),
    };
    Some((word.to_owned(), look))
}

/// The words for `entry` while its script does not run, and did not fail.
fn at_rest(entry: &ScriptEntryInfoOwned, told: Told<'_>) -> (&'static str, Look) {
    if is_off(entry, told) {
        return ("off", Look::Quiet);
    }
    if waits_for_yes(entry, told) {
        return (WAITS_FOR_YES, Look::Warns);
    }
    match (&entry.state, told.records) {
        (ScriptEntryStateOwned::Ran(_), true) => ("ran", Look::Went),
        (ScriptEntryStateOwned::Stopped(_), true) => ("stopped", Look::Went),
        (ScriptEntryStateOwned::Idle | ScriptEntryStateOwned::Skipped(EntrySkipped::Changed), true) => {
            ("waits for the next recording", Look::Quiet)
        }
        // what the last recording left out for another reason stays so with the next one
        (ScriptEntryStateOwned::Skipped(why), _) if *why != EntrySkipped::Changed => ("skipped", Look::Warns),
        (ScriptEntryStateOwned::Unknown(_), _) => ("in a state this version does not know", Look::Quiet),
        _ => ("waits for a recording", Look::Quiet),
    }
}

/// Why `entry` stands as it does, a sentence for its card; `None` for one that no recording starts, and where the state of any
/// entry says it.
pub(crate) fn why(entry: &ScriptEntryInfoOwned, told: Told<'_>) -> Option<String> {
    if !is_armed(entry) {
        return None;
    }
    if waits_for_yes(entry, told) {
        return Some("You did not agree yet to what the scripts of this timeline do. A click lists it".to_owned());
    }
    match &entry.state {
        ScriptEntryStateOwned::Armed { left_out, behind, .. } => {
            let mut why = "It waits for what it looks for, and ends with the recording".to_owned();
            if left_out.get() > 0 {
                why += &format!(". Held back {}: it may not act more often in a minute", times(*left_out));
            }
            if behind.get() > 0 {
                why += &format!(". What it read last is {behind:#} old");
            }
            Some(why)
        }
        ScriptEntryStateOwned::Idle
        | ScriptEntryStateOwned::Ran(_)
        | ScriptEntryStateOwned::Stopped(_)
        | ScriptEntryStateOwned::Skipped(EntrySkipped::Changed)
            if !is_off(entry, told) =>
        {
            Some("The next recording starts it, and ends it".to_owned())
        }
        _ => None,
    }
}

fn times(count: Count<Item, u32>) -> String {
    match count.get() {
        1 => "1 time".to_owned(),
        count => format!("{count} times"),
    }
}

#[cfg(test)]
mod tests {
    use super::{waits_for_yes, why, word};
    use crate::flags::tests::{at, entry};
    use crate::flags::{Look, Told};
    use sw_script_api::{
        EntriesSwitch, EntryPlace, EntryRuns, EntrySkipped, ScriptEntryInfoOwned, ScriptEntryStateOwned, ScriptErrorOwned, ScriptRunId,
    };
    use ww_api::prelude::MaxLen;
    use ww_si::{Count, Millis};

    const AGREED: Told<'static> = Told {
        switch: EntriesSwitch::On,
        checks: None,
        is_agreed: Some(true),
        records: false,
    };

    fn armed(state: ScriptEntryStateOwned) -> ScriptEntryInfoOwned {
        let mut entry = entry(EntryPlace::Moment(at(0)));
        entry.when.runs = EntryRuns::WhileRecording;
        entry.state = state;
        entry
    }

    fn fired(fired: u32, left_out: u32, behind: u32) -> ScriptEntryStateOwned {
        ScriptEntryStateOwned::Armed {
            fired: Count::new(fired),
            left_out: Count::new(left_out),
            behind: Millis::new(behind),
        }
    }

    fn says(state: ScriptEntryStateOwned, told: Told<'_>) -> (String, Look) {
        word(&armed(state), told).expect("a recording starts it")
    }

    #[test]
    fn a_flag_says_what_its_script_waits_for() {
        let run = ScriptRunId(1);
        let said = |state| says(state, AGREED);
        let quiet = |word: &str| (word.to_owned(), Look::Quiet);
        assert_eq!(said(ScriptEntryStateOwned::Idle), quiet("waits for a recording"));
        assert_eq!(said(ScriptEntryStateOwned::Stopped(run)), quiet("waits for a recording"), "the last one is over");
        assert_eq!(said(fired(3, 0, 0)), ("waiting, fired 3 times".to_owned(), Look::Live));
        assert_eq!(said(fired(1, 0, 0)).0, "waiting, fired 1 time");
        assert_eq!(said(ScriptEntryStateOwned::Running(run)), ("runs".to_owned(), Look::Runs));
        let records = Told { records: true, ..AGREED };
        assert_eq!(says(ScriptEntryStateOwned::Idle, records), quiet("waits for the next recording"));
        assert_eq!(says(ScriptEntryStateOwned::Ran(run), records), ("ran".to_owned(), Look::Went));
    }

    #[test]
    fn only_trouble_is_red() {
        let error = ScriptErrorOwned {
            at: None,
            message: MaxLen::new("no such track".to_owned()).expect("short"),
        };
        let failed = ScriptEntryStateOwned::Failed { run: ScriptRunId(1), error };
        assert_eq!(says(failed, AGREED), ("failed".to_owned(), Look::Fails));
        let states = [ScriptEntryStateOwned::Idle, ScriptEntryStateOwned::Waiting, fired(0, 9, 900)];
        for state in states {
            assert_ne!(says(state.clone(), AGREED).1, Look::Fails, "{state:?}");
        }
    }

    #[test]
    fn what_nobody_agreed_to_waits_for_a_yes() {
        let unseen = Told { is_agreed: Some(false), ..AGREED };
        let foreign = Told { switch: EntriesSwitch::Foreign, ..AGREED };
        let skipped = || ScriptEntryStateOwned::Skipped(EntrySkipped::Changed);
        for (state, told) in [
            (ScriptEntryStateOwned::Idle, unseen),
            (skipped(), unseen),
            (ScriptEntryStateOwned::Idle, foreign),
        ] {
            assert_eq!(says(state, told), ("waits for your yes".to_owned(), Look::Warns));
        }
        assert_eq!(says(skipped(), AGREED).0, "waits for a recording", "agreed since");
        assert!(!waits_for_yes(&armed(fired(0, 0, 0)), unseen), "it runs already");
        let off = Told { switch: EntriesSwitch::Off, ..unseen };
        assert_eq!(says(ScriptEntryStateOwned::Idle, off).0, "off");
    }

    #[test]
    fn the_card_tells_what_was_held_back_and_how_far_it_lies_behind() {
        let why = why(&armed(fired(10, 2, 1_500)), AGREED).expect("it says");
        assert!(why.contains("Held back 2 times"), "{why}");
        assert!(why.contains(&format!("{:#}", Millis::<u32>::new(1_500))), "{why}");
    }

    #[test]
    fn an_entry_in_play_says_nothing_of_a_recording() {
        let entry = entry(EntryPlace::Moment(at(0)));
        assert_eq!(word(&entry, AGREED), None);
        assert_eq!(why(&entry, AGREED), None);
    }
}

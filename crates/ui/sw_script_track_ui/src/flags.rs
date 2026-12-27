//! What a flag of the lane says of its script, and which flags share a place.

use egui::Color32;
use eventfull_timeline::theme::Theme;
use sw_api_types::SessionTime;
use sw_script_api::{EntriesSwitch, EntryPlace, ScriptEntryInfoOwned, ScriptEntryStateOwned};
use ve_theme::icons::ph;
use ww_si::Millis;

/// The least lateness the lane tells: less a person does not see.
const LATE_TOLD: Millis<u32> = Millis::new(50);

/// How a script stands, as its flag looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    Quiet,
    Runs,
    Went,
    Warns,
    Fails,
}

impl Look {
    pub(crate) fn colour(self, theme: &Theme) -> Color32 {
        let c = &theme.colors;
        match self {
            Self::Quiet => c.ink3,
            Self::Runs => c.accent,
            Self::Went => c.ink2,
            Self::Warns => c.warn,
            Self::Fails => c.error,
        }
    }

    pub(crate) const fn icon(self) -> &'static str {
        match self {
            Self::Quiet => ph::CODE,
            Self::Runs => ph::PLAY,
            Self::Went => ph::CHECK,
            Self::Warns => ph::WARNING,
            Self::Fails => ph::WARNING_OCTAGON,
        }
    }
}

/// The state of `entry` in a word or two, while `switch` says whether play starts any.
pub(crate) fn word(entry: &ScriptEntryInfoOwned, switch: EntriesSwitch) -> (String, Look) {
    let plain = |word: &str, look| (word.to_owned(), look);
    let is_off = !entry.is_on || switch != EntriesSwitch::On;
    match &entry.state {
        ScriptEntryStateOwned::Running(_) => plain("running", Look::Runs),
        ScriptEntryStateOwned::Waiting => plain("waiting", Look::Warns),
        ScriptEntryStateOwned::Failed { .. } => plain("failed", Look::Fails),
        ScriptEntryStateOwned::Refused { .. } => plain("did not start", Look::Fails),
        _ if is_off => plain("off", Look::Quiet),
        ScriptEntryStateOwned::Ran(_) => ran(entry),
        ScriptEntryStateOwned::Idle => plain("not started", Look::Quiet),
        state => ended(state),
    }
}

/// The state of an entry whose script did not run to its end.
fn ended(state: &ScriptEntryStateOwned) -> (String, Look) {
    let plain = |word: &str, look| (word.to_owned(), look);
    match state {
        ScriptEntryStateOwned::Stopped(_) => plain("stopped", Look::Went),
        ScriptEntryStateOwned::Skipped(_) => plain("skipped", Look::Warns),
        _ => plain("in a state this version does not know", Look::Quiet),
    }
}

/// That `entry` ran, and how late where a person may care.
fn ran(entry: &ScriptEntryInfoOwned) -> (String, Look) {
    match entry.late.filter(|late| *late >= LATE_TOLD) {
        Some(late) => (format!("ran {late:#} late"), Look::Warns),
        None => ("ran".to_owned(), Look::Went),
    }
}

/// Why `entry` stands as it does, a sentence for its card; `None` where the word says it all.
pub(crate) fn why(entry: &ScriptEntryInfoOwned) -> Option<String> {
    match &entry.state {
        ScriptEntryStateOwned::Failed { error, .. } => Some(match error.at {
            Some(at) => format!("Line {}: {}", at.line, error.message.as_str()),
            None => error.message.to_string(),
        }),
        ScriptEntryStateOwned::Refused { why } => Some(why.to_string()),
        ScriptEntryStateOwned::Skipped(why) => Some(why.to_string()),
        ScriptEntryStateOwned::Waiting => Some("As many scripts run as may at once: it starts when one ends".to_owned()),
        _ => None,
    }
}

/// The name of the script of `entry`, or that it is gone.
pub(crate) fn name(entry: &ScriptEntryInfoOwned) -> &str {
    entry.name.as_ref().map_or("a script that is gone", |name| name.as_str())
}

/// Where `entry` starts; `None` off the timeline.
pub(crate) fn start(entry: &ScriptEntryInfoOwned) -> Option<SessionTime> {
    match entry.place? {
        EntryPlace::Moment(at) => Some(at),
        EntryPlace::Stretch(range) | EntryPlace::OnTrack { range, .. } => Some(range.start),
        EntryPlace::Unknown(_) => None,
    }
}

/// A place of the lane for one flag or for several too close to part.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spot {
    /// Points along the lane where it starts.
    pub(crate) at: f32,
    /// How much room it has.
    pub(crate) room: f32,
    /// The entries, by their place in the list.
    pub(crate) group: Vec<usize>,
}

/// The spots of `places`, each an entry and how far along it is, in order, on a lane `len` points long: none has less room
/// than `least`, and an entry without room joins the one before.
pub(crate) fn spots(places: &[(usize, f32)], (len, least): (f32, f32)) -> Vec<Spot> {
    let mut out: Vec<Spot> = Vec::new();
    for &(n, at) in places {
        match out.last_mut() {
            Some(last) if at - last.at < least => last.group.push(n),
            last => {
                if let Some(last) = last {
                    last.room = at - last.at;
                }
                out.push(Spot { at, room: (len - at).max(least), group: vec![n] });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Spot, spots};

    #[test]
    fn flags_too_close_share_a_place_and_the_others_part() {
        let made = spots(&[(0, 0.0), (1, 30.0), (2, 100.0), (3, 990.0)], (1_000.0, 80.0));
        let spot = |at, room, group: &[usize]| Spot { at, room, group: group.to_vec() };
        assert_eq!(made, [spot(0.0, 100.0, &[0, 1]), spot(100.0, 890.0, &[2]), spot(990.0, 80.0, &[3])]);
        assert!(spots(&[], (1_000.0, 80.0)).is_empty());
    }
}

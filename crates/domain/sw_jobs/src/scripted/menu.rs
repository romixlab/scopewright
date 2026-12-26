//! What a lane's menu offers of the project's analysis scripts: Analyse, an entry per script, and on a lane a script made
//! its own entries.

use crate::analysis::runs_over;
use crate::offer::{ANALYSE, Offer, remove};
use sw_api_types::TrackId;
use sw_capture::eventfull_store::Store;
use sw_producers::series::Series;
use sw_script_api::{ScriptId, ScriptInfoOwned};

/// The id of a script lane's Compute entry.
pub const COMPUTE: &str = "script.compute";
/// The id of a script lane's Remove entry.
pub const REMOVE: &str = "script.remove";
/// What begins the id of the Analyse entry of a script; its number follows.
const SCRIPT_PREFIX: &str = "analyse.script.";

/// The script an Analyse entry's `id` names; `None` for another entry's id.
pub fn chosen(id: &str) -> Option<ScriptId> {
    id.strip_prefix(SCRIPT_PREFIX)?.parse().ok().map(ScriptId)
}

/// Why no script runs in this app, one `in_browser` or not; `None`: they do.
const fn unrun(in_browser: bool) -> Option<&'static str> {
    if in_browser {
        Some("Scripts run only in the desktop app: a browser page has no processes for them.")
    } else {
        None
    }
}

/// Why a script does not read `track` of `store`; `None`: it does.
fn off(store: &Store, track: TrackId) -> Option<&'static str> {
    let mut runs = runs_over(store, track).into_iter();
    let Some(series) = runs.find_map(|run| Series::of_numbers(store, (run, track))) else {
        return Some("An analysis script reads a series of numbers: open this menu on a lane that draws samples as a line.");
    };
    if series.channels.get() != 1 {
        return Some("An analysis script reads one channel: split this lane's channels first, under Operators.");
    }
    (!series.is_real()).then_some("An analysis script reads real numbers, and this lane's samples are complex.")
}

/// The Analyse entry of each of `scripts` on the lane of `track`, off with the reason where a script does not read it;
/// none for a track `store` does not show, and none for a script of an older version.
pub(crate) fn analyse_entries(store: &Store, track: TrackId, scripts: &[ScriptInfoOwned]) -> Vec<Offer> {
    let mut scripts = scripts.iter().filter(|script| !script.is_old).peekable();
    if scripts.peek().is_none() || runs_over(store, track).is_empty() {
        return Vec::new();
    }
    let off = unrun(cfg!(target_arch = "wasm32")).or_else(|| off(store, track));
    scripts.map(|script| entry(script, off)).collect()
}

/// The Analyse entry of `script`, off for the reason `off` gives.
fn entry(script: &ScriptInfoOwned, off: Option<&str>) -> Offer {
    let waits = if script.waits {
        " It came with the project and waits for a first Run: its lane stays empty until you read it and press Run in its editor."
    } else {
        ""
    };
    Offer {
        id: format!("{SCRIPT_PREFIX}{}", script.script.0),
        label: script.name.as_str().to_owned(),
        hover: format!(
            "Runs this project's script over the lane; the tracks it makes show below as new lanes. It runs again when the \
             lane grows or the script changes.{waits}"
        ),
        off: off.map(str::to_owned),
        menu: vec![ANALYSE.to_owned()],
        checked: None,
    }
}

/// A script lane's own entry beside Compute: Remove.
pub(crate) fn settings_entries() -> Vec<Offer> {
    const HOVER: &str = "Takes every track the script made here off the timeline and out of the project. The script and \
                         the lane it reads stay as they are.";
    vec![remove(REMOVE, ("Remove tracks", HOVER))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_script_api::{ScriptRevision, ScriptUse};
    use ww_api::prelude::MaxLen;

    fn script(waits: bool) -> ScriptInfoOwned {
        ScriptInfoOwned {
            script: ScriptId(7),
            name: MaxLen::new("Rise time".to_owned()).expect("short"),
            used_as: ScriptUse::Analysis,
            revision: ScriptRevision(1),
            changed_by: None,
            waits,
            is_old: false,
        }
    }

    #[test]
    fn an_entry_has_the_scripts_name_and_its_id_names_the_script() {
        let entry = entry(&script(false), None);
        assert_eq!(entry.label, "Rise time", "as the project names it");
        assert_eq!(chosen(&entry.id), Some(ScriptId(7)), "what a click starts");
        assert_eq!(chosen("analyse.table"), None, "another entry");
    }

    #[test]
    fn an_entry_says_that_its_script_waits() {
        assert!(entry(&script(true), None).hover.contains("waits for a first Run"), "before the click");
        assert!(!entry(&script(false), None).hover.contains("waits"), "only then");
    }

    #[test]
    fn a_browser_page_says_that_scripts_run_in_the_desktop_app() {
        let off = entry(&script(false), unrun(true)).off.expect("off");
        assert!(off.contains("only in the desktop app"), "{off}");
        assert_eq!(unrun(false), None, "the desktop app runs them");
    }

    #[test]
    fn a_lane_of_another_kind_keeps_the_entry_with_the_reason() {
        assert_eq!(entry(&script(false), Some("why")).off.as_deref(), Some("why"), "off, not gone");
    }
}

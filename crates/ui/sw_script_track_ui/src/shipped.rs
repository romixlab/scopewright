//! What a check asks and what is done for an item that matches, and the scripts for both that come with the app: each makes a
//! script of the project.

use sw_api::Caller;
use sw_script_api::{ScriptId, ScriptInfoOwned, ScriptUse, Scripts as _};

/// What a check asks of its stretch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CheckKind {
    /// It stays between two limits.
    Limits,
    /// It reaches a level within a time.
    Rise,
    /// Its spread stays below a value.
    Quiet,
    /// It has so many edges.
    Count,
    /// What an analysis script of the project asks.
    Script(ScriptId),
}

/// A check that comes with the app.
pub(crate) struct Shipped {
    pub(crate) kind: CheckKind,
    /// How an id names it.
    pub(crate) id: &'static str,
    /// Its entry, and the script it makes.
    pub(crate) name: &'static str,
    pub(crate) does: &'static str,
    text: &'static str,
}

pub(crate) const SHIPPED: [Shipped; 4] = [
    Shipped {
        kind: CheckKind::Limits,
        id: "limits",
        name: "Stays between two limits",
        does: "Fails where the signal is under the low limit or over the high one",
        text: include_str!("../../../domain/sw_script/examples/check_limits.rhai"),
    },
    Shipped {
        kind: CheckKind::Rise,
        id: "rise",
        name: "Reaches a level within a time",
        does: "Fails when the signal is not at the level soon enough after the start of the span",
        text: include_str!("../../../domain/sw_script/examples/check_rise.rhai"),
    },
    Shipped {
        kind: CheckKind::Quiet,
        id: "quiet",
        name: "Its spread stays below a value",
        does: "Fails when the highest and the lowest value of the span are too far apart",
        text: include_str!("../../../domain/sw_script/examples/check_quiet.rhai"),
    },
    Shipped {
        kind: CheckKind::Count,
        id: "count",
        name: "Has so many edges",
        does: "Fails when the signal crosses the level more often or less often than asked",
        text: include_str!("../../../domain/sw_script/examples/check_count.rhai"),
    },
];

/// What is done when an item matches (SCR-15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// It gets a mark.
    Mark,
    /// A notice tells the person.
    Tell,
    /// The recording stops.
    Stop,
    /// This program of the project runs.
    Script(ScriptId),
}

/// What comes with the app to be done for an item, with the script of each.
pub(crate) const ACTS: [(Act, Shown); 3] = [
    (
        Act::Mark,
        Shown {
            name: "Mark the item",
            does: "Puts a mark on the timeline at its time, named after the condition",
            text: include_str!("../../../domain/sw_script/examples/entry_item_mark.rhai"),
        },
    ),
    (
        Act::Tell,
        Shown {
            name: "Tell me",
            does: "Shows a short notice with the condition and the time of the item",
            text: include_str!("../../../domain/sw_script/examples/entry_item_tell.rhai"),
        },
    ),
    (
        Act::Stop,
        Shown {
            name: "Stop the recording",
            does: "Ends the recording of every source. What came up to the stop is kept",
            text: include_str!("../../../domain/sw_script/examples/entry_item_stop.rhai"),
        },
    ),
];

/// What the form says of an act, and the script it makes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shown {
    /// Its entry, and the name of its script.
    pub(crate) name: &'static str,
    pub(crate) does: &'static str,
    text: &'static str,
}

/// The script that does `act`, made in the project where it is not there yet.
///
/// # Errors
///
/// Why there is none, for the person.
pub(crate) async fn acting(api: &Caller, act: Act) -> Result<ScriptId, String> {
    if let Act::Script(script) = act {
        return Ok(script);
    }
    let Some((_, Shown { name, text, .. })) = ACTS.iter().find(|(of, _)| *of == act) else {
        return Err("this version has no script for this".to_owned());
    };
    kept_or_made(api, (name, ScriptUse::Program), text).await
}

/// The script of a check of `kind`, made in the project where it is not there yet.
///
/// # Errors
///
/// Why there is none, for the person.
pub(crate) async fn script_of(api: &Caller, kind: CheckKind) -> Result<ScriptId, String> {
    let shipped = match kind {
        CheckKind::Script(script) => return Ok(script),
        _ => SHIPPED.iter().find(|check| check.kind == kind),
    };
    let Some(Shipped { name, text, .. }) = shipped else {
        return Err("this version has no script for this check".to_owned());
    };
    kept_or_made(api, (name, ScriptUse::Analysis), text).await
}

/// The script of the project called `name` and used so that still has this `text`, made where there is none.
async fn kept_or_made(api: &Caller, (name, used_as): (&str, ScriptUse), text: &str) -> Result<ScriptId, String> {
    let cx = api.cx();
    let all = api.scripts().list(&cx).await.map_err(|error| error.to_string())?;
    for info in all.iter().filter(|script| is_of(script, (name, used_as))) {
        let kept = api.scripts().get(&cx, info.script).await.map_err(|error| error.to_string())?;
        // one that was changed since does something else
        if kept.text.as_str() == text {
            return Ok(info.script);
        }
    }
    sw_script_ui::create_as(api, (name, used_as), text).await
}

/// Whether `script` may be the one that was made as `name`, used so.
fn is_of(script: &ScriptInfoOwned, (name, used_as): (&str, ScriptUse)) -> bool {
    // one that came with a foreign project waits for its first Run: a check made here does not
    script.used_as == used_as && !script.is_old && !script.waits && script.name.as_str().starts_with(name)
}

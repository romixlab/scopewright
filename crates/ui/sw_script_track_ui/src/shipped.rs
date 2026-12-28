//! What a check asks, and the checks that come with the app: each makes a script of the project.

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
    let cx = api.cx();
    let all = api.scripts().list(&cx).await.map_err(|error| error.to_string())?;
    for info in all.iter().filter(|script| is_of(script, name)) {
        let kept = api.scripts().get(&cx, info.script).await.map_err(|error| error.to_string())?;
        // one that was changed since is another check
        if kept.text.as_str() == *text {
            return Ok(info.script);
        }
    }
    sw_script_ui::create_as(api, (name, ScriptUse::Analysis), text).await
}

/// Whether `script` may be the one made for the check called `name`.
fn is_of(script: &ScriptInfoOwned, name: &str) -> bool {
    // one that came with a foreign project waits for its first Run: a check made here does not
    script.used_as == ScriptUse::Analysis && !script.is_old && !script.waits && script.name.as_str().starts_with(name)
}

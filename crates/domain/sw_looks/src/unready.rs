//! Why a script shows no items now.

use std::sync::Arc;
use sw_script::Language;
use sw_script_api::{ScriptTextOwned, ScriptUse};

/// The script was removed, or its name stands for another thing now.
const GONE: &str = "the script is gone: choose another look in the lane's menu";
/// The script is a program, an analysis or a decoder.
const OTHER: &str = "the script shows no items: it is no look";
const OLD: &str = "the script is from an older version: bring it in on the Data page";
const WAITS: &str = "the script waits for a first Run";
const NO_LANGUAGE: &str = "this app runs no scripts";

/// The text of `script`, and the language it runs in.
///
/// # Errors
///
/// Why it may not run now, as the lane says it.
pub(crate) fn ready(
    script: Option<ScriptTextOwned>,
    language: Option<&Arc<dyn Language>>,
) -> Result<(String, &Arc<dyn Language>), &'static str> {
    let ScriptTextOwned { info, text } = script.ok_or(GONE)?;
    if info.used_as != ScriptUse::Look {
        return Err(OTHER);
    }
    if info.is_old {
        return Err(OLD);
    }
    if info.waits {
        return Err(WAITS);
    }
    Ok((text.into_inner(), language.ok_or(NO_LANGUAGE)?))
}

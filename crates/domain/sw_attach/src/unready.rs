//! A decoder written as a script (DEC-6), compiled, or why it decodes nothing.

use core::fmt;
use std::sync::Arc;
use sw_decode::{DecoderKind, Halt, as_script};
use sw_script::{FaultKind, Go, Language, Limits};
use sw_script_api::{ScriptTextOwned, ScriptUse};

/// Why the text of a script decodes nothing now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unready {
    /// There is no such script, or it is no decoder.
    Gone,
    /// Nobody ran it yet since it came or changed.
    Waits,
    /// It is of an older version, and nobody brought it in yet.
    Old,
    /// The app has no language for scripts.
    NoLanguage,
    /// The text does not compile.
    Faulty(String),
    /// What compiles it stopped, died or passed a limit: the same text may compile the next time.
    Failed(String),
}

impl fmt::Display for Unready {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone => f.write_str("there is no such decoder script"),
            Self::Waits => f.write_str("the script waits for a first Run"),
            Self::Old => f.write_str("the script is from an older version: bring it in on the Data page"),
            Self::NoLanguage => f.write_str("this app has no language for scripts"),
            Self::Faulty(why) | Self::Failed(why) => f.write_str(why),
        }
    }
}

/// The decoder that `text` is in `language`, which runs until `halt` is asked. Compiles: not for a thread that serves calls.
///
/// # Errors
///
/// Why the text decodes nothing now.
pub fn of_text(language: Option<Arc<dyn Language>>, text: &ScriptTextOwned, halt: &Halt) -> Result<DecoderKind, Unready> {
    let info = &text.info;
    if info.used_as != ScriptUse::Decoder {
        return Err(Unready::Gone);
    }
    if info.is_old {
        return Err(Unready::Old);
    }
    if info.waits {
        return Err(Unready::Waits);
    }
    let language = language.ok_or(Unready::NoLanguage)?;
    let halt = halt.clone();
    let go = Arc::new(move || if halt.is_any() { Go::End } else { Go::On });
    let kind = language.decoder(&info.name, &text.text, &Limits::default(), go);
    let kind = kind.map_err(|fault| match fault.kind {
        FaultKind::Script => Unready::Faulty(fault.to_string()),
        FaultKind::Stopped | FaultKind::Limit | FaultKind::Died => Unready::Failed(fault.to_string()),
    })?;
    Ok(as_script(kind, info.script.0, &info.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_script_waits_for_is_said() {
        assert_eq!(Unready::Waits.to_string(), "the script waits for a first Run");
        assert_eq!(Unready::Faulty("line 3: no".to_owned()).to_string(), "line 3: no");
    }
}

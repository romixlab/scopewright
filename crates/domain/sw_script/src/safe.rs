//! The values a script declares as safe (SCR-9): read from its text, checked before its first call, and set by the app
//! for each property the run wrote, however the run ends.
//!
//! The app sets them. For the case that the app or the PC dies it hands them to a device that can guard its outputs
//! itself (SCR-10); on any other device nothing sets them then.

use crate::api::fits;
use crate::check::{as_written, no_such};
use crate::help::is_writable;
use crate::help::shape::written;
use crate::host::Op;
use crate::language::{Checked, Noted};
use crate::table::{ANY_INDEX, CommandKind, Table, pattern_of};
use crate::value::Value;
use sw_script_api::{SAFE_MAX, SAFE_VALUE_MAX, SafeValueOwned, Severity, TextPlace};
use ww_api::prelude::MaxLen;

/// A property and the value a script declares as safe for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Safe {
    /// Where the script declares it.
    pub at: TextPlace,
    /// The property. A language gives the path as the script writes it; [check] makes it a whole one.
    pub path: String,
    /// The value.
    pub value: Value,
}

/// Checks each value `checked` declares against `table`: the property is there, can be written and takes the value. What
/// fits stays, with its whole path; the rest is an error with its line.
pub fn check(checked: &mut Checked, table: &Table) {
    let error = |at, message| Noted { severity: Severity::Error, at: Some(at), message };
    let mut declared = core::mem::take(&mut checked.safe);
    if let Some(over) = declared.get(SAFE_MAX) {
        checked.findings.push(error(over.at, format!("`safe` takes at most {SAFE_MAX} properties")));
        declared.truncate(SAFE_MAX);
    }
    for Safe { at, path, value } in declared {
        match whole(&path, &value, table) {
            Ok(path) if checked.safe.iter().any(|known| known.path == path) => {
                let path = as_written(&path, table);
                checked.findings.push(error(at, format!("`{path}` stands twice in `safe`: give it one value")));
            }
            Ok(path) => checked.safe.push(Safe { at, path, value }),
            Err(message) => checked.findings.push(error(at, message)),
        }
    }
}

/// The whole path of the property `path`, which takes `value`; what is wrong, in words.
fn whole(path: &str, value: &Value, table: &Table) -> Result<String, String> {
    let rooted = table.rooted(path);
    let Some(command) = table.command(&rooted) else {
        return Err(no_such(path, table));
    };
    let written = as_written(&rooted, table);
    if command.kind != CommandKind::Property {
        return Err(format!("`{written}` is no property: `safe` gives values to properties"));
    }
    if !is_writable(command) {
        return Err(format!("`{written}` can only be read, so `safe` cannot set it"));
    }
    let path = numbered(&rooted, path).ok_or_else(|| format!("`{path}` needs a number for each index"))?;
    fits(command, &path, value).map_err(|error| error.to_string())?;
    if shown_value(value).is_none() {
        return Err(format!("the value of `{written}` is too long to declare"));
    }
    Ok(path)
}

/// `rooted` with the numbers `path` has for its indices; `None` when one is no number.
fn numbered(rooted: &str, path: &str) -> Option<String> {
    let (_, indices) = pattern_of(path)?;
    let mut parts = rooted.split(ANY_INDEX);
    let mut whole = parts.next()?.to_owned();
    let mut indices = indices.into_iter();
    for part in parts {
        whole.push_str(&format!("[{}]{part}", indices.next()??));
    }
    Some(whole)
}

/// `value` as a script writes it, when the report has room for it.
fn shown_value(value: &Value) -> Option<MaxLen<String, SAFE_VALUE_MAX>> {
    MaxLen::new(written(value)).ok()
}

/// `safe`, each checked, as the report shows them.
pub(crate) fn shown(safe: &[Safe]) -> MaxLen<Vec<SafeValueOwned>, SAFE_MAX> {
    let shown = safe.iter().filter_map(|Safe { at, path, value }| {
        let path = MaxLen::new(path.clone()).ok()?;
        Some(SafeValueOwned { at: *at, path, value: shown_value(value)? })
    });
    MaxLen::new(shown.take(SAFE_MAX).collect()).expect("at most SAFE_MAX were taken")
}

/// The declared values of a run, and which of their properties it wrote.
#[derive(Debug, Default)]
pub(crate) struct Declared {
    /// Those it did not write.
    unwritten: Vec<Safe>,
    /// Those it wrote, or may have written, the last written last.
    written: Vec<Safe>,
}

impl Declared {
    pub(crate) fn new(declared: Vec<Safe>) -> Self {
        Self { unwritten: declared, written: Vec::new() }
    }

    /// Notes that the run did `op` at `path`, or may have.
    pub(crate) fn did(&mut self, path: &str, op: &Op) {
        if matches!(op, Op::Write(_))
            && let Some(safe) = take(&mut self.written, path).or_else(|| take(&mut self.unwritten, path))
        {
            self.written.push(safe);
        }
    }

    /// Someone else wrote `path` while the run goes on: the value is theirs until the run writes it again. Whether the
    /// run had written it.
    pub(crate) fn taken_over(&mut self, path: &str) -> bool {
        let safe = take(&mut self.written, path);
        let is_taken = safe.is_some();
        self.unwritten.extend(safe);
        is_taken
    }

    /// All values declared, written or not.
    pub(crate) fn all(&self) -> Vec<Safe> {
        self.unwritten.iter().chain(&self.written).cloned().collect()
    }

    /// The values to set, the last written first.
    pub(crate) fn written(&self) -> Vec<Safe> {
        self.written.iter().rev().cloned().collect()
    }
}

/// Takes the value of `path` out of `values`.
fn take(values: &mut Vec<Safe>, path: &str) -> Option<Safe> {
    let at = values.iter().position(|safe| safe.path == path)?;
    Some(values.remove(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn safe(path: &str) -> Safe {
        let at = TextPlace { line: 2, column: 1 };
        Safe { at, path: path.to_owned(), value: Value::Flag(false) }
    }

    fn paths(declared: &Declared) -> Vec<String> {
        declared.written().into_iter().map(|safe| safe.path).collect()
    }

    #[test]
    fn only_what_the_run_wrote_is_set_the_last_written_first() {
        let mut declared = Declared::new(["a", "b", "c"].map(safe).into());
        let write = Op::Write(Value::Flag(true));
        for path in ["a", "b", "a", "other"] {
            declared.did(path, &write);
        }
        declared.did("c", &Op::Read);
        assert_eq!(paths(&declared), ["a", "b"], "`a` was written again after `b`");
        assert!(declared.taken_over("a") && !declared.taken_over("c"), "only a written one can be taken");
        assert_eq!(paths(&declared), ["b"], "the value of `a` is another's");
        declared.did("a", &write);
        assert_eq!(paths(&declared), ["a", "b"], "the run wrote it again");
    }

    #[test]
    fn an_index_is_a_number_and_stays() {
        assert_eq!(
            numbered("devices.pw0.gpio[*].level", "pw0.gpio[03].level").as_deref(),
            Some("devices.pw0.gpio[3].level")
        );
        assert_eq!(numbered("devices.pw0.gpio[*].level", "pw0.gpio[i].level"), None);
        assert_eq!(numbered("devices.pw0.gpio[*].level", "pw0.gpio[*].level"), None);
    }
}

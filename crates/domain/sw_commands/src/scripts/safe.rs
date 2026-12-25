//! Whether whoever starts a script may have the values set that it declares as safe (SCR-9). The declaration gives no
//! right and asks nobody: a write the policy refuses its starter refuses the run.

use crate::gate::seat;
use crate::process::Process;
use sw_actors::{Connection, Device};
use sw_script::{Checked, Noted, Table};
use sw_script_api::Severity;

/// Adds to `checked` an error for each declared value that no script of the caller on `of` may set, with its line.
pub(super) fn within_rights(process: &Process, of: Connection, table: &Table, checked: &mut Checked) {
    let refused = checked.safe.iter().filter(|safe| !may_set(process, of, table, &safe.path)).map(|safe| Noted {
        severity: Severity::Error,
        at: Some(safe.at),
        message: format!("the policy refuses a script of yours to write `{}`, so `safe` cannot set it", safe.path),
    });
    let refused: Vec<_> = refused.collect();
    checked.findings.extend(refused);
}

/// Whether a script of the caller on `of` may write the property `path`, asked first or not.
fn may_set(process: &Process, of: Connection, table: &Table, path: &str) -> bool {
    let Some(found) = table.find(path) else { return false };
    let effects = found.command.effects;
    if !found.command.is_of_device {
        return process.actors.script_may(of, Device::App, effects);
    }
    // the mount, then the device's index in it
    let seated = found.ids.get(1).and_then(|at| seat(process, *at));
    seated.is_some_and(|(role, key)| process.actors.script_may(of, Device::Role { name: &role, key: key.as_deref() }, effects))
}

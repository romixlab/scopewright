//! What a run may still do once its rights ended: take back what it did itself, and nothing else.
//!
//! When whoever started a run is stopped or leaves, its `on_end` may switch off what the run switched on, and what it
//! wrote may be put back. The host of the run knows what that is, so it says so to the gate right before such a call.

use crate::end::{WRITTEN_MAX, is_off, off_for};
use crate::host::Op;
use crate::table::Table;
use crate::value::Value;
use std::collections::BTreeSet;

/// What tells the gate that the next call of a run takes back what the run did.
pub trait CleansUp: Send + Sync {
    /// The call at `path` takes back what this run did; `None` once it is answered.
    fn cleans_up(&self, path: Option<&str>);

    /// The next call, at `path`, gives a property this run wrote its declared safe value; `is_back` says that the value
    /// switches it off or is the one from before the run. [Self::cleans_up] says once it is answered.
    fn makes_safe(&self, path: &str, is_back: bool);
}

/// What a run did, or may have done as its call ended without an answer, and may be taken back.
#[derive(Debug, Default)]
pub(crate) struct Done {
    /// The commands that switch off what the run switched on.
    offs: BTreeSet<String>,
    /// The properties it wrote.
    written: BTreeSet<String>,
}

impl Done {
    /// Notes that `op` at `path` was done.
    pub(crate) fn did(&mut self, path: &str, op: &Op, table: &Table) {
        match op {
            Op::Call(_) => {
                self.offs.remove(path);
                if let Some(off) = off_for(path, table).filter(|_| self.offs.len() < WRITTEN_MAX) {
                    self.offs.insert(off);
                }
            }
            Op::Write(_) if self.written.len() < WRITTEN_MAX => {
                self.written.insert(path.to_owned());
            }
            Op::Write(_) | Op::Read | Op::Send(_) => {}
        }
    }

    /// Notes that `op` at `path` went to the device and that nothing told whether it was done: it may be taken back, and
    /// so may what it would have taken back.
    pub(crate) fn may_have_done(&mut self, path: &str, op: &Op, table: &Table) {
        let offs = self.offs.clone();
        self.did(path, op, table);
        self.offs.extend(offs);
    }

    /// Whether `op` at `path`, a property with the value `before` before the run, takes back what was done.
    pub(crate) fn takes_back(&self, path: &str, op: &Op, before: Option<&Value>) -> bool {
        match op {
            Op::Call(_) => self.offs.contains(path),
            Op::Write(value) => {
                // as they are sent: 5.5 V and 5500 mV are one value
                let is_before = before.is_some_and(|before| before.to_json() == value.to_json());
                self.written.contains(path) && (is_off(value) || is_before)
            }
            Op::Read | Op::Send(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::Args;

    const MODE: &str = "devices.pw0.plug.vbus_mode";

    fn write(value: &str) -> Op {
        Op::Write(Value::Text(value.to_owned()))
    }

    #[test]
    fn a_property_the_run_wrote_goes_back_or_off_and_nowhere_else() {
        let mut done = Done::default();
        let auto = Value::Text("Auto".to_owned());
        assert!(!done.takes_back(MODE, &write("Auto"), Some(&auto)), "the run wrote nothing yet");
        done.did(MODE, &write("ForceOn"), &Table::default());
        assert!(done.takes_back(MODE, &write("Auto"), Some(&auto)), "its value from before");
        assert!(done.takes_back(MODE, &write("ForceOff"), None), "off, also when the value before is not known");
        for other in ["ForceOn", "Off"] {
            assert!(!done.takes_back(MODE, &write(other), Some(&auto)), "{other} is another value");
        }
        assert!(!done.takes_back("devices.pw1.plug.vbus_mode", &write("ForceOff"), None), "another property");
    }

    #[test]
    fn what_may_have_been_done_is_taken_back_too() {
        let mut done = Done::default();
        let auto = Value::Text("Auto".to_owned());
        done.may_have_done(MODE, &write("ForceOn"), &Table::default());
        assert!(done.takes_back(MODE, &write("ForceOff"), Some(&auto)));
        let off = "devices.pw0.supply.disable";
        done.offs.insert(off.to_owned());
        done.may_have_done(off, &Op::Call(Args::None), &Table::default());
        assert!(done.takes_back(off, &Op::Call(Args::None), None), "it may still be on");
    }

    #[test]
    fn a_command_is_taken_back_once_by_the_one_that_switches_it_off() {
        let (on, off) = ("devices.pw0.supply.enable", "devices.pw0.supply.disable");
        let call = Op::Call(Args::None);
        let mut done = Done::default();
        done.did("devices.pw0.led", &call, &Table::default());
        assert!(!done.takes_back(off, &call, None), "the run did not switch it on");
        done.offs.insert(off.to_owned());
        assert!(done.takes_back(off, &call, None), "it did now");
        assert!(!done.takes_back(on, &call, None), "on is no way back");
        done.did(off, &call, &Table::default());
        assert!(!done.takes_back(off, &call, None), "it is off already");
    }
}

//! What a run leaves on.

use crate::host::Op;
use crate::table::Table;
use crate::value::Value;
use sw_api_types::PATH_MAX;
use sw_script_api::{LEFT_ON_MAX, LEFT_VALUE_MAX, LeftOnOwned};
use ww_api::prelude::MaxLen;

/// Most properties whose value from before the run is kept, and most commands that are to be taken back.
pub(crate) const WRITTEN_MAX: usize = 1_024;

/// What switches on, and what switches the same off.
const PAIRS: [(&str, &str); 4] = [("enable", "disable"), ("on", "off"), ("start", "stop"), ("connect", "disconnect")];

/// The command that takes back what `path` switched on, when `table` has one beside it that takes no arguments: it is
/// called as it stands.
#[must_use]
pub fn off_for(path: &str, table: &Table) -> Option<String> {
    let (area, name) = path.rsplit_once('.')?;
    let (_, off) = PAIRS.iter().find(|(on, _)| name == *on)?;
    let off = format!("{area}.{off}");
    table.command(&off).is_some_and(|command| command.params().is_empty()).then_some(off)
}

/// A property a run wrote.
#[derive(Debug, Clone)]
pub(crate) struct Written {
    /// Its path.
    pub(crate) path: String,
    /// Its value before the run; why it is not known when it could not be read.
    pub(crate) before: Result<Value, String>,
    /// The value the run wrote last; `None` until a write was done.
    now: Option<Value>,
}

impl Written {
    /// Whether it has another value than before the run, as far as is known.
    fn is_away(&self) -> bool {
        self.now.as_ref().is_some_and(|now| !self.is_before(now))
    }

    /// Whether `value` is the one from before the run.
    fn is_before(&self, value: &Value) -> bool {
        // as they are sent: 5.5 V and 5500 mV are one value
        self.before.as_ref().is_ok_and(|before| before.to_json() == value.to_json())
    }
}

/// What a run switched on and not off again, and the properties it wrote away from their value before.
#[derive(Debug, Default)]
pub struct LeftOn {
    /// The commands, each with the one that switches it off.
    commands: Vec<(String, String)>,
    /// In the order of the first write.
    written: Vec<Written>,
    /// Whether more properties were written than are kept.
    is_cut: bool,
    /// Whether more commands switched something on than are kept.
    is_full: bool,
}

impl LeftOn {
    /// Notes that the run did `op` at `path`.
    pub fn did(&mut self, path: &str, op: &Op, table: &Table) {
        match op {
            Op::Call(_) => {
                self.commands.retain(|(on, off)| off != path && on != path);
                self.switched_on(path, table);
            }
            Op::Write(value) => {
                if let Some(written) = self.written.iter_mut().find(|written| written.path == path) {
                    written.now = Some(value.clone());
                }
            }
            Op::Read | Op::Send(_) => {}
        }
    }

    /// Notes that the run was stopped while it did `op` at `path`: the device may have it or not. What that switches on
    /// is listed, and nothing is taken off the list.
    pub(crate) fn may_have_done(&mut self, path: &str, op: &Op, table: &Table) {
        match op {
            Op::Call(_) if self.commands.iter().all(|(on, _)| on != path) => self.switched_on(path, table),
            Op::Write(value) => {
                let written = self.written.iter_mut().find(|written| written.path == path);
                if let Some(written) = written.filter(|written| !written.is_before(value)) {
                    written.now = Some(value.clone());
                }
            }
            Op::Call(_) | Op::Read | Op::Send(_) => {}
        }
    }

    /// Keeps `path` when another command takes it back.
    fn switched_on(&mut self, path: &str, table: &Table) {
        let Some(off) = off_for(path, table) else { return };
        if self.commands.len() < WRITTEN_MAX {
            self.commands.push((path.to_owned(), off));
        } else {
            self.is_full = true;
        }
    }

    /// What [Self::list] has no room for, in words; `None` when it shows all.
    pub(crate) fn unlisted(&self) -> Option<String> {
        let away = self.written.iter().filter(|written| written.is_away()).map(|written| written.path.as_str());
        let mut paths: Vec<_> = self.commands.iter().map(|(on, _)| on.as_str()).chain(away).skip(LEFT_ON_MAX).collect();
        if self.is_full || self.is_cut {
            paths.push("perhaps more, it changed more than is kept");
        }
        (!paths.is_empty()).then(|| format!("left on too, beside those listed: {}", paths.join(", ")))
    }

    /// Whether the value before a first write of `path` is still to be read.
    pub(crate) fn wants(&mut self, path: &str) -> bool {
        if self.written.iter().any(|written| written.path == path) {
            return false;
        }
        let has_room = self.written.len() < WRITTEN_MAX;
        self.is_cut |= !has_room;
        has_room
    }

    /// Notes the value of `path` before its first write.
    pub(crate) fn was(&mut self, path: &str, before: Result<Value, String>) {
        self.written.push(Written { path: path.to_owned(), before, now: None });
    }

    /// The properties to put back, the last written first.
    pub(crate) fn away(&self) -> Vec<Written> {
        self.written.iter().rev().filter(|written| written.is_away()).cloned().collect()
    }

    /// The value of `path` before the run, when it wrote it and the value could be read.
    pub(crate) fn before(&self, path: &str) -> Option<&Value> {
        self.written.iter().find(|written| written.path == path)?.before.as_ref().ok()
    }

    /// Whether more than [WRITTEN_MAX] properties were written, so that some are not put back.
    pub(crate) fn is_cut(&self) -> bool {
        self.is_cut
    }

    /// The commands, each with the one that switches it off, then the properties left with another value.
    #[must_use]
    pub fn list(&self) -> MaxLen<Vec<LeftOnOwned>, LEFT_ON_MAX> {
        let bounded = |path: &str| MaxLen::<String, PATH_MAX>::new(path.to_owned()).ok();
        let commands = self
            .commands
            .iter()
            .filter_map(|(on, off)| Some(LeftOnOwned { path: bounded(on)?, off: bounded(off), before: None }));
        let written = self.written.iter().filter(|written| written.is_away());
        let written = written.filter_map(|written| {
            let before = written.before.as_ref().ok().map(|before| before.to_json().to_string());
            let before = before.and_then(|before| MaxLen::<String, LEFT_VALUE_MAX>::new(before).ok());
            Some(LeftOnOwned { path: bounded(&written.path)?, off: None, before })
        });
        MaxLen::new(commands.chain(written).take(LEFT_ON_MAX).collect()).expect("at most LEFT_ON_MAX were taken")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::Args;

    const MODE: &str = "devices.pw0.plug.vbus_mode";
    const LED: &str = "devices.pw0.led";

    fn text(value: &str) -> Value {
        Value::Text(value.to_owned())
    }

    fn paths(left_on: &LeftOn) -> Vec<String> {
        left_on.list().iter().map(|left| left.path.to_string()).collect()
    }

    #[test]
    fn a_property_is_left_on_until_it_has_its_value_from_before() {
        let table = Table::default();
        let mut left_on = LeftOn::default();
        assert!(left_on.wants(MODE), "its value before is not known yet");
        left_on.was(MODE, Ok(text("ForceOff")));
        assert!(!left_on.wants(MODE), "it is read once");
        assert!(left_on.list().is_empty(), "a write that was refused leaves nothing on");
        left_on.did(MODE, &Op::Write(text("ForceOn")), &table);
        assert_eq!(paths(&left_on), [MODE]);
        assert_eq!(left_on.list()[0].before.as_ref().map(|value| value.as_str()), Some("\"ForceOff\""));
        left_on.did(MODE, &Op::Write(text("ForceOff")), &table);
        assert!(left_on.list().is_empty(), "it is as before");
    }

    #[test]
    fn a_write_that_was_stopped_takes_nothing_off_the_list() {
        let table = Table::default();
        let mut left_on = LeftOn::default();
        left_on.was(MODE, Ok(text("ForceOff")));
        left_on.may_have_done(MODE, &Op::Write(text("ForceOn")), &table);
        assert_eq!(paths(&left_on), [MODE], "it may be on");
        left_on.may_have_done(MODE, &Op::Write(text("ForceOff")), &table);
        assert_eq!(paths(&left_on), [MODE], "it may not be off");
        left_on.did(MODE, &Op::Write(text("ForceOff")), &table);
        assert!(left_on.list().is_empty(), "now it is");
    }

    #[test]
    fn a_command_that_was_stopped_takes_nothing_off_the_list() {
        let table = Table::default();
        let (on, off) = ("devices.pw0.plug.enable", "devices.pw0.plug.disable");
        let mut left_on = LeftOn {
            commands: vec![(on.to_owned(), off.to_owned())],
            ..LeftOn::default()
        };
        for path in [on, off] {
            left_on.may_have_done(path, &Op::Call(Args::None), &table);
            assert_eq!(paths(&left_on), [on], "after {path} it may still be on, and is listed once");
        }
        left_on.did(off, &Op::Call(Args::None), &table);
        assert!(left_on.list().is_empty(), "now it is off");
    }

    #[test]
    fn what_the_list_has_no_room_for_is_said() {
        let mut left_on = LeftOn::default();
        for number in 0..=LEFT_ON_MAX {
            assert!(left_on.unlisted().is_none(), "all of {number} are listed");
            let path = format!("devices.pw0.gpio[{number}].level");
            left_on.was(&path, Ok(Value::Flag(false)));
            left_on.did(&path, &Op::Write(Value::Flag(true)), &Table::default());
        }
        assert_eq!(left_on.list().len(), LEFT_ON_MAX);
        let said = left_on.unlisted().expect("one has no room");
        assert!(said.contains(&format!("gpio[{LEFT_ON_MAX}]")) && !said.contains("gpio[0]"), "{said}");
    }

    #[test]
    fn the_last_written_is_put_back_first() {
        let table = Table::default();
        let mut left_on = LeftOn::default();
        for path in [MODE, LED] {
            left_on.was(path, Ok(text("before")));
            left_on.did(path, &Op::Write(text("after")), &table);
        }
        let away: Vec<_> = left_on.away().into_iter().map(|written| written.path).collect();
        assert_eq!(away, [LED, MODE]);
    }

    #[test]
    fn a_value_that_could_not_be_read_stays_listed() {
        let mut left_on = LeftOn::default();
        left_on.was(LED, Err("write only".to_owned()));
        left_on.did(LED, &Op::Write(Value::Flag(true)), &Table::default());
        left_on.did("session.new", &Op::Call(Args::None), &Table::default());
        assert_eq!(paths(&left_on), [LED]);
    }

    #[test]
    fn no_more_properties_are_kept_than_the_limit() {
        let mut left_on = LeftOn::default();
        for number in 0..WRITTEN_MAX {
            let path = format!("devices.pw0.gpio[{number}].level");
            assert!(left_on.wants(&path), "there is room for {path}");
            left_on.was(&path, Ok(Value::Flag(false)));
        }
        assert!(!left_on.wants(LED), "there is no more room");
        assert!(left_on.is_cut(), "and it is said");
    }
}

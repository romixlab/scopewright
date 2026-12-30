//! How a run arms the levels it writes (SCR-10): before a call, while it goes on, and at its end.

use crate::api::written_bytes;
use crate::guard::{Level, NotArmed, OwnValue, OwnValues};
use crate::guarding::{DEVICE_IDS, Lost, above, name_of};
use crate::help::shape::written;
use crate::host::{Call, Host as _, HostError, Op};
use crate::lock::locked;
use crate::run::{Run, Runs};
use crate::run_host::{RunHost, calling};
use crate::safe::Safe;
use crate::table::{Found, Table};
use crate::value::Value;
use crate::written_value;
use futures_lite::future::pending;
use sw_script_api::{GUARDED_MAX, GuardedOwned, ScriptRunId, ScriptRunStateOwned, WHY_MAX};
use ww_api::prelude::MaxLen;

impl Run {
    /// The levels the devices guard for the run, as the run shows them; `None` while there are none.
    pub(crate) fn guarded(&self) -> Option<GuardedOwned> {
        let (levels, no_leave) = self.guarding.shown();
        if levels.is_empty() {
            return None;
        }
        let levels = levels.into_iter().filter_map(|level| MaxLen::new(level).ok()).take(GUARDED_MAX).collect();
        Some(GuardedOwned {
            levels: MaxLen::new(levels).expect("at most GUARDED_MAX were taken"),
            no_leave: no_leave.map(|why| MaxLen::new(why[..why.floor_char_boundary(WHY_MAX)].to_owned()).expect("it was cut to WHY_MAX")),
        })
    }

    /// Gives the pings that are due, and ends the script when an arming was lost: its outputs are off, or nobody knows, and
    /// what it would do next belongs to a state that is gone.
    fn pings(&self) {
        for lost in self.guarding.pings(self.time.now()) {
            self.print(&if lost.is_safe {
                format!("{}. The device sets its safe values there itself, and the script ends", lost.why)
            } else {
                format!("{}. Its outputs may still be on, and the script ends", lost.why)
            });
            self.control.stop();
        }
    }
}

/// What the device sets the property of `found` to, in words.
fn told(found: &Found<'_>, value: &[u8]) -> String {
    let own = found.ids.get(DEVICE_IDS..).unwrap_or_default();
    let value = written_value(&found.command.model, own, value);
    value.map_or_else(|| "a value of its own".to_owned(), |value| written(&value))
}

/// Whether `value` is what the script declares as safe for the property of `found`.
fn is_same(found: &Found<'_>, safe: &Safe, value: &[u8]) -> bool {
    written_bytes(found.command, &safe.path, &safe.value).is_ok_and(|own| own == value)
}

/// What a person has to know of the closing value `safe`, before anything is switched on: what happens in its place when the
/// app itself stops. `None` where the device sets the same.
fn differs(found: &Found<'_>, safe: &Safe, own: &OwnValue) -> Option<String> {
    let (path, value) = (&safe.path, written(&safe.value));
    match own {
        OwnValue::Value(own) if is_same(found, safe, own) => None,
        OwnValue::Value(own) => Some(format!(
            "if Scopewright itself stops, the device sets `{path}` to {} by itself, not to {value}, the safe value of the script",
            told(found, own)
        )),
        OwnValue::Nothing => Some(format!(
            "if Scopewright itself stops, the device does not set `{path}` by itself: only Scopewright sets it to {value}, the safe value of the script"
        )),
        OwnValue::NotKnown(why) => Some(format!(
            "if Scopewright itself stops, the device sets `{path}` by itself to a value that is not known here ({why}), perhaps not to {value}, the safe value of the script"
        )),
    }
}

impl RunHost {
    /// Waits while the run is paused, and goes on pinging.
    pub(crate) fn hold(&self) {
        self.stands_still();
        while let Some(max) = self.run.guarding.sleep_max() {
            if self.run.control.hold_for(max) {
                return;
            }
            self.tend();
        }
        self.run.control.hold();
    }

    /// Gives the pings that are due.
    pub(crate) fn tend(&self) {
        self.run.pings();
    }

    /// Gives pings, for as long as it is polled.
    pub(crate) async fn tends<T>(&self) -> T {
        loop {
            let Some(due) = self.run.guarding.due() else {
                return pending().await;
            };
            self.time.sleep_until(due).await;
            self.run.pings();
        }
    }

    /// Arms the levels `call` needs armed, before it goes out.
    ///
    /// # Errors
    ///
    /// When a level is lost or refused: the call must not go out.
    pub(crate) fn guard(&self, call: &Call) -> Result<(), HostError> {
        if self.run.guarding.guards.is_none() || matches!(call.op, Op::Read) {
            return Ok(());
        }
        let table = self.table();
        let Some(found) = table.find(&call.path).filter(|found| found.command.is_of_device) else {
            return Ok(());
        };
        if let Some(lost) = self.run.guarding.lost_above(&found.ids) {
            return Err(HostError::Failed(lost.why));
        }
        let declared = locked(&self.run.shown).safe.all();
        if self.run.guarding.tells_own() {
            self.tell_own(&declared, &table);
        }
        for ids in self.run.guarding.wanted(&found, &declared, &table) {
            self.arm(&name_of(&call.path, ids.len()), &ids, calling(&call.path))?;
        }
        if matches!(call.op, Op::Write(_)) {
            self.run.guarding.keeps_own(&found.ids);
        }
        Ok(())
    }

    /// Notes that `call` was answered.
    pub(crate) fn guarded(&self, call: &Call, answer: &Result<Value, HostError>) {
        if answer.is_err() && !matches!(call.op, Op::Read) {
            // a lost arming fails a call before the next ping tells of it
            self.run.pings();
        }
    }

    /// Says which of the script's closing values `declared` a device would not set by itself when the app stops, before the
    /// script does anything to one.
    fn tell_own(&self, declared: &[Safe], table: &Table) {
        for safe in declared {
            let Some(found) = table.find(&safe.path).filter(|found| found.command.is_of_device) else {
                continue;
            };
            let Some(level) = above(&found).pop() else {
                self.not_guarded(&name_of(&safe.path, DEVICE_IDS), None);
                continue;
            };
            match self.run.guarding.own(&found.ids) {
                Ok(OwnValues { at_loss, .. }) => {
                    if let Some(text) = differs(&found, safe, &at_loss) {
                        self.print(&text);
                    }
                }
                Err(why) => self.not_guarded(&name_of(&safe.path, level.ids.len()), Some(&why)),
            }
        }
    }

    /// Arms the level `name` at `ids`, shown as `state`.
    fn arm(&self, name: &str, ids: &[u32], state: ScriptRunStateOwned) -> Result<(), HostError> {
        let guarding = &self.run.guarding;
        let Some(guards) = &guarding.guards else { return Ok(()) };
        let taking = guarding.levels.take(&**guards, (ids, name.to_owned()), guarding.run);
        match self.wait(state, taking)? {
            Ok(level) => {
                if let Some(why) = &level.not_guarded {
                    self.not_sure(name, why);
                }
                if !guarding.arms(level, self.time.now()) {
                    return Err(HostError::Failed(format!("`{name}` is not written: the script has too many levels armed")));
                }
                self.run.change(|_| {});
                Ok(())
            }
            Err(NotArmed::Unguarded(why)) => {
                self.not_guarded(name, Some(&why));
                Ok(())
            }
            Err(NotArmed::Refused(why)) => {
                Err(HostError::Failed(format!("`{name}` could not be armed, so nothing is written there: {why}")))
            }
        }
    }

    /// Says once that nobody sets the safe values at `name` when the app dies, and `why`.
    fn not_guarded(&self, name: &str, why: Option<&str>) {
        if self.run.guarding.is_news(name) {
            let why = why.map_or_else(String::new, |why| format!(" ({why})"));
            self.print(&format!(
                "`{name}` does not guard its outputs itself{why}: should Scopewright or this PC die, they stay as the script left them"
            ));
        }
    }

    /// Says once that `name` is armed, and `why` nobody may count on what the device then does.
    fn not_sure(&self, name: &str, why: &str) {
        if self.run.guarding.is_news(name) {
            self.print(&format!(
                "`{name}` is armed but not guarded ({why}): should Scopewright or this PC die, its outputs may stay as the script left them"
            ));
        }
    }

    /// What the script's end has to do where an arming was lost: what the device set is off the list of what is left on, and a
    /// level where the script wrote more than that is armed again, for its closing values.
    pub(crate) fn after_loss(&self) {
        let lost = self.run.guarding.lost();
        if lost.is_empty() {
            return;
        }
        let table = self.table();
        self.forgets_set(&table, |ids| self.run.guarding.is_set_at_loss(ids));
        let safe = locked(&self.run.shown).safe.written();
        let end = self.end();
        for (lost, left) in lost.iter().zip((1..=lost.len()).rev()) {
            let open: Vec<&Safe> = safe.iter().filter(|safe| self.is_open(lost, safe, &table)).collect();
            if open.is_empty() {
                continue;
            }
            self.gives_share(end, left);
            if let Err(why) = self.arm_again(lost) {
                for Safe { path, value, .. } in open {
                    self.print(&format!("`{path}` could not be set to its safe value {}: {why}", written(value)));
                    locked(&self.unset).push(path.clone());
                }
            }
        }
    }

    /// Whether the closing value `safe` lies below `lost` and the device did not set the property itself.
    fn is_open(&self, lost: &Lost, safe: &Safe, table: &Table) -> bool {
        let found = table.find(&safe.path).filter(|found| found.ids.starts_with(&lost.ids));
        found.is_some_and(|found| !self.run.guarding.is_set_at_loss(&found.ids))
    }

    /// Arms the level of `lost` again, so that the app can write there; the reason when it cannot.
    fn arm_again(&self, lost: &Lost) -> Result<(), String> {
        let armed = self.arm(&lost.name, &lost.ids, ScriptRunStateOwned::Ending);
        armed.map_err(|error| match error {
            HostError::Stopped => "the device did not answer in time".to_owned(),
            HostError::Failed(why) => why,
        })?;
        self.run.guarding.is_armed_again(&lost.ids);
        Ok(())
    }

    /// Takes off the list of what is left on each property that `is_set` says the device set, by its ids.
    fn forgets_set(&self, table: &Table, is_set: impl Fn(&[u32]) -> bool) {
        let left = locked(&self.run.shown).left_on.list();
        let set = left.iter().filter(|left| table.find(&left.path).is_some_and(|found| is_set(&found.ids)));
        let set: Vec<String> = set.map(|left| left.path.to_string()).collect();
        self.run.change(|shown| {
            for path in &set {
                shown.left_on.forget(path);
            }
        });
    }

    /// Whether the app writes the property `path` at the script's end: no arming above it was lost, or it is armed again and
    /// the device did not set the property itself.
    pub(crate) fn writes_at_end(&self, path: &str) -> bool {
        let table = self.table();
        let Some(found) = table.find(path) else { return true };
        let guarding = &self.run.guarding;
        guarding.lost_above(&found.ids).is_none() || (guarding.is_back(&found.ids) && !guarding.is_set_at_loss(&found.ids))
    }

    /// Whether the property `path` lies below a level whose arming was lost.
    pub(crate) fn is_lost(&self, path: &str) -> bool {
        let table = self.table();
        table.find(path).is_some_and(|found| self.run.guarding.lost_above(&found.ids).is_some())
    }

    /// Ends the armings, once the app gave the outputs their safe values.
    pub(crate) fn lets_go(&self) {
        self.run.pings();
        let levels = self.run.guarding.take_all();
        if levels.is_empty() {
            return;
        }
        self.run.control.puts_back_until(self.end());
        let unset = locked(&self.unset).clone();
        let table = self.table();
        for level in levels {
            let is_unset = |path: &String| table.find(path).is_some_and(|found| level.is_above(&found.ids));
            let has_failed = unset.iter().any(is_unset);
            match self.wait(ScriptRunStateOwned::Ending, level.leaves(self.run.guarding.run, has_failed)) {
                Ok(Ok(is_last)) if is_last => self.ended(&level, has_failed, &table),
                Ok(Ok(_)) => {}
                Ok(Err(why)) => self.end_unknown(&level, &why),
                Err(_) => self.end_unknown(&level, "there was no more time"),
            }
        }
    }

    fn end_unknown(&self, level: &Level, why: &str) {
        self.print(&format!(
            "the end of the arming of `{}` got no answer, so the device sets its safe values there itself: {why}",
            level.name
        ));
    }

    /// The arming of `level` ended, and the device wrote what its API declares for that: it wins over the script's values.
    fn ended(&self, level: &Level, has_failed: bool, table: &Table) {
        let sets = |ids: &[u32]| {
            let own = self.run.guarding.own(ids).ok().filter(|own| own.level == level.ids)?;
            let value = if has_failed { own.at_loss } else { own.at_close };
            match value {
                OwnValue::Value(value) => Some(value),
                OwnValue::Nothing | OwnValue::NotKnown(_) => None,
            }
        };
        let safe = locked(&self.run.shown).safe.written();
        for safe in &safe {
            let Some(found) = table.find(&safe.path) else { continue };
            let Some(value) = sets(&found.ids).filter(|value| !is_same(&found, safe, value)) else {
                continue;
            };
            self.print(&format!(
                "`{}` ends at {}, which the device sets itself, not at the script's {}",
                safe.path,
                told(&found, &value),
                written(&safe.value)
            ));
        }
        self.forgets_set(table, |ids| sets(ids).is_some());
    }
}

impl Runs {
    /// Lets what `run` switched on stay on when the app dies, as a person says: no device guards it any more. The app still
    /// sets the script's safe values when the script ends, hangs or fails. `None` for an unknown run.
    ///
    /// # Errors
    ///
    /// Why nothing is left so.
    pub async fn leave_unguarded(&self, run: ScriptRunId) -> Option<Result<(), String>> {
        let run = self.run(run)?;
        let left = run.guarding.leave().await;
        run.print(&match &left {
            Ok(levels) => format!(
                "a person lets `{}` go on without a host: should Scopewright or this PC die, it stays as it is",
                levels.join("`, `")
            ),
            Err(why) => format!("nothing goes on without a host: {why}"),
        });
        Some(left.map(drop))
    }
}

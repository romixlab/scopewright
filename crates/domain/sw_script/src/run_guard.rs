//! How a run holds the levels it writes (SCR-10): before a call, while it goes on, and at its end.

use crate::api::written_bytes;
use crate::guard::{GuardWrite, Level, NotHeld};
use crate::guarding::{DEVICE_IDS, ToHand, above, name_of};
use crate::help::shape::written;
use crate::host::{Call, Host as _, HostError, Op};
use crate::lock::locked;
use crate::run::{Run, Runs};
use crate::run_host::{RunHost, calling};
use crate::table::Table;
use crate::value::Value;
use crate::written_value;
use futures_lite::future::{block_on, or, pending};
use sw_script_api::{GUARDED_MAX, GuardedOwned, ScriptRunId, ScriptRunStateOwned, WHY_MAX};
use ww_api::prelude::MaxLen;

impl Run {
    /// The levels the run holds, as the run shows them; `None` while it holds none.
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

    /// Gives the signs of life that are due, and ends the script when a hold was lost: its outputs are off, and what it
    /// would do next belongs to a state that is gone.
    fn signs(&self) {
        for (lost, had) in self.guarding.signs(self.time.now()) {
            self.print(&format!("{}. The device sets the outputs there itself, and the script ends", lost.why));
            let paths: Vec<String> = {
                let known = locked(&self.guarded_paths);
                let is_set = |ids: &Vec<u32>| had.iter().any(|write| write.ids == *ids);
                known.iter().filter(|(_, ids)| is_set(ids)).map(|(path, _)| path.clone()).collect()
            };
            // the device set these
            self.change(|shown| {
                for path in &paths {
                    shown.left_on.forget(path);
                }
            });
            self.control.stop();
        }
    }
}

impl RunHost {
    /// Waits while the run is paused, and goes on giving signs of life.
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

    /// Gives the signs of life that are due, and hands over what changed.
    pub(crate) fn tend(&self) {
        let is_due = self.run.guarding.due().is_some_and(|due| due.raw() <= self.time.now().raw());
        self.run.signs();
        if is_due {
            // the signs of the other levels go on while one device takes its time
            block_on(or(self.hands_over(), self.gives_signs()));
        }
    }

    /// Gives signs of life and hands over what changed, for as long as it is polled.
    pub(crate) async fn tends<T>(&self) -> T {
        or(self.gives_signs(), async {
            loop {
                let Some(due) = self.run.guarding.due() else {
                    return pending().await;
                };
                self.time.sleep_until(due).await;
                self.hands_over().await;
            }
        })
        .await
    }

    async fn gives_signs<T>(&self) -> T {
        loop {
            let Some(due) = self.run.guarding.due() else {
                return pending().await;
            };
            self.time.sleep_until(due).await;
            self.run.signs();
        }
    }

    /// Hands over the values of the levels where they changed: someone else set a property, or a write failed.
    async fn hands_over(&self) {
        let written = locked(&self.run.shown).safe.written();
        for ToHand { level, values } in self.run.guarding.to_hand(&written, &self.table()) {
            // the device had these before; one that is out of reach is asked again at the next sign
            if level.hand(self.run.guarding.run, values.clone(), false).await.is_ok() {
                self.run.guarding.has(&level, values);
            }
        }
    }

    /// Whether the property `path` lies below a level whose hold was lost.
    pub(crate) fn is_lost(&self, path: &str) -> bool {
        let table = self.table();
        table.find(path).is_some_and(|found| self.run.guarding.lost_above(&found.ids).is_some())
    }

    /// Holds the levels `call` needs held, and hands over the safe value of what it writes, before it goes out.
    ///
    /// # Errors
    ///
    /// When a level is lost or refused, or the device does not take the value: the call must not go out.
    pub(crate) fn guard(&self, call: &Call) -> Result<(), HostError> {
        if self.run.guarding.guards.is_none() || matches!(call.op, Op::Read) {
            return Ok(());
        }
        let table = self.table();
        let Some(found) = table.find(&call.path).filter(|found| found.command.is_of_device) else {
            return Ok(());
        };
        if let Some(why) = self.run.guarding.lost_above(&found.ids) {
            return Err(HostError::Failed(why));
        }
        let declared = locked(&self.run.shown).safe.all();
        for ids in self.run.guarding.wanted(&found, &declared, &table) {
            self.take(call, &ids)?;
        }
        let safe = declared.into_iter().find(|safe| safe.path == call.path && matches!(call.op, Op::Write(_)));
        let Some(safe) = safe else { return Ok(()) };
        if above(&found).is_empty() {
            self.has_no_hold(&name_of(&call.path, DEVICE_IDS));
            return Ok(());
        }
        locked(&self.run.guarded_paths).insert(safe.path.clone(), found.ids.clone());
        self.run.guarding.writes(Some(safe));
        let handed = self.hand_first(call, &found.ids, &table);
        if handed.is_err() {
            self.run.guarding.writes(None);
        }
        handed
    }

    /// Notes that `call` was answered.
    pub(crate) fn guarded(&self, call: &Call, answer: &Result<Value, HostError>) {
        if matches!(call.op, Op::Read) {
            return;
        }
        self.run.guarding.writes(None);
        if answer.is_err() {
            // a lost hold fails a call before the next sign tells of it
            self.run.signs();
        }
    }

    /// Holds the level at `ids` for `call`.
    fn take(&self, call: &Call, ids: &[u32]) -> Result<(), HostError> {
        let Some(guards) = &self.run.guarding.guards else { return Ok(()) };
        let name = name_of(&call.path, ids.len());
        let guarding = &self.run.guarding;
        let taking = guarding.levels.take(&**guards, (ids, name.clone()), guarding.run);
        match self.wait(calling(&call.path), taking)? {
            Ok(level) => {
                if !guarding.holds(level, self.time.now()) {
                    return Err(HostError::Failed(format!("`{name}` is not written: the script holds too many levels")));
                }
                self.run.change(|_| {});
                Ok(())
            }
            Err(NotHeld::Unsupported) => {
                self.has_no_hold(&name);
                Ok(())
            }
            Err(NotHeld::Refused(why)) => Err(HostError::Failed(format!("`{name}` could not be held, so nothing is written there: {why}"))),
        }
    }

    /// Says once that nobody sets the safe values at `name` when the app dies.
    fn has_no_hold(&self, name: &str) {
        if self.run.guarding.is_news(name) {
            self.print(&format!(
                "`{name}` does not guard its outputs itself: should Scopewright or this PC die, they stay as the script left them"
            ));
        }
    }

    /// Hands over the value of the write at `ids`, which `call` makes.
    fn hand_first(&self, call: &Call, ids: &[u32], table: &Table) -> Result<(), HostError> {
        let written = locked(&self.run.shown).safe.written();
        let mut lists = self.run.guarding.to_hand(&written, table);
        lists.retain(|list| list.level.is_above(ids));
        for ToHand { level, values } in lists {
            let is_new = values.first().is_some_and(|first| first.ids == ids);
            let handed = level.hand(self.run.guarding.run, values.clone(), is_new);
            match self.wait(calling(&call.path), handed)? {
                Ok(()) => self.run.guarding.has(&level, values),
                Err((refused, why)) => return Err(HostError::Failed(self.not_kept(call, refused.as_ref(), &why))),
            }
        }
        Ok(())
    }

    /// Why `call` is not made: the device does not keep the safe value `refused`.
    fn not_kept(&self, call: &Call, refused: Option<&GuardWrite>, why: &str) -> String {
        let paths = locked(&self.run.guarded_paths);
        let of = refused.and_then(|refused| paths.iter().find(|(_, ids)| **ids == refused.ids));
        let of = of.map_or(call.path.as_str(), |(path, _)| path);
        format!(
            "`{}` is not written: the device does not take the safe value of `{of}` for the case that the app dies: {why}",
            call.path
        )
    }

    /// Ends the holds, once the app gave the outputs their safe values.
    pub(crate) fn lets_go(&self) {
        self.run.signs();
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
                Ok(Ok(is_last)) if is_last && !has_failed => self.closed(&level, &table),
                Ok(Ok(_)) => {}
                Ok(Err(why)) => self.end_unknown(&level, &why),
                Err(_) => self.end_unknown(&level, "there was no more time"),
            }
        }
    }

    fn end_unknown(&self, level: &Level, why: &str) {
        self.print(&format!(
            "the end of the hold on `{}` got no answer, so the device sets the outputs there itself: {why}",
            level.name
        ));
    }

    /// The hold on `level` ended, and the device wrote what its API declares for that: it wins over the script's values.
    fn closed(&self, level: &Level, table: &Table) {
        let safe = locked(&self.run.shown).safe.written();
        for GuardWrite { ids, value } in &level.at_close {
            let differs = safe.iter().find(|safe| {
                let found = table.find(&safe.path).filter(|found| found.ids == *ids);
                let own = found.and_then(|found| written_bytes(found.command, &safe.path, &safe.value).ok());
                own.is_some_and(|own| own != *value)
            });
            let Some(safe) = differs else { continue };
            let sets = table.find(&safe.path).and_then(|found| {
                let own = found.ids.get(DEVICE_IDS..)?;
                written_value(&found.command.model, own, value)
            });
            let sets = sets.map_or_else(|| "a value of its own".to_owned(), |value| written(&value));
            self.print(&format!(
                "`{}` ends at {sets}, which the device sets itself, not at the script's {}",
                safe.path,
                written(&safe.value)
            ));
        }
        self.run.change(|shown| {
            for left in shown.left_on.list().iter() {
                let is_set = table
                    .find(&left.path)
                    .is_some_and(|found| level.at_close.iter().any(|write| write.ids == found.ids));
                if is_set {
                    shown.left_on.forget(&left.path);
                }
            }
        });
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

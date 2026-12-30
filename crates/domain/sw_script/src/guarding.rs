//! What a run armed (SCR-10): which levels of a device its calls need armed, the pings it owes, what the devices set by
//! themselves, and how the loss of an arming is told.

use crate::guard::{GuardLost, Guards, Level, Levels, OwnValue, OwnValues};
use crate::lock::locked;
use crate::safe::Safe;
use crate::table::{Found, Table};
use core::time::Duration;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use sw_api_types::SessionTime;
use wire_weaver::by_path::{item_at, level_at};
use ww_si::Nanos;

/// The ids before those of a device's own API: the devices, the device's index, and its API in the mount.
pub(crate) const DEVICE_IDS: usize = 3;
/// Most levels a run has armed at once.
const ARMED_MAX: usize = 32;
/// Most properties whose own values are kept; what the device declares for more is asked when it is needed.
const OWN_MAX: usize = 1_024;

/// A level that can be armed, above an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Above {
    /// Its ids from the root of the app's API.
    pub(crate) ids: Vec<u32>,
    /// Whether the device takes no write there without a program.
    pub(crate) is_required: bool,
}

/// The levels above `found` that its device lets a program arm, the outermost first; none for a command of the app.
pub(crate) fn above(found: &Found<'_>) -> Vec<Above> {
    let own = found.ids.get(DEVICE_IDS..).filter(|_| found.command.is_of_device).unwrap_or_default();
    let model = &found.command.model;
    let above = (1..own.len()).filter_map(|len| {
        let path = &own[..len];
        // the path of an array's element, not of the array
        level_at(model, path)?;
        let hold = item_at(model, path)?.lifecycle(model)?.hold?;
        let ids = found.ids[..DEVICE_IDS + len].to_vec();
        Some(Above { ids, is_required: hold.required })
    });
    above.collect()
}

/// The first names and indices of `path` that `len` ids lead to: `pw0.channel[0]` of `devices.pw0.channel[0].output_on`.
pub(crate) fn name_of(path: &str, len: usize) -> String {
    let path = path.strip_prefix("devices.").unwrap_or(path);
    // the role stands for the first ids
    let mut left = len.saturating_sub(DEVICE_IDS) + 1;
    let end = path.char_indices().find(|(_, c)| {
        if matches!(c, '.' | '[') {
            left -= 1;
        }
        left == 0
    });
    end.map_or(path, |(at, _)| &path[..at]).to_owned()
}

/// A level the run armed.
struct Armed {
    level: Arc<Level>,
    /// When the next ping is due.
    next: SessionTime,
}

/// A level whose arming was lost.
#[derive(Debug, Clone)]
pub(crate) struct Lost {
    pub(crate) ids: Vec<u32>,
    pub(crate) name: String,
    /// The level and the reason, in words.
    pub(crate) why: String,
    /// The device sets its safe values there by itself.
    pub(crate) is_safe: bool,
    /// The app armed it again, to write the closing values.
    is_back: bool,
}

#[derive(Default)]
struct State {
    armed: Vec<Armed>,
    lost: Vec<Lost>,
    /// The levels the run was told of once: nobody guards them.
    unguarded: Vec<String>,
    /// What the devices set by themselves, by the ids of the property. Kept, for a device that is gone tells nothing.
    own: BTreeMap<Vec<u32>, OwnValues>,
    /// The run was told where its closing values are not those of the device.
    is_told: bool,
    /// A person let the outputs go on without a host.
    is_left: bool,
}

/// What a run armed.
pub(crate) struct Guarding {
    pub(crate) guards: Option<Arc<dyn Guards>>,
    pub(crate) levels: Levels,
    /// The run, by its number.
    pub(crate) run: u64,
    state: Mutex<State>,
}

/// `now` and `after`.
fn later(now: SessionTime, after: Duration) -> SessionTime {
    let after = i64::try_from(after.as_nanos()).unwrap_or(i64::MAX);
    SessionTime::new(Nanos::new(now.raw().saturating_add(after)))
}

impl Guarding {
    pub(crate) fn new(guards: Option<Arc<dyn Guards>>, levels: Levels, run: u64) -> Self {
        Self { guards, levels, run, state: Mutex::default() }
    }

    /// The levels a call of `found` needs armed first: those the device requires, and the innermost one above a property of
    /// `declared`. Those armed already are left out, and all once a person let the outputs go on without a host.
    pub(crate) fn wanted(&self, found: &Found<'_>, declared: &[Safe], table: &Table) -> Vec<Vec<u32>> {
        let state = locked(&self.state);
        if self.guards.is_none() || state.is_left {
            return Vec::new();
        }
        let innermost = |safe: &Safe| Some(above(&table.find(&safe.path)?).pop()?.ids);
        let mut levels = above(found);
        levels.retain(|level| {
            let is_armed = state.armed.iter().any(|armed| armed.level.ids == level.ids);
            !is_armed && (level.is_required || declared.iter().any(|safe| innermost(safe).as_ref() == Some(&level.ids)))
        });
        levels.into_iter().map(|level| level.ids).collect()
    }

    /// Notes that the run has `level` armed from `now` on. False when it has too many.
    pub(crate) fn arms(&self, level: Arc<Level>, now: SessionTime) -> bool {
        let mut state = locked(&self.state);
        if state.armed.len() >= ARMED_MAX {
            return false;
        }
        let next = later(now, level.every());
        state.armed.push(Armed { level, next });
        true
    }

    /// Whether `name` is told for the first time as a level or a device that guards nothing.
    pub(crate) fn is_news(&self, name: &str) -> bool {
        let mut state = locked(&self.state);
        let is_news = !state.unguarded.iter().any(|known| known == name) && state.unguarded.len() < ARMED_MAX;
        if is_news {
            state.unguarded.push(name.to_owned());
        }
        is_news
    }

    /// Whether the run is yet to be told what the devices set by themselves; false from the second time on.
    pub(crate) fn tells_own(&self) -> bool {
        !core::mem::replace(&mut locked(&self.state).is_told, true)
    }

    /// What the device sets the property at `ids` to by itself.
    ///
    /// # Errors
    ///
    /// Why it sets nothing there.
    pub(crate) fn own(&self, ids: &[u32]) -> Result<OwnValues, String> {
        if let Some(own) = locked(&self.state).own.get(ids) {
            return Ok(own.clone());
        }
        let guards = self.guards.as_ref().ok_or_else(|| "nothing here arms devices".to_owned())?;
        let own = guards.own_values(ids)?;
        let mut state = locked(&self.state);
        if state.own.len() < OWN_MAX {
            state.own.insert(ids.to_vec(), own.clone());
        }
        Ok(own)
    }

    /// Looks up what the device sets the property at `ids` to by itself, where the run armed a level above it: once the
    /// device is gone nobody can.
    pub(crate) fn keeps_own(&self, ids: &[u32]) {
        let is_armed = locked(&self.state).armed.iter().any(|armed| armed.level.is_above(ids));
        if is_armed {
            // one the device sets nothing for is told as such where it matters
            self.own(ids).ok();
        }
    }

    /// When the next ping is due; `None` while nothing is armed.
    pub(crate) fn due(&self) -> Option<SessionTime> {
        locked(&self.state).armed.iter().map(|armed| armed.next).min_by_key(|at| at.raw())
    }

    /// Longest a paused run may sleep between two pings; `None` while nothing is armed.
    pub(crate) fn sleep_max(&self) -> Option<Duration> {
        locked(&self.state).armed.iter().map(|armed| armed.level.every() / 2).min()
    }

    /// Gives the pings that are due at `now`, and looks whether each level is still armed: those lost since the last look.
    pub(crate) fn pings(&self, now: SessionTime) -> Vec<Lost> {
        let mut state = locked(&self.state);
        let mut gone = Vec::new();
        for armed in core::mem::take(&mut state.armed) {
            if let Err(GuardLost { why, is_safe }) = armed.level.check() {
                let level = &armed.level;
                let lost = Lost {
                    ids: level.ids.clone(),
                    name: level.name.clone(),
                    why: format!("`{}` is no longer armed: {why}", level.name),
                    is_safe,
                    is_back: false,
                };
                level.drop_lost();
                state.lost.push(lost.clone());
                gone.push(lost);
                continue;
            }
            let is_due = armed.next.raw() <= now.raw();
            if is_due {
                armed.level.ping();
            }
            let next = if is_due { later(now, armed.level.every()) } else { armed.next };
            state.armed.push(Armed { next, ..armed });
        }
        gone
    }

    /// The loss of a level above `ids`; `None` when none was lost there.
    pub(crate) fn lost_above(&self, ids: &[u32]) -> Option<Lost> {
        let state = locked(&self.state);
        state.lost.iter().find(|lost| ids.starts_with(&lost.ids)).cloned()
    }

    /// Whether a write to `ids` still goes out after a loss: every lost level above it is armed again.
    pub(crate) fn is_back(&self, ids: &[u32]) -> bool {
        let state = locked(&self.state);
        state.lost.iter().filter(|lost| ids.starts_with(&lost.ids)).all(|lost| lost.is_back)
    }

    /// Whether the device gave the property at `ids` a safe value known here as it lost the app.
    pub(crate) fn is_set_at_loss(&self, ids: &[u32]) -> bool {
        let Ok(own) = self.own(ids) else { return false };
        let is_its = |lost: &Lost| lost.is_safe && lost.ids == own.level;
        matches!(own.at_loss, OwnValue::Value(_)) && locked(&self.state).lost.iter().any(is_its)
    }

    /// The levels lost.
    pub(crate) fn lost(&self) -> Vec<Lost> {
        locked(&self.state).lost.clone()
    }

    /// Notes that the lost level at `ids` is armed again.
    pub(crate) fn is_armed_again(&self, ids: &[u32]) {
        for lost in locked(&self.state).lost.iter_mut().filter(|lost| lost.ids == ids) {
            lost.is_back = true;
        }
    }

    /// The first loss.
    pub(crate) fn loss(&self) -> Option<String> {
        locked(&self.state).lost.first().map(|lost| lost.why.clone())
    }

    /// Takes all levels, for the end of the run or as a person lets the outputs go on.
    pub(crate) fn take_all(&self) -> Vec<Arc<Level>> {
        core::mem::take(&mut locked(&self.state).armed).into_iter().map(|armed| armed.level).collect()
    }

    /// The names of the levels the devices guard now, and why a person cannot let their outputs go on without a host.
    pub(crate) fn shown(&self) -> (Vec<String>, Option<String>) {
        let levels: Vec<_> = locked(&self.state).armed.iter().map(|armed| armed.level.clone()).collect();
        let no_leave = levels.iter().find_map(|level| level.no_leave(self.run));
        let guarded = levels.iter().filter(|level| level.not_guarded.is_none());
        (guarded.map(|level| level.name.clone()).collect(), no_leave)
    }

    /// Lets the outputs of every armed level go on without a host, as a person says; no level is armed after that. The names
    /// of the levels.
    ///
    /// # Errors
    ///
    /// Why nothing is left so, or why a device did not take it: its outputs are safe then.
    pub(crate) async fn leave(&self) -> Result<Vec<String>, String> {
        let (names, no_leave) = self.shown();
        if names.is_empty() {
            return Err("no device guards what this script switched on".to_owned());
        }
        if let Some(why) = no_leave {
            return Err(why);
        }
        locked(&self.state).is_left = true;
        for level in self.take_all() {
            let left = level.leave().await;
            left.map_err(|why| format!("`{}` did not take it: {why}", level.name))?;
        }
        Ok(names)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_has_the_name_a_script_writes() {
        let path = "devices.pw0.channel[0].output_on";
        assert_eq!(name_of(path, 3), "pw0");
        assert_eq!(name_of(path, 4), "pw0.channel");
        assert_eq!(name_of(path, 5), "pw0.channel[0]");
        assert_eq!(name_of(path, 6), "pw0.channel[0].output_on");
    }
}

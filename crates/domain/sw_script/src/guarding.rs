//! What a run holds (SCR-10): which levels of a device its calls need held, the signs of life it owes, and how the end or
//! the loss of a hold is told.

use crate::api::written_bytes;
use crate::guard::{GuardWrite, Guards, Level, Levels};
use crate::lock::locked;
use crate::safe::Safe;
use crate::table::{Found, Table};
use core::time::Duration;
use std::sync::{Arc, Mutex};
use sw_api_types::SessionTime;
use wire_weaver::by_path::{item_at, level_at};
use ww_si::Nanos;

/// The ids before those of a device's own API: the devices, the device's index, and its API in the mount.
pub(crate) const DEVICE_IDS: usize = 3;
/// Most levels a run holds at once.
const HELD_MAX: usize = 32;

/// A level that can be held, above an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Above {
    /// Its ids from the root of the app's API.
    pub(crate) ids: Vec<u32>,
    /// Whether the device takes no write there without a hold.
    pub(crate) is_required: bool,
}

/// The levels above `found` that its device lets a program hold, the outermost first; none for a command of the app.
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

/// `safe` as the device writes it, with its ids; `None` for one of the app, or whose device is gone.
fn write_of(table: &Table, safe: &Safe) -> Option<GuardWrite> {
    let found = table.find(&safe.path).filter(|found| found.command.is_of_device)?;
    let value = written_bytes(found.command, &safe.path, &safe.value).ok()?;
    Some(GuardWrite { ids: found.ids, value })
}

/// A level the run holds.
struct Held {
    level: Arc<Level>,
    /// When the next sign of life is due.
    next: SessionTime,
    /// What the device has of this run, the last written first.
    handed: Vec<GuardWrite>,
}

/// A level whose hold was lost.
#[derive(Debug, Clone)]
pub(crate) struct Lost {
    ids: Vec<u32>,
    /// The level and the reason, in words.
    pub(crate) why: String,
}

#[derive(Default)]
struct State {
    held: Vec<Held>,
    lost: Vec<Lost>,
    /// The levels the run was told of once: they have no hold.
    unguarded: Vec<String>,
    /// The value that belongs to the write on its way.
    writing: Option<Safe>,
    /// A person let the outputs go on without a host.
    is_left: bool,
}

/// The values one level is to have.
pub(crate) struct ToHand {
    pub(crate) level: Arc<Level>,
    pub(crate) values: Vec<GuardWrite>,
}

/// What a run holds.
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

    /// The levels a call of `found` needs held first: those the device requires, and the innermost one above a property of
    /// `declared`. Those held already are left out, and all once a person let the outputs go on without a host.
    pub(crate) fn wanted(&self, found: &Found<'_>, declared: &[Safe], table: &Table) -> Vec<Vec<u32>> {
        let state = locked(&self.state);
        if self.guards.is_none() || state.is_left {
            return Vec::new();
        }
        let innermost = |safe: &Safe| Some(above(&table.find(&safe.path)?).pop()?.ids);
        let mut levels = above(found);
        levels.retain(|level| {
            let is_held = state.held.iter().any(|held| held.level.ids == level.ids);
            !is_held && (level.is_required || declared.iter().any(|safe| innermost(safe).as_ref() == Some(&level.ids)))
        });
        levels.into_iter().map(|level| level.ids).collect()
    }

    /// Notes that the run holds `level` from `now` on. False when it holds too many.
    pub(crate) fn holds(&self, level: Arc<Level>, now: SessionTime) -> bool {
        let mut state = locked(&self.state);
        if state.held.len() >= HELD_MAX {
            return false;
        }
        let next = later(now, level.every());
        state.held.push(Held { level, next, handed: Vec::new() });
        true
    }

    /// Whether `name` is told for the first time as a level or a device without a hold.
    pub(crate) fn is_news(&self, name: &str) -> bool {
        let mut state = locked(&self.state);
        let is_news = !state.unguarded.iter().any(|known| known == name) && state.unguarded.len() < HELD_MAX;
        if is_news {
            state.unguarded.push(name.to_owned());
        }
        is_news
    }

    /// Notes the value that belongs to the write on its way, `None` once it is answered.
    pub(crate) fn writes(&self, safe: Option<Safe>) {
        locked(&self.state).writing = safe;
    }

    /// The levels whose values changed, each with those it is to have: the value of the write on its way, then `written`,
    /// the last written first.
    pub(crate) fn to_hand(&self, written: &[Safe], table: &Table) -> Vec<ToHand> {
        let state = locked(&self.state);
        if state.held.is_empty() {
            return Vec::new();
        }
        let writing = state.writing.iter();
        let rest = written.iter().filter(|safe| state.writing.as_ref().is_none_or(|writing| writing.path != safe.path));
        let all: Vec<GuardWrite> = writing.chain(rest).filter_map(|safe| write_of(table, safe)).collect();
        // each value goes to the innermost level held above its property
        let level_of = |write: &GuardWrite| {
            let above = state.held.iter().filter(|held| held.level.is_above(&write.ids));
            above.map(|held| held.level.ids.len()).max()
        };
        let changed = state.held.iter().filter_map(|held| {
            let is_its = |write: &&GuardWrite| held.level.is_above(&write.ids) && level_of(write) == Some(held.level.ids.len());
            let values: Vec<GuardWrite> = all.iter().filter(is_its).cloned().collect();
            (values != held.handed).then(|| ToHand { level: held.level.clone(), values })
        });
        changed.collect()
    }

    /// Notes that the device has `values` at `level`.
    pub(crate) fn has(&self, level: &Level, values: Vec<GuardWrite>) {
        let mut state = locked(&self.state);
        if let Some(held) = state.held.iter_mut().find(|held| held.level.ids == level.ids) {
            held.handed = values;
        }
    }

    /// When the next sign of life is due; `None` while nothing is held.
    pub(crate) fn due(&self) -> Option<SessionTime> {
        locked(&self.state).held.iter().map(|held| held.next).min_by_key(|at| at.raw())
    }

    /// Longest a held run may sleep between two signs of life; `None` while nothing is held.
    pub(crate) fn sleep_max(&self) -> Option<Duration> {
        locked(&self.state).held.iter().map(|held| held.level.every() / 2).min()
    }

    /// Gives the signs of life that are due at `now`, and looks whether each level is still held: those lost since the last
    /// look, each with what the device had of this run.
    pub(crate) fn signs(&self, now: SessionTime) -> Vec<(Lost, Vec<GuardWrite>)> {
        let mut state = locked(&self.state);
        let mut gone = Vec::new();
        for held in core::mem::take(&mut state.held) {
            if let Err(why) = held.level.check() {
                let why = format!("the hold on `{}` was lost: {why}", held.level.name);
                let lost = Lost { ids: held.level.ids.clone(), why };
                held.level.drop_lost();
                state.lost.push(lost.clone());
                gone.push((lost, held.handed));
                continue;
            }
            let is_due = held.next.raw() <= now.raw();
            if is_due {
                held.level.sign();
            }
            let next = if is_due { later(now, held.level.every()) } else { held.next };
            state.held.push(Held { next, ..held });
        }
        gone
    }

    /// The loss of a level above `ids`; `None` when none was lost there.
    pub(crate) fn lost_above(&self, ids: &[u32]) -> Option<String> {
        let state = locked(&self.state);
        state.lost.iter().find(|lost| ids.starts_with(&lost.ids)).map(|lost| lost.why.clone())
    }

    /// The first loss.
    pub(crate) fn loss(&self) -> Option<String> {
        locked(&self.state).lost.first().map(|lost| lost.why.clone())
    }

    /// Takes all levels, for the end of the run or as a person lets the outputs go on.
    pub(crate) fn take_all(&self) -> Vec<Arc<Level>> {
        core::mem::take(&mut locked(&self.state).held).into_iter().map(|held| held.level).collect()
    }

    /// The names of the levels held now, and why a person cannot let their outputs go on without a host.
    pub(crate) fn shown(&self) -> (Vec<String>, Option<String>) {
        let levels: Vec<_> = locked(&self.state).held.iter().map(|held| held.level.clone()).collect();
        let no_leave = levels.iter().find_map(|level| level.no_leave(self.run));
        (levels.iter().map(|level| level.name.clone()).collect(), no_leave)
    }

    /// Lets the outputs of every level held go on without a host, as a person says; no level is held after that. The names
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

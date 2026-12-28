//! The port to a device's own protection (SCR-10): a level of its API that a program holds, and what the device does
//! there once the program gives no more signs of life.
//!
//! The device decides: it may know no such protection, and refuse a hold or a value. A level is held once for all runs
//! that use it.

use crate::lock::locked;
use core::fmt;
use core::time::Duration;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use wire_weaver::call::BoxFuture;

/// A write the device does by itself: the ids of the property from the root of the app's API, and the bytes of the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardWrite {
    /// The ids.
    pub ids: Vec<u32>,
    /// The value as it goes over the wire.
    pub value: Vec<u8>,
}

/// A write the device does not keep, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedValue {
    /// Its place in the list that was handed over; `None` for one the answer had no room to name.
    // spirit-level: allow(exact-units-plain-number) a place in the Vec of the writes, used for nothing else
    pub index: Option<usize>,
    /// The device's reason.
    pub why: String,
}

/// How a hold ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardEnd {
    /// The program is done: the device writes what its API declares for that.
    Closed,
    /// The program could not do its part: the device brings the level to its safe state.
    Lost,
    /// The outputs stay as they are without a host. Only a person says so.
    Leave,
}

/// Why a level is not held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotHeld {
    /// The device knows no hold there: its firmware is older, or it is reached in a way that has none.
    Unsupported,
    /// It is refused, such as while another program has the level.
    Refused(String),
}

/// A level that was taken.
pub struct Taken {
    /// The hold.
    pub guard: Arc<dyn Guard>,
    /// What the device writes by itself when the hold ends as [GuardEnd::Closed].
    pub at_close: Vec<GuardWrite>,
    /// Why the device would refuse [GuardEnd::Leave]; `None` when a person may choose it.
    pub no_leave: Option<String>,
}

/// Takes levels of the devices.
pub trait Guards: Send + Sync {
    /// Takes the level at `ids`, counted from the root of the app's API, for as long as the device's own API says.
    fn take(&self, ids: &[u32]) -> BoxFuture<'static, Result<Taken, NotHeld>>;
}

/// One hold. Dropped before its end, it ends as [GuardEnd::Lost].
pub trait Guard: Send + Sync {
    /// How often the device wants a sign of life.
    fn every(&self) -> Duration;

    /// Gives a sign of life, without waiting for its answer.
    fn sign(&self);

    /// Whether the level is still held, as far as is known.
    ///
    /// # Errors
    ///
    /// When it was lost, and why.
    fn check(&self) -> Result<(), String>;

    /// Replaces the values the device writes, in this order, once the signs of life stop. Lists go out in the order of
    /// the calls, also when an answer is not waited for. The answer names the writes the device does not keep.
    fn values(&self, writes: Vec<GuardWrite>) -> BoxFuture<'static, Result<Vec<RefusedValue>, String>>;

    /// Ends the hold, after the values handed over before. It ends also when the answer is not waited for; a lost hold
    /// stays lost for [Self::check].
    fn end(&self, how: GuardEnd) -> BoxFuture<'static, Result<(), String>>;
}

/// A value of a run on its way to the device, with the number of the write it belongs to: a later write has a higher one.
#[derive(Debug, Clone)]
struct Handed {
    at: u64,
    write: GuardWrite,
}

/// A level that runs hold.
pub(crate) struct Level {
    /// Its ids from the root of the app's API.
    pub(crate) ids: Vec<u32>,
    /// Its path as a script writes it.
    pub(crate) name: String,
    /// What the device does when the hold ends as closed.
    pub(crate) at_close: Vec<GuardWrite>,
    guard: Arc<dyn Guard>,
    no_leave: Option<String>,
    /// The values each run handed over.
    members: Mutex<BTreeMap<u64, Vec<Handed>>>,
    /// A run could not set one of its values: the device has to.
    has_failed: AtomicBool,
    writes: Arc<AtomicU64>,
}

impl fmt::Debug for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Level").field("name", &self.name).finish_non_exhaustive()
    }
}

/// The place of the values a run could not set, beside those of the runs: the runs count from 1.
const UNSET: u64 = 0;

/// Whether a run still uses the level.
fn is_used(members: &BTreeMap<u64, Vec<Handed>>) -> bool {
    members.keys().any(|run| *run != UNSET)
}

/// `members`' values as the device writes them: the last written first, each property once.
fn merged(members: &BTreeMap<u64, Vec<Handed>>) -> Vec<GuardWrite> {
    let mut all: Vec<&Handed> = members.values().flatten().collect();
    all.sort_by_key(|handed| core::cmp::Reverse(handed.at));
    let mut writes: Vec<GuardWrite> = Vec::new();
    for Handed { write, .. } in all {
        if !writes.iter().any(|known| known.ids == write.ids) {
            writes.push(write.clone());
        }
    }
    writes
}

impl Level {
    pub(crate) fn every(&self) -> Duration {
        self.guard.every()
    }

    pub(crate) fn sign(&self) {
        self.guard.sign();
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        self.guard.check()
    }

    /// Whether `ids` lie below this level.
    pub(crate) fn is_above(&self, ids: &[u32]) -> bool {
        ids.len() > self.ids.len() && ids.starts_with(&self.ids)
    }

    /// Hands over `values` as those of `run`, the last written first; `is_new` says that the first is about to be written.
    /// Refused, the device keeps what it had of this run.
    ///
    /// # Errors
    ///
    /// The refused write and the reason, or why nothing was handed over.
    pub(crate) async fn hand(&self, run: u64, values: Vec<GuardWrite>, is_new: bool) -> Result<(), (Option<GuardWrite>, String)> {
        let (before, sent, answer) = {
            let mut members = locked(&self.members);
            let before = members.get(&run).cloned().unwrap_or_default();
            let count = values.len();
            let next = self.writes.fetch_add(u64::try_from(count).unwrap_or(u64::MAX), Ordering::Relaxed);
            let values = values.into_iter().enumerate().map(|(place, write)| {
                let known = before.iter().find(|known| known.write.ids == write.ids).map(|known| known.at);
                let fresh = next + u64::try_from(count - place).unwrap_or(0);
                let at = known.filter(|_| !(is_new && place == 0)).unwrap_or(fresh);
                Handed { at, write }
            });
            members.insert(run, values.collect());
            let sent = merged(&members);
            // sent while the list cannot change, so the device gets the lists in this order
            (before, sent.clone(), self.guard.values(sent))
        };
        let refused = match answer.await {
            Ok(refused) => refused,
            Err(why) => return Err((None, why)),
        };
        let Some(first) = refused.into_iter().next() else { return Ok(()) };
        let restored = {
            let mut members = locked(&self.members);
            members.insert(run, before);
            self.guard.values(merged(&members))
        };
        // these the device kept once
        restored.await.ok();
        Err((first.index.and_then(|index| sent.into_iter().nth(index)), first.why))
    }

    /// `run` ended; `has_failed` says that a value of it could not be set. The last run ends the hold. Whether it did.
    ///
    /// # Errors
    ///
    /// Why the end did not reach the device, which then takes the hold for lost.
    pub(crate) async fn leaves(&self, run: u64, has_failed: bool) -> Result<bool, String> {
        if has_failed {
            self.has_failed.store(true, Ordering::Release);
        }
        let (is_last, answer) = {
            let mut members = locked(&self.members);
            // values that could not be set stay with the device
            let kept = members.remove(&run).filter(|_| has_failed);
            if let Some(kept) = kept {
                members.entry(UNSET).or_default().extend(kept);
            }
            if !is_used(&members) {
                let how = if self.has_failed.load(Ordering::Acquire) {
                    GuardEnd::Lost
                } else {
                    GuardEnd::Closed
                };
                (true, self.guard.end(how))
            } else {
                let writes = self.guard.values(merged(&members));
                (false, Box::pin(async move { writes.await.map(|_kept_before| ()) }) as BoxFuture<'static, _>)
            }
        };
        answer.await.map(|()| is_last)
    }

    /// Why a person cannot let the outputs of this level go on without a host, for `run`; `None` when they can.
    pub(crate) fn no_leave(&self, run: u64) -> Option<String> {
        if let Some(why) = &self.no_leave {
            return Some(format!("the device refuses it for `{}`: {why}", self.name));
        }
        let is_shared = locked(&self.members).keys().any(|other| ![UNSET, run].contains(other));
        is_shared.then(|| format!("another script holds `{}` too", self.name))
    }

    /// Ends the hold with the outputs as they are.
    pub(crate) async fn leave(&self) -> Result<(), String> {
        let answer = self.guard.end(GuardEnd::Leave);
        answer.await
    }

    /// Lets the lost hold go, so that the level can be used again.
    pub(crate) fn drop_lost(&self) {
        // the device ended it already: its answer says nothing new
        drop(self.guard.end(GuardEnd::Lost));
    }
}

/// The levels held now, for all runs of the app.
#[derive(Default, Clone)]
pub(crate) struct Levels {
    held: Arc<Mutex<Vec<Weak<Level>>>>,
    writes: Arc<AtomicU64>,
}

impl Levels {
    /// The level at `ids` for `run`: the one held already, else a new hold from `guards`.
    ///
    /// # Errors
    ///
    /// Why it is not held.
    pub(crate) async fn take(&self, guards: &dyn Guards, (ids, name): (&[u32], String), run: u64) -> Result<Arc<Level>, NotHeld> {
        if let Some(level) = self.join(ids, run) {
            return Ok(level);
        }
        match guards.take(ids).await {
            Ok(Taken { guard, at_close, no_leave }) => {
                let level = Arc::new(Level {
                    ids: ids.to_vec(),
                    name,
                    at_close,
                    guard,
                    no_leave,
                    members: Mutex::new(BTreeMap::from([(run, Vec::new())])),
                    has_failed: AtomicBool::new(false),
                    writes: self.writes.clone(),
                });
                let mut held = locked(&self.held);
                held.retain(|level| level.strong_count() > 0);
                held.push(Arc::downgrade(&level));
                Ok(level)
            }
            // another run took it at the same time
            Err(error) => self.join(ids, run).ok_or(error),
        }
    }

    /// The level at `ids` when it is held and other runs still use it, now with `run` among them.
    fn join(&self, ids: &[u32], run: u64) -> Option<Arc<Level>> {
        let held: Vec<_> = locked(&self.held).iter().filter_map(Weak::upgrade).collect();
        held.into_iter().find(|level| {
            if level.ids != ids || level.check().is_err() {
                return false;
            }
            let mut members = locked(&level.members);
            // one without a run ends now
            let is_open = is_used(&members);
            if is_open {
                members.entry(run).or_default();
            }
            is_open
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use futures_lite::future::block_on;

    /// A device that notes what it is told, and refuses the values of one property.
    #[derive(Default)]
    pub(crate) struct Fake {
        pub(crate) lists: Mutex<Vec<Vec<GuardWrite>>>,
        pub(crate) ends: Mutex<Vec<GuardEnd>>,
        pub(crate) lost: Mutex<Option<String>>,
        pub(crate) refuses: Option<u32>,
        pub(crate) signs: AtomicU64,
    }

    impl Guard for Arc<Fake> {
        fn every(&self) -> Duration {
            Duration::from_millis(500)
        }

        fn sign(&self) {
            self.signs.fetch_add(1, Ordering::Relaxed);
        }

        fn check(&self) -> Result<(), String> {
            locked(&self.lost).clone().map_or(Ok(()), Err)
        }

        fn values(&self, writes: Vec<GuardWrite>) -> BoxFuture<'static, Result<Vec<RefusedValue>, String>> {
            let refused = writes.iter().position(|write| write.ids.last().copied() == self.refuses);
            locked(&self.lists).push(writes);
            let refused = refused.map(|index| RefusedValue { index: Some(index), why: "too high".to_owned() });
            Box::pin(core::future::ready(Ok(refused.into_iter().collect())))
        }

        fn end(&self, how: GuardEnd) -> BoxFuture<'static, Result<(), String>> {
            locked(&self.ends).push(how);
            Box::pin(core::future::ready(Ok(())))
        }
    }

    impl Guards for Arc<Fake> {
        fn take(&self, _ids: &[u32]) -> BoxFuture<'static, Result<Taken, NotHeld>> {
            let taken = Taken {
                guard: Arc::new(self.clone()),
                at_close: Vec::new(),
                no_leave: None,
            };
            Box::pin(core::future::ready(Ok(taken)))
        }
    }

    fn write(id: u32) -> GuardWrite {
        GuardWrite { ids: vec![9, 0, id], value: vec![0] }
    }

    fn last(fake: &Fake) -> Vec<u32> {
        let lists = locked(&fake.lists);
        lists.last().expect("a list").iter().map(|write| write.ids[2]).collect()
    }

    fn take(levels: &Levels, fake: &Arc<Fake>, run: u64) -> Arc<Level> {
        block_on(levels.take(fake, (&[9, 0], "pw0.channel[0]".to_owned()), run)).expect("held")
    }

    #[test]
    fn two_runs_share_a_hold_and_the_last_written_goes_first() {
        let (levels, fake) = (Levels::default(), Arc::new(Fake::default()));
        let first = take(&levels, &fake, 1);
        let second = take(&levels, &fake, 2);
        assert!(Arc::ptr_eq(&first, &second), "one hold");
        block_on(first.hand(1, vec![write(3)], true)).expect("kept");
        block_on(second.hand(2, vec![write(4)], true)).expect("kept");
        assert_eq!(last(&fake), [4, 3]);
        block_on(first.hand(1, vec![write(5), write(3)], true)).expect("kept");
        assert_eq!(last(&fake), [5, 4, 3], "`3` was not written again");
        assert!(second.no_leave(2).is_some_and(|why| why.contains("another script")));
        assert_eq!(block_on(first.leaves(1, false)), Ok(false), "the other goes on");
        assert_eq!(last(&fake), [4]);
        assert_eq!(second.no_leave(2), None);
        assert_eq!(block_on(second.leaves(2, false)), Ok(true));
        assert_eq!(*locked(&fake.ends), [GuardEnd::Closed]);
    }

    #[test]
    fn a_refused_value_leaves_those_before() {
        let fake = Arc::new(Fake { refuses: Some(7), ..Fake::default() });
        let level = take(&Levels::default(), &fake, 1);
        block_on(level.hand(1, vec![write(3)], true)).expect("kept");
        let refused = block_on(level.hand(1, vec![write(7), write(3)], true)).expect_err("refused");
        assert_eq!(refused, (Some(write(7)), "too high".to_owned()));
        assert_eq!(last(&fake), [3], "the device has the value of before");
    }

    #[test]
    fn a_value_that_could_not_be_set_is_left_to_the_device() {
        let (levels, fake) = (Levels::default(), Arc::new(Fake::default()));
        let first = take(&levels, &fake, 1);
        let second = take(&levels, &fake, 2);
        block_on(first.hand(1, vec![write(3)], true)).expect("kept");
        block_on(first.leaves(1, true)).expect("told");
        assert_eq!(last(&fake), [3], "it stays with the hold");
        block_on(second.leaves(2, false)).expect("told");
        assert_eq!(*locked(&fake.ends), [GuardEnd::Lost], "the device writes it");
    }

    #[test]
    fn a_lost_level_is_taken_anew() {
        let (levels, fake) = (Levels::default(), Arc::new(Fake::default()));
        let first = take(&levels, &fake, 1);
        *locked(&fake.lost) = Some("no sign of life".to_owned());
        let second = take(&levels, &fake, 2);
        assert!(!Arc::ptr_eq(&first, &second));
    }
}

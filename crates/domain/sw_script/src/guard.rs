//! The port to a device's own protection (SCR-10): a level of its API that a program arms, and what the device does there
//! once the program pings no more.
//!
//! The device decides: it may let nobody arm it, and refuse. It writes only what its own API declares; the closing values of
//! a script are the app's to write. A level is armed once for all runs that use it.

use crate::lock::locked;
use core::fmt;
use core::time::Duration;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use wire_weaver::call::BoxFuture;

/// What a device writes to a property by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnValue {
    /// Nothing.
    Nothing,
    /// This value, as it goes over the wire.
    Value(Vec<u8>),
    /// A value that only the device knows, and why.
    NotKnown(String),
}

/// What the API of a device declares for a property below a level that a program arms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnValues {
    /// The level whose end sets it, ids from the root of the app's API.
    pub level: Vec<u32>,
    /// What the device writes when the program is lost.
    pub at_loss: OwnValue,
    /// What it writes when the program is done.
    pub at_close: OwnValue,
}

/// The end of an arming that the app did not ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardLost {
    /// Why it ended.
    pub why: String,
    /// The device sets its safe values by itself, as far as is known.
    pub is_safe: bool,
}

/// How an arming ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardEnd {
    /// The program is done: the device writes what its API declares for that.
    Closed,
    /// The program could not do its part: the device brings the level to its safe state.
    Lost,
    /// The outputs stay as they are without a host. Only a person says so.
    Leave,
}

/// Why a level is not armed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotArmed {
    /// The device guards nothing there, and why: its firmware lets no program arm the level, a person set it to go on
    /// without a host, or it is reached in a way that arms nothing.
    Unguarded(String),
    /// It is refused, such as while another program has the level.
    Refused(String),
}

/// A level that was armed.
pub struct Taken {
    /// The arming.
    pub guard: Arc<dyn Guard>,
    /// Why nobody may count on the device to set the outputs, although the level is armed; `None` when it does.
    pub not_guarded: Option<String>,
    /// Why the device would refuse [GuardEnd::Leave]; `None` when a person may choose it.
    pub no_leave: Option<String>,
}

/// Arms levels of the devices.
pub trait Guards: Send + Sync {
    /// Arms the level at `ids`, counted from the root of the app's API, for as long as the device's own API says.
    fn take(&self, ids: &[u32]) -> BoxFuture<'static, Result<Taken, NotArmed>>;

    /// What the device sets the property at `ids` to by itself, as its API declares it. Asks the device nothing.
    ///
    /// # Errors
    ///
    /// Why the device sets nothing there: no program can arm a level above it.
    fn own_values(&self, ids: &[u32]) -> Result<OwnValues, String>;
}

/// One arming. Dropped before its end, it ends as [GuardEnd::Lost].
pub trait Guard: Send + Sync {
    /// How often the device wants a ping.
    fn every(&self) -> Duration;

    /// Pings the device, without waiting for its answer.
    fn ping(&self);

    /// Whether the level is still armed, as far as is known.
    ///
    /// # Errors
    ///
    /// When it was lost, and why.
    fn check(&self) -> Result<(), GuardLost>;

    /// Ends the arming. It ends also when the answer is not waited for; a lost one stays lost for [Self::check].
    fn end(&self, how: GuardEnd) -> BoxFuture<'static, Result<(), String>>;
}

/// A level that runs armed.
pub(crate) struct Level {
    /// Its ids from the root of the app's API.
    pub(crate) ids: Vec<u32>,
    /// Its path as a script writes it.
    pub(crate) name: String,
    /// Why nobody may count on the device there.
    pub(crate) not_guarded: Option<String>,
    guard: Arc<dyn Guard>,
    no_leave: Option<String>,
    /// The runs that use it.
    members: Mutex<BTreeSet<u64>>,
    /// A run could not set one of its values: the device has to.
    has_failed: AtomicBool,
}

impl fmt::Debug for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Level").field("name", &self.name).finish_non_exhaustive()
    }
}

impl Level {
    pub(crate) fn every(&self) -> Duration {
        self.guard.every()
    }

    pub(crate) fn ping(&self) {
        self.guard.ping();
    }

    pub(crate) fn check(&self) -> Result<(), GuardLost> {
        self.guard.check()
    }

    /// Whether `ids` lie below this level.
    pub(crate) fn is_above(&self, ids: &[u32]) -> bool {
        ids.len() > self.ids.len() && ids.starts_with(&self.ids)
    }

    /// `run` ended; `has_failed` says that a value of it could not be set. The last run ends the arming. Whether it did.
    ///
    /// # Errors
    ///
    /// Why the end did not reach the device, which then takes the app for lost.
    pub(crate) async fn leaves(&self, run: u64, has_failed: bool) -> Result<bool, String> {
        if has_failed {
            self.has_failed.store(true, Ordering::Release);
        }
        let answer = {
            let mut members = locked(&self.members);
            members.remove(&run);
            if !members.is_empty() {
                return Ok(false);
            }
            // a value that could not be set is the device's to set
            let how = if self.has_failed.load(Ordering::Acquire) {
                GuardEnd::Lost
            } else {
                GuardEnd::Closed
            };
            // sent while no run can join
            self.guard.end(how)
        };
        answer.await.map(|()| true)
    }

    /// Why a person cannot let the outputs of this level go on without a host, for `run`; `None` when they can.
    pub(crate) fn no_leave(&self, run: u64) -> Option<String> {
        if let Some(why) = &self.no_leave {
            return Some(format!("the device refuses it for `{}`: {why}", self.name));
        }
        let is_shared = locked(&self.members).iter().any(|other| *other != run);
        is_shared.then(|| format!("another script armed `{}` too", self.name))
    }

    /// Ends the arming with the outputs as they are.
    pub(crate) async fn leave(&self) -> Result<(), String> {
        let answer = self.guard.end(GuardEnd::Leave);
        answer.await
    }

    /// Lets the lost arming go, so that the level can be used again.
    pub(crate) fn drop_lost(&self) {
        // the device ended it already: its answer says nothing new
        drop(self.guard.end(GuardEnd::Lost));
    }
}

/// The levels armed now, for all runs of the app.
#[derive(Default, Clone)]
pub(crate) struct Levels {
    armed: Arc<Mutex<Vec<Weak<Level>>>>,
}

impl Levels {
    /// The level at `ids` for `run`: the one armed already, else `guards` arms it.
    ///
    /// # Errors
    ///
    /// Why it is not armed.
    pub(crate) async fn take(&self, guards: &dyn Guards, (ids, name): (&[u32], String), run: u64) -> Result<Arc<Level>, NotArmed> {
        if let Some(level) = self.join(ids, run) {
            return Ok(level);
        }
        match guards.take(ids).await {
            Ok(Taken { guard, not_guarded, no_leave }) => {
                let level = Arc::new(Level {
                    ids: ids.to_vec(),
                    name,
                    not_guarded,
                    guard,
                    no_leave,
                    members: Mutex::new(BTreeSet::from([run])),
                    has_failed: AtomicBool::new(false),
                });
                let mut armed = locked(&self.armed);
                armed.retain(|level| level.strong_count() > 0);
                armed.push(Arc::downgrade(&level));
                Ok(level)
            }
            // another run armed it at the same time
            Err(error) => self.join(ids, run).ok_or(error),
        }
    }

    /// The level at `ids` when it is armed and other runs still use it, now with `run` among them.
    fn join(&self, ids: &[u32], run: u64) -> Option<Arc<Level>> {
        let armed: Vec<_> = locked(&self.armed).iter().filter_map(Weak::upgrade).collect();
        armed.into_iter().find(|level| {
            if level.ids != ids || level.check().is_err() {
                return false;
            }
            let mut members = locked(&level.members);
            // one without a run ends now
            let is_open = !members.is_empty();
            if is_open {
                members.insert(run);
            }
            is_open
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use futures_lite::future::block_on;
    use std::sync::atomic::AtomicU64;

    /// A device that notes what it is told.
    #[derive(Default)]
    pub(crate) struct Fake {
        pub(crate) ends: Mutex<Vec<GuardEnd>>,
        pub(crate) lost: Mutex<Option<GuardLost>>,
        pub(crate) pings: AtomicU64,
    }

    impl Guard for Arc<Fake> {
        fn every(&self) -> Duration {
            Duration::from_millis(500)
        }

        fn ping(&self) {
            self.pings.fetch_add(1, Ordering::Relaxed);
        }

        fn check(&self) -> Result<(), GuardLost> {
            locked(&self.lost).clone().map_or(Ok(()), Err)
        }

        fn end(&self, how: GuardEnd) -> BoxFuture<'static, Result<(), String>> {
            locked(&self.ends).push(how);
            Box::pin(core::future::ready(Ok(())))
        }
    }

    impl Guards for Arc<Fake> {
        fn take(&self, _ids: &[u32]) -> BoxFuture<'static, Result<Taken, NotArmed>> {
            let taken = Taken { guard: Arc::new(self.clone()), not_guarded: None, no_leave: None };
            Box::pin(core::future::ready(Ok(taken)))
        }

        fn own_values(&self, _ids: &[u32]) -> Result<OwnValues, String> {
            Err("it declares nothing".to_owned())
        }
    }

    fn take(levels: &Levels, fake: &Arc<Fake>, run: u64) -> Arc<Level> {
        block_on(levels.take(fake, (&[9, 0], "pw0.channel[0]".to_owned()), run)).expect("armed")
    }

    #[test]
    fn two_runs_share_an_arming_and_the_last_one_ends_it() {
        let (levels, fake) = (Levels::default(), Arc::new(Fake::default()));
        let first = take(&levels, &fake, 1);
        let second = take(&levels, &fake, 2);
        assert!(Arc::ptr_eq(&first, &second), "one arming");
        assert!(second.no_leave(2).is_some_and(|why| why.contains("another script")));
        assert_eq!(block_on(first.leaves(1, false)), Ok(false), "the other goes on");
        assert!(locked(&fake.ends).is_empty(), "it is armed still");
        assert_eq!(second.no_leave(2), None);
        assert_eq!(block_on(second.leaves(2, false)), Ok(true));
        assert_eq!(*locked(&fake.ends), [GuardEnd::Closed]);
    }

    #[test]
    fn a_value_that_could_not_be_set_is_left_to_the_device() {
        let (levels, fake) = (Levels::default(), Arc::new(Fake::default()));
        let first = take(&levels, &fake, 1);
        let second = take(&levels, &fake, 2);
        block_on(first.leaves(1, true)).expect("told");
        assert!(locked(&fake.ends).is_empty(), "the other script goes on");
        block_on(second.leaves(2, false)).expect("told");
        assert_eq!(*locked(&fake.ends), [GuardEnd::Lost], "the device sets its safe values");
    }

    #[test]
    fn a_lost_level_is_armed_anew() {
        let (levels, fake) = (Levels::default(), Arc::new(Fake::default()));
        let first = take(&levels, &fake, 1);
        *locked(&fake.lost) = Some(GuardLost { why: "no ping".to_owned(), is_safe: true });
        let second = take(&levels, &fake, 2);
        assert!(!Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn a_level_whose_last_run_ended_is_armed_anew() {
        let (levels, fake) = (Levels::default(), Arc::new(Fake::default()));
        let first = take(&levels, &fake, 1);
        block_on(first.leaves(1, false)).expect("told");
        assert!(!Arc::ptr_eq(&first, &take(&levels, &fake, 2)), "the first arming is over");
    }
}

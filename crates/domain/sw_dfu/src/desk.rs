//! What a session knows of the latest release, and the devices it updates.
//!
//! One update runs at a time: [Desk::begin] gives the [Turn] of the devices in their order, and the desk is free again
//! once that is dropped, however it ended.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_firmware_api::{UPDATE_DEVICES_MAX, UpdateId};
use wire_weaver::call::Source;

use crate::{Cause, Failure, FirmwareUpdater, Flash, Progress, Release, Run, Stage, Step, version_text};

/// Most devices whose serial is remembered since an update of them failed.
const LEFT_MAX: usize = 2 * UPDATE_DEVICES_MAX;

/// What is known of the latest release.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Latest {
    /// Nobody looked it up yet.
    #[default]
    Unasked,
    /// It is being looked up.
    Asked,
    /// It is this one.
    Found(Release),
    /// It could not be looked up, for this reason.
    Unknown(String),
}

/// A device to update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Its role.
    pub role: String,
    /// Its serial number.
    pub serial: String,
}

/// A device of an update, and how far it is.
#[derive(Debug, Clone)]
pub struct Listed {
    /// The device.
    pub target: Target,
    /// The version it gets, as text.
    pub version: String,
    /// How far it is.
    pub run: Run,
}

#[derive(Default)]
struct State {
    updater: Option<Arc<dyn FirmwareUpdater>>,
    latest: Latest,
    is_updating: bool,
    /// The last update.
    last: Option<UpdateId>,
    updates: Vec<Listed>,
    /// The serial of each role whose update failed: the device may wait in its bootloader, where it has no role.
    left: BTreeMap<String, String>,
}

/// The updates of a session.
#[derive(Default)]
pub struct Desk(Mutex<State>);

/// The devices of an update, one after another. The desk is busy until this is dropped.
pub struct Turn {
    desk: Arc<Desk>,
    id: UpdateId,
    listed: Vec<Listed>,
    release: Release,
}

impl Desk {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Updates through `updater` from now on.
    pub fn use_updater(&self, updater: Arc<dyn FirmwareUpdater>) {
        self.state().updater = Some(updater);
    }

    /// What updates the devices; `None` in a session that cannot.
    pub fn updater(&self) -> Option<Arc<dyn FirmwareUpdater>> {
        self.state().updater.clone()
    }

    /// What is known of the latest release.
    pub fn latest(&self) -> Latest {
        self.state().latest.clone()
    }

    /// Notes that the latest release is being looked up; whether it was not already.
    pub fn look(&self) -> bool {
        let mut state = self.state();
        let is_new = state.latest != Latest::Asked;
        state.latest = Latest::Asked;
        is_new
    }

    /// Takes what a look at the latest release found.
    pub fn looked(&self, found: Result<Release, Source>) {
        self.state().latest = match found {
            Ok(release) => Latest::Found(release.clipped()),
            Err(why) => Latest::Unknown(why.to_string()),
        };
    }

    /// Whether an update runs.
    pub fn is_updating(&self) -> bool {
        self.state().is_updating
    }

    /// The number of the last update; `None` before the first.
    pub fn last(&self) -> Option<UpdateId> {
        self.state().last
    }

    /// The devices of the last update in their order, also after it ended.
    pub fn updates(&self) -> Vec<Listed> {
        self.state().updates.clone()
    }

    /// The device that was `role` until its update broke, while it waits in its bootloader.
    pub fn waiting(&self, role: &str) -> Option<Target> {
        let state = self.state();
        let serial = state.left.get(role)?.clone();
        state.updater.as_ref()?.waiting(&serial)?;
        Some(Target { role: role.to_owned(), serial })
    }

    /// Begins the update of `targets` to `release`; `None` while another one runs.
    pub fn begin(self: &Arc<Self>, targets: Vec<Target>, release: Release) -> Option<Turn> {
        let mut state = self.state();
        if state.is_updating {
            return None;
        }
        let version = version_text(&release.version);
        let listed = targets.into_iter().map(|target| Listed { target, version: version.clone(), run: Run::default() });
        state.updates = listed.collect();
        state.is_updating = true;
        // after four billion updates the numbers begin again
        let id = UpdateId(state.last.map_or(0, |last| last.0).wrapping_add(1));
        state.last = Some(id);
        Some(Turn { desk: self.clone(), id, listed: state.updates.clone(), release })
    }

    /// Remembers which device `target` was, or forgets it once `is_left` is false.
    fn leave(&self, target: &Target, is_left: bool) {
        let mut state = self.state();
        if !is_left {
            state.left.remove(&target.role);
        } else if state.left.len() < LEFT_MAX || state.left.contains_key(&target.role) {
            state.left.insert(target.role.clone(), target.serial.clone());
        }
    }
}

impl core::fmt::Debug for Desk {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Desk").field("is_updating", &self.is_updating()).finish_non_exhaustive()
    }
}

impl Turn {
    /// Its number.
    pub fn id(&self) -> UpdateId {
        self.id
    }

    /// The devices in their order.
    pub fn listed(&self) -> &[Listed] {
        &self.listed
    }

    /// The release they get.
    pub fn release(&self) -> &Release {
        &self.release
    }

    /// Updates one of its devices, which the session let go.
    ///
    /// # Errors
    ///
    /// The step that failed and why: the devices after it are not updated.
    pub async fn update(&self, updater: &dyn FirmwareUpdater, listed: &Listed) -> Result<(), Failure> {
        let updated = crate::update(updater, &listed.target.serial, &self.release, &listed.run).await;
        self.desk.leave(&listed.target, updated.is_err());
        updated.map(drop)
    }

    /// Notes that the update of `listed` stopped before it began, for `why`.
    pub fn refuse(&self, listed: &Listed, why: Source) -> Failure {
        let failure = Failure {
            step: Step::Check,
            cause: Cause::Updater(why),
            before: Flash::Untouched,
        };
        listed.run.enter(Stage::Failed(failure.stopped()));
        failure
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        for listed in &self.listed {
            let Progress { stage, .. } = listed.run.now();
            match stage {
                Stage::Waiting => listed.run.enter(Stage::NotStarted),
                // The work ended in the middle of a step, as when it panicked.
                Stage::At(step) => {
                    let cause = Cause::Updater("The app stopped the update.".into());
                    listed.run.enter(Stage::Failed(Failure { step, cause, before: Flash::Untouched }.stopped()));
                }
                Stage::Done(_) | Stage::Failed(_) | Stage::NotStarted => {}
            }
        }
        self.desk.state().is_updating = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::future::block_on;
    use std::sync::atomic::{AtomicBool, Ordering};
    use wire_weaver::call::BoxFuture;
    use ww_firmware_info::VersionOwned;

    /// Breaks the write of the device `B` once.
    #[derive(Default)]
    struct Fake {
        is_broken: AtomicBool,
    }

    impl FirmwareUpdater for Fake {
        fn latest(&self) -> BoxFuture<'_, Result<Release, Source>> {
            Box::pin(async { Ok(release()) })
        }

        fn waiting(&self, serial: &str) -> Option<Flash> {
            (serial == "B" && self.is_broken.load(Ordering::Relaxed)).then_some(Flash::Partial)
        }

        fn update<'a>(&'a self, serial: &'a str, release: &'a Release, run: Run) -> BoxFuture<'a, Result<VersionOwned, Cause>> {
            Box::pin(async move {
                run.at(Step::Write);
                if serial == "B" && !self.is_broken.fetch_not(Ordering::Relaxed) {
                    return Err(Cause::Updater("The USB cable was pulled.".into()));
                }
                Ok(release.version.clone())
            })
        }
    }

    fn release() -> Release {
        Release {
            version: VersionOwned::new(0, 25, 0),
            published: String::new(),
            notes: Vec::new(),
            takes: None,
        }
    }

    fn target(name: &str) -> Target {
        Target { role: name.to_lowercase(), serial: name.to_owned() }
    }

    fn stages(desk: &Desk) -> Vec<Stage> {
        desk.updates().iter().map(|listed| listed.run.now().stage).collect()
    }

    /// Runs `turn` as a session does: the first failure ends it.
    fn run(turn: &Turn, updater: &Fake) -> Option<Failure> {
        turn.listed().iter().find_map(|listed| block_on(turn.update(updater, listed)).err())
    }

    #[test]
    fn the_first_failure_leaves_the_rest_not_started() {
        let (desk, fake) = (Arc::new(Desk::default()), Arc::new(Fake::default()));
        desk.use_updater(fake.clone());
        let turn = desk.begin(["A", "B", "C"].map(target).to_vec(), release()).expect("the desk is free");
        assert!(desk.begin(vec![target("D")], release()).is_none(), "one update at a time");
        let failure = run(&turn, &fake).expect("B breaks");
        assert_eq!(failure.flash(), Flash::Partial);
        assert_eq!(desk.last(), Some(turn.id()));
        drop(turn);
        assert!(!desk.is_updating());
        assert_eq!(
            stages(&desk),
            [
                Stage::Done("0.25.0".to_owned()),
                Stage::Failed(failure.stopped()),
                Stage::NotStarted
            ]
        );
        assert_eq!(desk.waiting("b"), Some(target("B")), "the serial of the device in its bootloader is known");
        assert_eq!(desk.waiting("c"), None);
        let turn = desk.begin(vec![target("B")], release()).expect("the desk is free again");
        assert_eq!(turn.id(), UpdateId(2));
        assert!(run(&turn, &fake).is_none(), "the second try finishes it");
        assert_eq!(desk.waiting("b"), None);
    }

    #[test]
    fn work_that_ends_in_a_step_is_told_as_a_failure() {
        let desk = Arc::new(Desk::default());
        let turn = desk.begin(vec![target("A")], release()).expect("the desk is free");
        turn.listed()[0].run.at(Step::Write);
        drop(turn);
        assert!(matches!(&stages(&desk)[..], [Stage::Failed(stopped)] if stopped.flash == Flash::Partial));
    }

    #[test]
    fn the_latest_release_is_looked_up_once_at_a_time() {
        let desk = Desk::default();
        assert_eq!(desk.latest(), Latest::Unasked);
        assert!(desk.look());
        assert!(!desk.look(), "it is being looked up");
        desk.looked(Err("no network".into()));
        assert_eq!(desk.latest(), Latest::Unknown("no network".to_owned()));
        assert!(desk.look());
        desk.looked(Ok(release()));
        assert_eq!(desk.latest(), Latest::Found(release()));
    }
}

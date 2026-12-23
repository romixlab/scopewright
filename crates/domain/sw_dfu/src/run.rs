//! The four steps of an update, for one device and for several.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_tree::typed::Device;
use wire_weaver::call::{BoxFuture, CallError};
use ww_dfu::{BootTarget, Error as DfuError};
use ww_firmware_info::VersionOwned;
use ww_si::prefix::Kibi;
use ww_si::{Bytes, Rounding};

use crate::{Cause, Failure, FirmwareUpdater, Flash, Refusal, Release, Step};

/// Asks a device to restart into its bootloader.
type Restart = Box<dyn FnOnce() -> BoxFuture<'static, Result<(), CallError<Refusal>>> + Send>;

/// Where an update stands.
#[derive(Debug, Clone, Default)]
pub enum Stage {
    /// It has not started.
    #[default]
    Waiting,
    /// This step is under way.
    At(Step),
    /// The device told that it runs this version.
    Done(VersionOwned),
    /// It stopped.
    Failed(Arc<Failure>),
}

/// How far an update is.
#[derive(Debug, Clone, Default)]
pub struct Progress {
    /// Where it stands.
    pub stage: Stage,
    /// How much of the image is in the flash.
    pub written: Bytes<u32>,
    /// The size of the image, known after the check.
    pub size: Option<Bytes<u32>>,
}

impl Progress {
    /// The share of the image that is in the flash, 0 to 1; `None` before the size is known.
    pub fn share(&self) -> Option<f32> {
        let size = self.size.filter(|size| size.get() > 0)?;
        Some(self.written.get() as f32 / size.get() as f32)
    }

    /// How much of the image is in the flash, as text: `90 of 214 KiB`, and `214 KiB` before and after the write.
    /// `None` before the size is known.
    pub fn written_text(&self) -> Option<String> {
        let kib = |bytes: Bytes<u32>| bytes.to_rounded::<Kibi, u32>(Rounding::NearestEven).map(|size| size.get());
        let size = self.size?;
        let all = kib(size)?;
        if self.written.get() == 0 || self.written == size {
            return Some(format!("{all} KiB"));
        }
        Some(format!("{} of {all} KiB", kib(self.written)?))
    }
}

/// The progress of one update, shared by who runs it and who shows it.
#[derive(Debug, Clone, Default)]
pub struct Run(Arc<Mutex<Progress>>);

impl Run {
    /// How far the update is now.
    pub fn now(&self) -> Progress {
        self.progress().clone()
    }

    fn progress(&self) -> MutexGuard<'_, Progress> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn enter(&self, stage: Stage) {
        self.progress().stage = stage;
    }
}

/// A device to update.
pub struct Target {
    role: String,
    /// `None` for a device that is in its bootloader already.
    restart: Option<Restart>,
}

impl Target {
    /// The device `device`. Its restart goes through the gate of the session, as every call to a device does.
    pub fn of(device: Device) -> Self {
        let role = device.role().to_owned();
        Self::new(role, move || {
            Box::pin(async move {
                let asked = device.ask::<_, (), DfuError>("device.boot.reboot", &BootTarget::Updater).await;
                asked.map_err(|refused| refused.map_api(Refusal))
            })
        })
    }

    /// The device of `role`, which `restart` asks to restart into its bootloader.
    pub fn new(
        role: impl Into<String>,
        restart: impl FnOnce() -> BoxFuture<'static, Result<(), CallError<Refusal>>> + Send + 'static,
    ) -> Self {
        Self { role: role.into(), restart: Some(Box::new(restart)) }
    }

    /// The device that was `role` until its update broke in the write: it waits in its bootloader and is asked nothing.
    pub fn in_bootloader(role: impl Into<String>) -> Self {
        Self { role: role.into(), restart: None }
    }
}

/// Takes `target` to `release` through the four steps, told in `run`; answers the version the device told.
///
/// # Errors
///
/// The step that failed and why; [Failure::flash] says what is in the flash.
pub async fn update(updater: &dyn FirmwareUpdater, target: Target, release: &Release, run: &Run) -> Result<VersionOwned, Arc<Failure>> {
    let Target { role, restart } = target;
    let before = if restart.is_some() { Flash::Untouched } else { Flash::Partial };
    *run.progress() = Progress::default();
    match steps(updater, (&role, restart), release, run).await {
        Ok(version) => {
            run.enter(Stage::Done(version.clone()));
            Ok(version)
        }
        Err((step, cause)) => {
            let failure = Arc::new(Failure { role, step, cause, before });
            run.enter(Stage::Failed(failure.clone()));
            Err(failure)
        }
    }
}

/// Takes `targets` to `release` one after another, each told in its own [Run]. The first failure stops the rest: they
/// stay at [Stage::Waiting] with their old firmware.
///
/// # Errors
///
/// The first failure; its `role` says which device.
pub async fn update_all(updater: &dyn FirmwareUpdater, targets: Vec<(Target, Run)>, release: &Release) -> Result<(), Arc<Failure>> {
    for (target, run) in targets {
        update(updater, target, release, &run).await?;
    }
    Ok(())
}

/// The steps themselves; a failure comes with its step.
async fn steps(
    updater: &dyn FirmwareUpdater,
    (role, restart): (&str, Option<Restart>),
    release: &Release,
    run: &Run,
) -> Result<VersionOwned, (Step, Cause)> {
    run.enter(Stage::At(Step::Check));
    let size = updater.check(role, release).await.map_err(|cause| (Step::Check, cause))?;
    run.progress().size = Some(size);

    run.enter(Stage::At(Step::Restart));
    if let Some(restart) = restart {
        restart().await.map_err(|refused| (Step::Restart, Cause::Restart(refused)))?;
    }
    updater.restarted(role).await.map_err(|cause| (Step::Restart, cause))?;

    run.enter(Stage::At(Step::Write));
    let written = |written| run.progress().written = written;
    updater.write(role, release, &written).await.map_err(|cause| (Step::Write, cause))?;

    run.enter(Stage::At(Step::Back));
    let told = updater.back(role).await.map_err(|cause| (Step::Back, cause))?;
    if told == release.version {
        Ok(told)
    } else {
        Err((Step::Back, Cause::OtherVersion { wanted: release.version.clone(), told }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::future::{block_on, pending, poll_once};
    use std::pin::pin;
    use wire_weaver::call::Source;

    const SIZE: Bytes<u32> = Bytes::new(214 * 1024);
    const HALF: Bytes<u32> = Bytes::new(107 * 1024);

    /// What goes wrong in the fake.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Wrong {
        Nothing,
        Sum,
        WriteStalls,
        WriteBreaks,
        OldVersion,
    }

    struct Fake {
        wrong: Wrong,
        /// The device it goes wrong with.
        role: &'static str,
        log: Arc<Mutex<Vec<String>>>,
    }

    impl Fake {
        fn new(wrong: Wrong) -> Self {
            Self { wrong, role: "b", log: Arc::default() }
        }

        fn said(&self) -> Vec<String> {
            self.log.lock().expect("no test panicked with it").clone()
        }

        /// Notes the step and says whether `wrong` happens in it.
        fn is_wrong(&self, step: &str, role: &str, wrong: Wrong) -> bool {
            self.log.lock().expect("no test panicked with it").push(format!("{role} {step}"));
            self.wrong == wrong && self.role == role
        }

        fn target(&self, role: &'static str) -> Target {
            let log = self.log.clone();
            Target::new(role, move || {
                log.lock().expect("no test panicked with it").push(format!("{role} asked"));
                Box::pin(async { Ok(()) })
            })
        }
    }

    impl FirmwareUpdater for Fake {
        fn latest(&self) -> BoxFuture<'_, Result<Release, Source>> {
            Box::pin(async { Ok(release()) })
        }

        fn check<'a>(&'a self, role: &'a str, _release: &'a Release) -> BoxFuture<'a, Result<Bytes<u32>, Cause>> {
            let differs = self.is_wrong("check", role, Wrong::Sum);
            Box::pin(async move { if differs { Err(Cause::SumDiffers) } else { Ok(SIZE) } })
        }

        fn restarted<'a>(&'a self, role: &'a str) -> BoxFuture<'a, Result<(), Cause>> {
            self.is_wrong("restarted", role, Wrong::Nothing);
            Box::pin(async { Ok(()) })
        }

        fn write<'a>(
            &'a self,
            role: &'a str,
            _release: &'a Release,
            written: &'a (dyn Fn(Bytes<u32>) + Send + Sync),
        ) -> BoxFuture<'a, Result<(), Cause>> {
            let breaks = self.is_wrong("write", role, Wrong::WriteBreaks);
            let stalls = self.wrong == Wrong::WriteStalls;
            Box::pin(async move {
                written(HALF);
                if stalls {
                    pending::<()>().await;
                }
                if breaks {
                    return Err(Cause::Updater("The USB cable was pulled.".into()));
                }
                written(SIZE);
                Ok(())
            })
        }

        fn back<'a>(&'a self, role: &'a str) -> BoxFuture<'a, Result<VersionOwned, Cause>> {
            let is_old = self.is_wrong("back", role, Wrong::OldVersion);
            Box::pin(async move { Ok(VersionOwned::new(0, if is_old { 24 } else { 25 }, 0)) })
        }
    }

    fn release() -> Release {
        let version = VersionOwned::new(0, 25, 0);
        Release {
            version,
            published: "9 Dec 2026".to_owned(),
            notes: Vec::new(),
            takes: None,
        }
    }

    fn failed(fake: &Fake) -> (Arc<Failure>, Run) {
        let run = Run::default();
        let failure = block_on(update(fake, fake.target("b"), &release(), &run)).expect_err("a failure");
        assert!(matches!(run.now().stage, Stage::Failed(_)));
        (failure, run)
    }

    #[test]
    fn the_steps_come_in_their_order() {
        let fake = Fake::new(Wrong::Nothing);
        let run = Run::default();
        let version = block_on(update(&fake, fake.target("a"), &release(), &run)).expect("an update");
        assert_eq!(version, VersionOwned::new(0, 25, 0));
        assert_eq!(fake.said(), ["a check", "a asked", "a restarted", "a write", "a back"]);
        assert!(matches!(run.now().stage, Stage::Done(told) if told == version));
    }

    #[test]
    fn the_bytes_are_told_while_they_are_written() {
        let fake = Fake::new(Wrong::WriteStalls);
        let (run, release) = (Run::default(), release());
        let mut work = pin!(update(&fake, fake.target("a"), &release, &run));
        assert!(block_on(poll_once(work.as_mut())).is_none());
        let now = run.now();
        assert!(matches!(now.stage, Stage::At(Step::Write)));
        assert_eq!((now.written, now.size), (HALF, Some(SIZE)));
        assert_eq!(now.share(), Some(0.5));
        assert_eq!(now.written_text().as_deref(), Some("107 of 214 KiB"));
    }

    #[test]
    fn an_empty_image_has_no_share() {
        let empty = Progress { size: Some(Bytes::new(0)), ..Progress::default() };
        assert_eq!(empty.share(), None);
        assert_eq!(Progress::default().written_text(), None);
    }

    #[test]
    fn a_wrong_sum_never_reaches_the_device() {
        let fake = Fake::new(Wrong::Sum);
        let (failure, _) = failed(&fake);
        assert_eq!((failure.step, failure.flash()), (Step::Check, Flash::Untouched));
        assert_eq!(fake.said(), ["b check"]);
    }

    #[test]
    fn a_refused_restart_writes_nothing() {
        let fake = Fake::new(Wrong::Nothing);
        let target = Target::new("b", || Box::pin(async { Err(CallError::Api(Refusal(DfuError::Unsupported))) }));
        let failure = block_on(update(&fake, target, &release(), &Run::default())).expect_err("a refusal");
        assert_eq!((failure.step, failure.flash()), (Step::Restart, Flash::Untouched));
        assert_eq!(fake.said(), ["b check"]);
    }

    #[test]
    fn a_broken_write_leaves_half_an_image() {
        let (failure, run) = failed(&Fake::new(Wrong::WriteBreaks));
        assert_eq!((failure.step, failure.flash()), (Step::Write, Flash::Partial));
        assert_eq!(run.now().written, HALF);
    }

    #[test]
    fn a_broken_write_is_finished_without_a_second_restart() {
        let fake = Fake::new(Wrong::Nothing);
        let target = Target::in_bootloader("a");
        block_on(update(&fake, target, &release(), &Run::default())).expect("an update");
        assert_eq!(fake.said(), ["a check", "a restarted", "a write", "a back"]);
    }

    #[test]
    fn a_second_try_that_fails_early_still_leaves_half_an_image() {
        let fake = Fake::new(Wrong::Sum);
        let target = Target::in_bootloader("b");
        let failure = block_on(update(&fake, target, &release(), &Run::default())).expect_err("a failure");
        assert_eq!((failure.step, failure.flash()), (Step::Check, Flash::Partial));
    }

    #[test]
    fn the_old_version_after_the_write_is_a_failure() {
        let (failure, _) = failed(&Fake::new(Wrong::OldVersion));
        assert_eq!((failure.step, failure.flash()), (Step::Back, Flash::Written));
        assert!(failure.to_string().ends_with("The device runs 0.24.0, not 0.25.0."));
    }

    #[test]
    fn the_first_failure_stops_the_rest() {
        let fake = Fake::new(Wrong::WriteBreaks);
        let runs = [Run::default(), Run::default(), Run::default()];
        let targets = ["a", "b", "c"].into_iter().zip(runs.clone());
        let targets = targets.map(|(role, run)| (fake.target(role), run)).collect();
        let failure = block_on(update_all(&fake, targets, &release())).expect_err("the second fails");
        assert_eq!(failure.role, "b");
        let [first, second, third] = runs.map(|run| run.now().stage);
        assert!(matches!(first, Stage::Done(_)));
        assert!(matches!(second, Stage::Failed(_)));
        assert!(matches!(third, Stage::Waiting));
        assert!(!fake.said().iter().any(|line| line.starts_with('c')));
    }
}

//! The update of one device, and how far it is.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use ww_firmware_info::VersionOwned;
use ww_si::prefix::Kibi;
use ww_si::{Bytes, Rounding};

use crate::{Cause, Failure, FirmwareUpdater, Flash, Release, Step, Stopped, version_text};

/// Where an update stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Stage {
    /// Its turn has not come.
    #[default]
    Waiting,
    /// This step is under way.
    At(Step),
    /// The device told that it runs this version.
    Done(String),
    /// It stopped.
    Failed(Stopped),
    /// One before it failed: the device keeps its old firmware.
    NotStarted,
}

/// How far an update is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    /// Where it stands.
    pub stage: Stage,
    /// How much of the image is in the flash.
    pub written: Bytes<u32>,
    /// The size of the image, known once it is fetched.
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

    /// Goes on to `step`; a step before the one under way changes nothing.
    pub fn at(&self, step: Step) {
        let mut progress = self.progress();
        if !matches!(progress.stage, Stage::At(now) if now >= step) {
            progress.stage = Stage::At(step);
        }
    }

    /// Tells that `written` of an image of `size` is in the flash.
    pub fn wrote(&self, written: Bytes<u32>, size: Bytes<u32>) {
        let mut progress = self.progress();
        progress.size = Some(size);
        progress.written = written;
    }

    pub(crate) fn enter(&self, stage: Stage) {
        self.progress().stage = stage;
    }

    fn progress(&self) -> MutexGuard<'_, Progress> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The step under way, the first one before it began.
    fn step(&self) -> Step {
        match self.progress().stage {
            Stage::At(step) => step,
            _ => Step::Check,
        }
    }
}

/// Takes the device of `serial` to `release`, told in `run`; answers the version the device told.
///
/// # Errors
///
/// The step that failed and why; [Failure::flash] says what is in the flash.
pub async fn update(updater: &dyn FirmwareUpdater, serial: &str, release: &Release, run: &Run) -> Result<VersionOwned, Failure> {
    let before = updater.waiting(serial).unwrap_or(Flash::Untouched);
    *run.progress() = Progress::default();
    run.at(Step::Check);
    let answered = updater.update(serial, release, run.clone()).await;
    let step = run.step();
    let (step, cause) = match answered {
        Ok(told) if told == release.version => {
            run.enter(Stage::Done(version_text(&told)));
            return Ok(told);
        }
        Ok(told) => (Step::Back, Cause::OtherVersion { wanted: release.version.clone(), told }),
        Err(cause) => (step, cause),
    };
    let failure = Failure { step, cause, before };
    run.enter(Stage::Failed(failure.stopped()));
    Err(failure)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::future::block_on;
    use wire_weaver::call::{BoxFuture, Source};

    const SIZE: Bytes<u32> = Bytes::new(214 * 1024);
    const HALF: Bytes<u32> = Bytes::new(107 * 1024);

    /// An updater that stops in `breaks`, and whose device tells `told`.
    struct Fake {
        breaks: Option<Step>,
        waiting: Option<Flash>,
        told: VersionOwned,
    }

    impl Fake {
        fn breaking(step: Step) -> Self {
            Self { breaks: Some(step), ..Self::fine() }
        }

        fn fine() -> Self {
            Self { breaks: None, waiting: None, told: VersionOwned::new(0, 25, 0) }
        }
    }

    impl FirmwareUpdater for Fake {
        fn latest(&self) -> BoxFuture<'_, Result<Release, Source>> {
            Box::pin(async { Ok(release()) })
        }

        fn waiting(&self, _serial: &str) -> Option<Flash> {
            self.waiting
        }

        fn update<'a>(&'a self, _serial: &'a str, _release: &'a Release, run: Run) -> BoxFuture<'a, Result<VersionOwned, Cause>> {
            Box::pin(async move {
                for step in [Step::Check, Step::Restart, Step::Write, Step::Back] {
                    run.at(step);
                    if step == Step::Write {
                        run.wrote(HALF, SIZE);
                    }
                    if self.breaks == Some(step) {
                        return Err(Cause::Updater("The USB cable was pulled.".into()));
                    }
                }
                run.wrote(SIZE, SIZE);
                Ok(self.told.clone())
            })
        }
    }

    fn release() -> Release {
        Release {
            version: VersionOwned::new(0, 25, 0),
            published: "9 Dec 2026".to_owned(),
            notes: Vec::new(),
            takes: None,
        }
    }

    fn failed(fake: &Fake) -> (Failure, Progress) {
        let run = Run::default();
        let failure = block_on(update(fake, "A000", &release(), &run)).expect_err("a failure");
        (failure, run.now())
    }

    #[test]
    fn an_update_ends_with_the_version_the_device_tells() {
        let run = Run::default();
        let told = block_on(update(&Fake::fine(), "A000", &release(), &run)).expect("an update");
        assert_eq!(told, VersionOwned::new(0, 25, 0));
        assert_eq!(
            run.now(),
            Progress {
                stage: Stage::Done("0.25.0".to_owned()),
                written: SIZE,
                size: Some(SIZE)
            }
        );
    }

    #[test]
    fn a_failure_names_its_step_and_what_is_in_the_flash() {
        let cases = [
            (Step::Check, Flash::Untouched),
            (Step::Restart, Flash::Untouched),
            (Step::Write, Flash::Partial),
            (Step::Back, Flash::Written),
        ];
        for (step, flash) in cases {
            let (failure, now) = failed(&Fake::breaking(step));
            assert_eq!((failure.step, failure.flash()), (step, flash));
            assert_eq!(now.stage, Stage::Failed(failure.stopped()));
        }
    }

    #[test]
    fn a_device_that_waits_in_its_bootloader_is_told_so_when_it_fails_again() {
        let fake = Fake { waiting: Some(Flash::Partial), ..Fake::breaking(Step::Check) };
        assert_eq!(failed(&fake).0.flash(), Flash::Partial);
    }

    #[test]
    fn an_old_version_after_the_write_is_a_failure() {
        let fake = Fake { told: VersionOwned::new(0, 24, 0), ..Fake::fine() };
        let (failure, _) = failed(&fake);
        assert_eq!((failure.step, failure.flash()), (Step::Back, Flash::Written));
        assert!(failure.to_string().ends_with("The device runs 0.24.0, not 0.25.0."), "{failure}");
    }

    #[test]
    fn the_steps_never_go_back() {
        let run = Run::default();
        run.at(Step::Write);
        run.at(Step::Check);
        assert_eq!(run.now().stage, Stage::At(Step::Write));
    }

    #[test]
    fn the_bytes_are_told_as_a_share_and_as_text() {
        let half = Progress { written: HALF, size: Some(SIZE), ..Progress::default() };
        assert_eq!(half.share(), Some(0.5));
        assert_eq!(half.written_text().as_deref(), Some("107 of 214 KiB"));
        let empty = Progress { size: Some(Bytes::new(0)), ..Progress::default() };
        assert_eq!(empty.share(), None);
        assert_eq!(Progress::default().written_text(), None);
    }
}

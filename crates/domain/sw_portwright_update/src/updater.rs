//! The updater: the release it looked up, and one update.

use crate::UpdateError;
use crate::worker::on_thread;
use portwright_core::any_line::AnyLine;
use portwright_core::device::{self, DeviceEntry};
use portwright_core::first_flash::{Boards, BootButtonChoice, RomBoard, first_flash, rom_boards};
use portwright_core::lock::LockOptions;
use portwright_core::release::{FirmwareRelease, Freshness, GithubReleases, ReleaseSource, download};
use portwright_core::update::{FirmwareImage, FirmwareVersion, UpdateStep};
use portwright_core::variant::{SHIPPED, VariantChange};
use portwright_core::{Error as CoreError, FirmwareVariant};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use sw_dfu::{Cause, FirmwareUpdater, Flash, Release, Run, Step, VersionOwned};
use wire_weaver::call::{BoxFuture, Source};
use ww_si::{Bytes, Secs};

/// How long an update takes, from the check to the new firmware: measured by Portwright on its own board.
const TAKES: Secs<u32> = Secs::new(45);

/// Most dongles remembered to wait in their bootloader.
const LEFT_MAX: usize = 64;

/// How long the dongle may refuse a connection after the session let it go: its USB interface is given back a moment
/// later.
const OPEN_WITHIN: Duration = Duration::from_secs(5);

/// How often it is tried meanwhile.
const OPEN_RETRY: Duration = Duration::from_millis(200);

/// Where the updater takes releases from and looks for dongles.
#[derive(Debug, Clone)]
pub struct Site {
    /// Where the latest release is.
    pub releases: Arc<dyn ReleaseSource>,
    /// Where boards in their bootloader are looked for. Dongles that run are looked for on USB with [Boards::Usb].
    pub boards: Boards,
    /// How the dongle is locked against Portwright's own program meanwhile.
    pub lock: LockOptions,
}

/// Updates Portwright dongles over USB.
pub struct PortwrightUpdater(Arc<Shared>);

struct Shared {
    site: Site,
    /// The release looked up last.
    latest: Mutex<Option<FirmwareRelease>>,
    /// The dongles sent to their bootloader whose new firmware has not answered, by serial number.
    left: Mutex<BTreeMap<String, Left>>,
}

/// A dongle that may wait in its bootloader.
#[derive(Debug, Clone, Copy)]
struct Left {
    flash: Flash,
    /// Which firmware it ran.
    variant: FirmwareVariant,
}

impl PortwrightUpdater {
    /// The updater of the dongles on this PC's USB, with Portwright's releases on GitHub; `version` is the app's.
    pub fn new(version: &str) -> Self {
        let agent = format!("scopewright/{version}");
        Self::on(Site {
            releases: Arc::new(GithubReleases::new(&agent)),
            boards: Boards::Usb,
            lock: LockOptions::new(Duration::ZERO, "Scopewright's firmware update"),
        })
    }

    /// The updater of the dongles of `site`.
    pub fn on(site: Site) -> Self {
        Self(Arc::new(Shared { site, latest: Mutex::default(), left: Mutex::default() }))
    }
}

impl core::fmt::Debug for PortwrightUpdater {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PortwrightUpdater").field("site", &self.0.site).finish_non_exhaustive()
    }
}

impl FirmwareUpdater for PortwrightUpdater {
    fn latest(&self) -> BoxFuture<'_, Result<Release, Source>> {
        let shared = self.0.clone();
        Box::pin(async move { Ok(on_thread("portwright-release", move || async move { shared.look() }).await?) })
    }

    fn waiting(&self, serial: &str) -> Option<Flash> {
        locked(&self.0.left).get(serial).map(|left| left.flash)
    }

    fn update<'a>(&'a self, serial: &'a str, release: &'a Release, run: Run) -> BoxFuture<'a, Result<VersionOwned, Cause>> {
        let (shared, serial, wanted) = (self.0.clone(), serial.to_owned(), release.version.clone());
        Box::pin(async move {
            let updated = on_thread("portwright-update", move || async move { shared.update(&serial, &wanted, &run).await });
            updated.await.map_err(|error| Cause::Updater(Box::new(error)))
        })
    }
}

impl Shared {
    /// Looks the latest release up and keeps it for the update.
    fn look(&self) -> Result<Release, UpdateError> {
        let found = self.site.releases.latest()?;
        let version = version_of(&found.version)?;
        *locked(&self.latest) = Some(found);
        // Portwright's listing gives neither the day nor the notes of a release
        Ok(Release {
            version,
            published: String::new(),
            notes: Vec::new(),
            takes: Some(TAKES),
        })
    }

    /// The release looked up last, when it is `wanted`.
    fn release(&self, wanted: &VersionOwned) -> Result<FirmwareRelease, UpdateError> {
        let latest = locked(&self.latest).clone().ok_or(UpdateError::NotLatest)?;
        if version_of(&latest.version)? == *wanted {
            Ok(latest)
        } else {
            Err(UpdateError::NotLatest)
        }
    }

    /// Takes the dongle of `serial` to the release `wanted`: one that runs through its own firmware, one that an earlier
    /// update left in its bootloader from there.
    async fn update(&self, serial: &str, wanted: &VersionOwned, run: &Run) -> Result<VersionOwned, UpdateError> {
        let release = self.release(wanted)?;
        if let Some(entry) = self.running(serial).await? {
            return self.update_running(entry, &release, run).await;
        }
        let absent = || UpdateError::Absent { serial: serial.to_owned() };
        let left = locked(&self.left).get(serial).copied().ok_or_else(absent)?;
        let waiting = rom_boards(&self.site.boards).await.map_err(UpdateError::Unreadable)?;
        let board = waiting.into_iter().find(|board| board.serial == serial).ok_or_else(absent)?;
        self.finish(&board, left, &release, run).await
    }

    /// The listed dongle of `serial` that runs a firmware.
    async fn running(&self, serial: &str) -> Result<Option<DeviceEntry>, UpdateError> {
        let listed = match &self.site.boards {
            Boards::Usb => device::list().await.map_err(UpdateError::Unreadable)?,
            boards => boards.sim_dongles().await,
        };
        Ok(listed.into_iter().find(|entry| entry.serial == serial))
    }

    /// Updates a dongle that runs a firmware.
    async fn update_running(&self, entry: DeviceEntry, release: &FirmwareRelease, run: &Run) -> Result<VersionOwned, UpdateError> {
        let serial = entry.serial.clone();
        let dongle = self.opened(entry).await.map_err(UpdateError::Unreadable)?;
        let (image, variant) = match self.checked(&dongle, release, run).await {
            Ok(checked) => checked,
            Err(refused) => {
                // the refusal is what counts; a link that does not close goes with the runtime
                dongle.close().await.ok();
                return self.refused(&serial, refused);
            }
        };
        let mut told = Told::new(self, &serial, (&image, variant), run);
        let updated =
            dongle.update_firmware(&self.site.boards, &image, VariantChange::Refuse, |step, done, total| told.at(step, done, total));
        let updated = updated.await;
        let step = told.step;
        let report = updated.map_err(|source| UpdateError::Stopped { step, source })?;
        self.answered(&serial, &report.new)
    }

    /// The dongle of `serial` runs and was refused. One whose last update wrote the whole image and that runs the latest
    /// release now is what that update wanted.
    fn refused(&self, serial: &str, refused: UpdateError) -> Result<VersionOwned, UpdateError> {
        let left = locked(&self.left).remove(serial);
        match (refused, left) {
            (UpdateError::UpToDate { runs }, Some(Left { flash: Flash::Written, .. })) => version_in(&runs),
            (refused, _) => Err(refused),
        }
    }

    /// The image for `dongle` and its variant, or why it takes none.
    async fn checked(
        &self,
        dongle: &AnyLine,
        release: &FirmwareRelease,
        run: &Run,
    ) -> Result<(FirmwareImage, FirmwareVariant), UpdateError> {
        let runs = dongle.firmware_version().await.map_err(UpdateError::Unreadable)?;
        match Freshness::of(&runs, release) {
            Freshness::Newer => return Err(UpdateError::Newer { runs: runs.version }),
            Freshness::UpToDate => return Err(UpdateError::UpToDate { runs: runs.version }),
            _ => {}
        }
        let variant = runs.variant.unwrap_or(SHIPPED);
        Ok((self.image(release, variant, run)?, variant))
    }

    /// Writes the dongle that waits in its bootloader.
    async fn finish(&self, board: &RomBoard, left: Left, release: &FirmwareRelease, run: &Run) -> Result<VersionOwned, UpdateError> {
        let image = self.image(release, left.variant, run)?;
        let serial = &board.serial;
        let mut told = Told::new(self, serial, (&image, left.variant), run);
        let boards = &self.site.boards;
        let flashed = first_flash(boards, board, &image, BootButtonChoice::Skip, |step, done, total| told.at(step, done, total)).await;
        // what fails before the first erase is the way into the bootloader
        let step = told.step.max(Step::Restart);
        let report = flashed.map_err(|source| UpdateError::Stopped { step, source })?;
        self.answered(serial, &report.new)
    }

    /// Opens the listed dongle, which the session let go a moment ago.
    async fn opened(&self, entry: DeviceEntry) -> Result<AnyLine, CoreError> {
        let until = tokio::time::Instant::now() + OPEN_WITHIN;
        loop {
            match AnyLine::open_entry_with(entry.clone(), &self.site.lock).await {
                Err(CoreError::Link(_)) if tokio::time::Instant::now() < until => tokio::time::sleep(OPEN_RETRY).await,
                opened => return opened,
            }
        }
    }

    /// The image of `release` for `variant`, fetched and checked: its sum, its signature, its version.
    fn image(&self, release: &FirmwareRelease, variant: FirmwareVariant, run: &Run) -> Result<FirmwareImage, UpdateError> {
        let image = download(&*self.site.releases, release, variant, &mut |_, _| {})?.image;
        run.wrote(Bytes::new(0), size_of(&image));
        Ok(image)
    }

    /// The new firmware of the dongle of `serial` answered: it waits for nothing any more.
    fn answered(&self, serial: &str, new: &FirmwareVersion) -> Result<VersionOwned, UpdateError> {
        locked(&self.left).remove(serial);
        version_in(&new.version)
    }
}

/// Tells the steps of an update as they come, and remembers what the dongle would be left with.
struct Told<'a> {
    shared: &'a Shared,
    serial: &'a str,
    variant: FirmwareVariant,
    run: &'a Run,
    step: Step,
    /// The size of the image.
    size: Bytes<u32>,
}

impl<'a> Told<'a> {
    fn new(shared: &'a Shared, serial: &'a str, (image, variant): (&FirmwareImage, FirmwareVariant), run: &'a Run) -> Self {
        let size = size_of(image);
        Self { shared, serial, variant, run, step: Step::Check, size }
    }

    /// Takes `step` of Portwright's update, `done` of it so far.
    fn at(&mut self, step: UpdateStep, done: u64, _total: u64) {
        let (step, flash, written) = match step {
            UpdateStep::Reboot | UpdateStep::WaitBootloader => (Step::Restart, Flash::Untouched, Bytes::new(0)),
            UpdateStep::Erase => (Step::Write, Flash::Partial, Bytes::new(0)),
            UpdateStep::Write => (Step::Write, Flash::Partial, bytes(done.min(self.size.get().into()))),
            UpdateStep::Verify => (Step::Write, Flash::Partial, self.size),
            UpdateStep::BootButton | UpdateStep::WaitFirmware => (Step::Back, Flash::Written, self.size),
        };
        if step > self.step {
            self.step = step;
            self.leave(flash);
            self.run.at(step);
        }
        self.run.wrote(written, self.size);
    }

    fn leave(&self, flash: Flash) {
        let mut left = locked(&self.shared.left);
        if left.len() < LEFT_MAX || left.contains_key(self.serial) {
            left.insert(self.serial.to_owned(), Left { flash, variant: self.variant });
        }
    }
}

fn size_of(image: &FirmwareImage) -> Bytes<u32> {
    bytes(image.update_bytes() as u64)
}

/// `len` in the type of the steps; an image is bounded far below what it holds.
fn bytes(len: u64) -> Bytes<u32> {
    Bytes::new(u32::try_from(len).unwrap_or(u32::MAX))
}

/// The version a firmware tells as text.
fn version_in(text: &str) -> Result<VersionOwned, UpdateError> {
    version_of(&semver::Version::parse(text).map_err(UpdateError::Told)?)
}

fn version_of(version: &semver::Version) -> Result<VersionOwned, UpdateError> {
    let part = |part: u64| u32::try_from(part).map_err(UpdateError::Version);
    let numbers = VersionOwned::new(part(version.major)?, part(version.minor)?, part(version.patch)?);
    let pre = (!version.pre.is_empty()).then(|| version.pre.as_str().to_owned());
    Ok(VersionOwned { pre, ..numbers })
}

fn locked<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

//! The updater against Portwright's simulated boards and a release signed with a key of the test. No USB, no network.
#![recursion_limit = "256"]
#![cfg(not(target_arch = "wasm32"))]

mod files;
mod pulled;
mod refused;

use futures_lite::future::block_on;
use portwright_core::first_flash::{Boards, BootButtonChoice, first_flash, rom_boards};
use portwright_core::lock::LockOptions;
use portwright_core::mock::MockState;
use portwright_core::mock::blank::SimBoards;
use portwright_core::mock::release::{MockReleases, mock_firmware_elf_of};
use portwright_core::release::ReleaseSource;
use portwright_core::update::FirmwareImage;
use portwright_core::variant::FirmwareVariant;
use std::sync::Arc;
use std::time::Duration;
use sw_dfu::{Failure, FirmwareUpdater as _, Progress, Release, Run, Stage, Step, VersionOwned, update};
use sw_portwright_update::{PortwrightUpdater, Site};

/// The version the board runs before the update.
const OLD: [u32; 3] = [0, 27, 0];
/// The version of the latest release.
const NEW: [u32; 3] = [0, 28, 0];

/// A runtime for what the test itself asks of the boards. The updater has its own.
fn on_runtime<T>(work: impl Future<Output = T>) -> T {
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build();
    runtime.expect("a runtime").block_on(work)
}

/// One simulated board that runs a firmware, and an updater that sees only it.
struct Bench {
    sim: SimBoards,
    updater: PortwrightUpdater,
    /// How often the board restarted into its bootloader before the update.
    restarted: usize,
    /// The lock files; none are kept on the PC.
    _locks: tempfile::TempDir,
}

impl Bench {
    /// The board `name` running [OLD], and the release `releases`.
    fn new(name: &str, releases: MockReleases) -> Self {
        Self::running(name, (FirmwareVariant::Standard, OLD), MockState::default(), releases)
    }

    /// The board `name` running `firmware`, whose state is `state`.
    fn running(name: &str, (variant, version): (FirmwareVariant, [u32; 3]), state: MockState, releases: MockReleases) -> Self {
        let sim = SimBoards::blank([(format!("sw/portwright-update/{name}"), state)]);
        let boards = Boards::Sim(sim.clone());
        let image = FirmwareImage::from_elf(&mock_firmware_elf_of(variant, version)).expect("a firmware image");
        on_runtime(async {
            let board = rom_boards(&boards).await.expect("the boards are listed").remove(0);
            first_flash(&boards, &board, &image, BootButtonChoice::Set, |_, _, _| {})
                .await
                .expect("the first flash");
        });
        let locks = tempfile::tempdir().expect("a folder for the locks");
        let lock = LockOptions::new(Duration::ZERO, "the test").in_dir(locks.path().to_owned());
        let releases: Arc<dyn ReleaseSource> = Arc::new(releases);
        let updater = PortwrightUpdater::on(Site { releases, boards, lock });
        let mut bench = Self { sim, updater, restarted: 0, _locks: locks };
        bench.restarted = bench.restarts();
        bench
    }

    fn serial(&self) -> String {
        self.sim.chip(0).expect("one board").rom().serial()
    }

    /// Looks the release up and updates the board to it, as a session does.
    fn update(&self) -> (Result<VersionOwned, Failure>, Progress) {
        let release = block_on(self.updater.latest()).expect("the release is found");
        self.update_to(&release)
    }

    fn update_to(&self, release: &Release) -> (Result<VersionOwned, Failure>, Progress) {
        let run = Run::default();
        let updated = block_on(update(&self.updater, &self.serial(), release, &run));
        (updated, run.now())
    }

    /// The version and the variant the board runs; `None` while it runs no firmware.
    fn runs(&self) -> Option<([u32; 3], MockVariant)> {
        on_runtime(async {
            self.sim.dongles().await.first()?;
            let mock = self.sim.mocks().remove(0);
            Some(mock.with(|state| (state.firmware_version, state.firmware_variant)).await)
        })
    }

    /// How often the firmware was asked to restart since the bench was made.
    fn restarts(&self) -> usize {
        on_runtime(async { self.sim.mocks().remove(0).with(|state| state.reboots.len()).await }) - self.restarted
    }
}

/// The variant as the mock keeps it.
type MockVariant = portwright_core::FirmwareVariant;

/// The failure of a refused update, which left the board as it was.
fn refused(bench: &Bench) -> Failure {
    let failure = bench.update().0.expect_err("the update is refused");
    assert_eq!(failure.step, Step::Check);
    assert_eq!(bench.restarts(), 0, "the board did not restart");
    assert_eq!(bench.runs().map(|(version, _)| version), Some(OLD), "the old firmware runs");
    assert_eq!(bench.updater.waiting(&bench.serial()), None);
    failure
}

#[test]
fn an_update_writes_the_latest_release_and_reads_its_version_back() {
    let bench = Bench::new("update", MockReleases::new(NEW));
    let (updated, now) = bench.update();
    assert_eq!(updated.expect("an update"), VersionOwned::new(0, 28, 0));
    assert_eq!(now.stage, Stage::Done("0.28.0".to_owned()));
    assert_eq!(Some(now.written), now.size, "all of the image is in the flash");
    assert_eq!(bench.runs().map(|(version, _)| version), Some(NEW));
    assert_eq!(bench.updater.waiting(&bench.serial()), None);
}

#[test]
fn an_update_keeps_the_variant_the_board_runs() {
    let lab = (FirmwareVariant::Lab, OLD);
    let bench = Bench::running("lab", lab, MockState::default(), MockReleases::new(NEW));
    bench.update().0.expect("an update");
    assert_eq!(bench.runs(), Some((NEW, MockVariant::Lab)));
}

#[test]
fn an_update_goes_on_when_nobody_waits_for_it() {
    let bench = Bench::new("dropped", MockReleases::new(NEW));
    let release = block_on(bench.updater.latest()).expect("the release is found");
    let serial = bench.serial();
    let mut waiting = bench.updater.update(&serial, &release, Run::default());
    assert!(block_on(futures_lite::future::poll_once(&mut waiting)).is_none(), "it runs on a thread of its own");
    drop(waiting);
    // the write ends with the version read back; nothing else tells a caller that is gone
    while bench.runs().map(|(version, _)| version) != Some(NEW) {
        std::thread::yield_now();
    }
}

//! A real WireWeaver hub in a directory of its own with one device behind it, for the tests of the code that reaches
//! the hub.
//!
//! [TestHub] runs both in the test's process. The hub also lists the USB devices of the PC, so a test looks its
//! device up by [TestHub::key] and never counts the list.

/// Lets the test's transports ask the generated server of `$server`, whose method of the same name answers.
macro_rules! serve_generated {
    ($server:ty) => {
        impl tests_common::TestProcessEvents for $server {
            type Medium = ();

            fn process_request_from<'a>(
                &mut self,
                origin: &wire_weaver::CallContext,
                bytes: &[u8],
                scratch: &'a mut [u8],
                out: &mut impl wire_weaver::BlockingEventOut,
                medium: (),
            ) -> Result<&'a [u8], wire_weaver::prelude::ShrinkWrapError> {
                self.process_request_from(origin, bytes, scratch, out, medium)
            }
        }
    };
}
pub(crate) use serve_generated;

mod armed;
mod device;
mod network;
mod old_firmware;
mod recorded;
mod steered;
mod supply;

use core::time::Duration;
use device::Server;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use sw_hub_testkit_api::{HUB_TEST_DEVICE_FULL_GID, HUB_TEST_DEVICE_WIRE_VERSION};
use tempfile::TempDir;
use tests_common::TestDevice;
use tokio::task::JoinHandle;
use ww_hub::{Bound, Exit, HubConfig, Shutdown};
use ww_si::origins::DeviceMicros;
use ww_si::units::Item;
use ww_si::{Count, Secs, Timed};

pub use armed::{ArmedDevice, ArmedKind, ArmedLevel};
pub use network::NetworkDevice;
pub use old_firmware::{OldDevice, OldNetworkDevice};
pub use recorded::{RecordedDevice, Recording};
pub use steered::SteeredNetworkDevice;
pub use supply::{End, Ended, Output, SupplyHub, SupplyKind, Voltage};
/// Finds the API snapshots the devices of this crate leave out, by the lock file of this workspace: no network.
pub use tests_common::resolver;

/// The firmware line the device's summary gives: its name, version and commit.
pub const FIRMWARE: &str = "hub_testkit_fw 1.2.3-rc.1 (a1b2c3d-dirty)";

/// The number and revision of the device's board.
pub const BOARD: &str = "b900c";

/// What the device's clock reads, always: it stands still.
pub const CLOCK: DeviceMicros<u32> = DeviceMicros::from_raw(1_000_000);

/// How long a test's call to the device waits: it finds a hang and decides nothing else. A first call through the hub
/// opens the device and reads its API, which on a loaded PC takes longer than the client's default of 1 s.
pub const ANSWER_MAX: Secs<u32> = Secs::new(25);

/// Bytes an event of the device takes at most: one of its streams, or a piece of its introspection, which wire_weaver
/// sends in pieces of 128 bytes.
const EVENT_MAX: usize = 256;

/// A running hub with one device behind it.
pub struct TestHub {
    key: String,
    blinked: Arc<AtomicUsize>,
    hub: Running,
    /// Serves until dropped.
    device: TestDevice,
}

/// A hub in a directory of its own.
struct Running {
    shutdown: Shutdown,
    hub: JoinHandle<Exit>,
    dir: TempDir,
}

impl Running {
    fn start() -> Self {
        let dir = tempfile::tempdir().expect("a directory for the hub");
        let bound = Bound::bind(HubConfig {
            runtime_dir: dir.path().to_owned(),
            idle_exit: Duration::from_secs(60),
            linger: Duration::from_secs(1),
            version: ww_hub::HUB_VERSION.into(),
            sync: false,
            sync_linger: None,
            sync_options: wire_weaver_client::clock_sync::Options::default(),
            state_dir: None,
            adopt_attach: Duration::from_secs(5),
            resolver: tests_common::resolver(),
            captures: None,
            saves_exit_wait: Duration::from_millis(100),
        });
        let bound = bound.expect("the hub's socket").expect("no other hub in a new directory");
        Self {
            shutdown: bound.shutdown_handle(),
            hub: tokio::spawn(bound.run()),
            dir,
        }
    }

    fn socket(&self) -> PathBuf {
        self.dir.path().join(ww_local_socket::files::HUB_SOCKET)
    }

    async fn stop(self) {
        self.shutdown.shutdown();
        let exit = self.hub.await.expect("the hub's task");
        assert_eq!(exit, Exit::Shutdown, "the hub ended as asked");
    }
}

impl TestHub {
    /// Starts a hub on the running tokio runtime with a device named `name`, unique in the test's process.
    ///
    /// # Panics
    ///
    /// When the hub's directory or socket could not be made.
    #[must_use]
    pub fn start(name: &str) -> Self {
        let blinked = Arc::new(AtomicUsize::new(0));
        let device = tests_common::start_device(
            name,
            Server { blinked: blinked.clone() },
            HUB_TEST_DEVICE_FULL_GID,
            HUB_TEST_DEVICE_WIRE_VERSION,
            tests_common::api!(device::api_impl),
        );
        let key = format!("inproc:{}", device.path());
        Self { key, blinked, hub: Running::start(), device }
    }

    /// Where the hub listens.
    #[must_use]
    pub fn socket(&self) -> PathBuf {
        self.hub.socket()
    }

    /// The hub's key of the device.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// How often the device was asked to blink.
    #[must_use]
    pub fn blinked(&self) -> usize {
        self.blinked.load(Ordering::SeqCst)
    }

    /// The device sends `level` on the stream of that name, as changed at `at` of its clock.
    ///
    /// # Panics
    ///
    /// Never: the event fits its buffer.
    pub fn send_level(&self, at: DeviceMicros<u32>, level: bool) {
        let mut event = [0; EVENT_MAX];
        let event = device::api_impl::stream_data_ser().level(&Timed::new(at, level), &mut event);
        self.device.send(event.expect("an event of a level is short"));
    }

    /// The device sends `count` on the stream of that name.
    ///
    /// # Panics
    ///
    /// Never: the event fits its buffer.
    pub fn send_count(&self, count: Count<Item, u32>) {
        let mut event = [0; EVENT_MAX];
        let event = device::api_impl::stream_data_ser().count(&count.get(), &mut event);
        self.device.send(event.expect("an event of a count is short"));
    }

    /// Stops the hub; its socket is gone after.
    ///
    /// # Panics
    ///
    /// When the hub ended in another way than asked to.
    pub async fn stop(self) {
        self.hub.stop().await;
    }
}

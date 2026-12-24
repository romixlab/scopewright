//! Devices found through the WireWeaver hub and directly: the list, labels, identity, firmware and board info,
//! connection state.
//!
//! - [HubPort]: how the session reaches the devices. `WwHub` lists them through wire_weaver's device list, the hub's
//!   and those of this PC, absent on the web, where [PageDevice] reaches the one device of the page; [NoDevices] finds none; with feature `test-support`, `FakeHub` is a hub
//!   in memory. A [SoundPort] adds the sound cards of this PC to any of them, or says why it lists none.
//! - [DemoPort]: any of them with the demo's pretend device beside, while a demo runs.
//! - [device_streams]: the streams an open device serves, found by walking its API.
//! - [device_time]: the time of a device that serves a clock.
//! - [Roles]: the session's roles, which device each is bound to, pins, and the project's labels of devices.

mod beside;
mod client;
mod clock;
mod demo;
#[cfg(any(test, feature = "test-support"))]
mod fake;
mod kept;
mod mismatch;
mod none;
mod page;
mod port;
mod readings;
mod roles;
mod sound;
mod streams;
#[cfg(not(target_arch = "wasm32"))]
mod ww_hub;

pub use clock::{ClockError, device_time};
pub use demo::{DemoDevice, DemoMaker, DemoPlug, DemoPort};
#[cfg(any(test, feature = "test-support"))]
pub use fake::FakeHub;
pub use kept::{KEPT_INPUTS_MAX, KeptInput, KeptInputs, KeptInputsError};
pub use none::NoDevices;
pub use page::{PageDevice, Spawn, UNKNOWN_PRODUCT};
pub use port::{FirmwareMismatch, Follower, Found, HubPort, Listing, MoveRefusal, PortError, Presence, Route, Sound, Sources};
pub use readings::{InputReadings, ReadingClock, ReadingsError, Sent, StreamItem, StreamReadings, StreamTap, Told};
pub use roles::{Binding, Bound, LABELS_MAX, ROLES_MAX, Roles, RolesError, Wanted};
pub use sound::{
    DefaultRate, SOUND_ENDPOINTS_MAX, SOUND_KEY_PREFIX, SessionNow, SoundError, SoundInput, SoundOpened, SoundPort, SoundStream,
};
pub use streams::{
    Blocked, DEPTH_MAX, DeviceStream, DeviceStreams, ELEMENTS_MAX, ElementKey, Feed, GAPS_MAX, Gap, LEVELS_MAX, PATH_MAX, PROPERTIES_MAX,
    STREAMS_MAX, StreamsError, device_streams, item_type_at, stream_at,
};
#[cfg(not(target_arch = "wasm32"))]
pub use ww_hub::{HubAt, LanStart, WwHub};

/// The state behind `mutex`, the crate's one lock helper; a panic while another holder had it poisoned it, and this one
/// panics too.
pub(crate) fn locked<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().expect("a panic while a port's state was held poisoned it")
}

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_settings as _;

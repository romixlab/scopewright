//! Devices found through the WireWeaver hub: the list, labels, identity, firmware and board info, connection state.
//!
//! - [HubPort]: how the session reaches the hub. `WwHub` is the running WireWeaver hub, absent on the web; with
//!   feature `test-support`, `FakeHub` is a hub in memory.
//! - [device_streams]: the streams an open device serves, found by walking its API.
//! - [device_time]: the time of a device that serves a clock.
//! - [Roles]: the session's roles, which device each is bound to, pins, and the project's labels of devices.

mod clock;
#[cfg(any(test, feature = "test-support"))]
mod fake;
mod port;
mod roles;
mod streams;
#[cfg(not(target_arch = "wasm32"))]
mod ww_hub;

pub use clock::{ClockError, device_time};
#[cfg(any(test, feature = "test-support"))]
pub use fake::FakeHub;
pub use port::{Follower, Found, HubPort, PortError, Presence, Route};
pub use roles::{Binding, Bound, LABELS_MAX, ROLES_MAX, Roles, RolesError, Wanted};
pub use streams::{
    Blocked, DEPTH_MAX, DeviceStream, DeviceStreams, ELEMENTS_MAX, ElementKey, LEVELS_MAX, PATH_MAX, STREAMS_MAX, StreamsError,
    device_streams,
};
#[cfg(not(target_arch = "wasm32"))]
pub use ww_hub::{HubAt, WwHub};

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_settings as _;
// Named by the running hub's code alone, which the web leaves out.
#[cfg(target_arch = "wasm32")]
use {ww_firmware_info as _, ww_indication as _};

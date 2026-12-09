//! Devices found through the WireWeaver hub: the list, labels, identity, firmware and board info, connection state.
//!
//! Written so far: the [HubPort] the session reaches the hub through, and the session's [Roles]: which device each
//! role is bound to, pins, and the project's labels of devices. With feature `test-support`, `FakeHub` is a hub in memory.

#[cfg(any(test, feature = "test-support"))]
mod fake;
mod port;
mod roles;

#[cfg(any(test, feature = "test-support"))]
pub use fake::FakeHub;
pub use port::{Found, HubPort, PortError, Presence};
pub use roles::{Binding, Bound, LABELS_MAX, ROLES_MAX, Roles, RolesError};

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_settings as _;

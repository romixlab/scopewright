//! A fake CAN adapter in memory with two buses: a test feeds them with frames, losses and errors, and reads what was sent.
//!
//! It mounts like the fakes of `sw_fake_device` and shares their helpers.

mod can_bus;

pub use can_bus::{CAN_BUSES, FakeBus, FakeCanBus, FakeCanBusApi};
use sw_fake_device::{cached_api, changes, fake_device, room};

//! A session with a sound card, a power meter and a bus, all fakes a test feeds, for the tests of the inputs and the
//! Record panel.
//!
//! [Bench] is the person's session; its three devices are under [SOUND], [POWER] and [BUS]. The sound card's blocks come
//! only as the test lets them out, so what is heard and what is recorded is the same on every machine.

mod bench;
mod card;
mod stray;

pub use bench::{BUS, Bench, POWER, SOUND, WAIT_MAX, source};
pub use card::{AT_48K, Listener, TAKE_TOLD_BLOCKS};

//! A fake probe in memory with a logic analyzer, its stream, two SPI buses and a clock: a test sets the signal on the pins,
//! the chunks of the stream and the answers of the chips, and reads what was sent.
//!
//! It mounts like the fakes of `sw_fake_device` and shares their helpers.

mod analyzer;
mod probe;
mod spi_bus;
mod stream;

pub use analyzer::{CHANNELS, FakeAnalyzer, Garble};
pub use probe::{FakeProbe, FakeProbeApi, SPI_BUSES};
pub use spi_bus::FakeSpi;
pub use stream::{FakeStream, stream_chunks};
use sw_fake_device::{answers_by_hand, cached_api, fake_device};

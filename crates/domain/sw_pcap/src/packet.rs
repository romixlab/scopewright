//! What a capture holds: packets, and the interfaces they came from.

use sw_items::net::LinkType;
use ww_si::{Bytes, Nanos};

/// A packet as the file holds it, its bytes borrowed from the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packet<'r> {
    /// What its bytes begin with.
    pub link: LinkType,
    /// The place of its interface in [Reader::interfaces](crate::Reader::interfaces).
    pub interface: u32,
    /// When it was captured, UTC since the Unix epoch; none where the file does not say, or says a time past the years
    /// an `i64` of nanoseconds reaches.
    pub time: Option<Nanos<i64>>,
    /// How long it was on the wire.
    pub length: Bytes<u32>,
    /// Its bytes: fewer than `length` where the capture cut it.
    pub data: &'r [u8],
}

/// An interface packets were captured on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interface {
    /// What its packets begin with.
    pub link: LinkType,
    /// Its name, `eth0`, where the file says it; cut to [NAME_MAX](crate::NAME_MAX) bytes.
    pub name: Option<String>,
    /// Most bytes kept of a packet; none where every byte was.
    pub(crate) snap: Option<Bytes<u32>>,
    pub(crate) clock: FileClock,
}

/// How the times of an interface count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileClock {
    /// Its steps in a second.
    pub(crate) steps_per_second: u64,
    /// What to add to each time, in seconds.
    pub(crate) offset: ww_si::Secs<i64>,
}

impl FileClock {
    /// Steps of 1 µs, as a file that says nothing has.
    pub(crate) const MICROS: Self = Self { steps_per_second: 1_000_000, offset: ww_si::Secs::new(0) };

    /// The clock of a resolution as an interface block writes it: a negative power of 10, or of 2 with the top bit
    /// set. `None` for one finer than a `u64` counts.
    pub(crate) fn of_resolution(resolution: u8) -> Option<Self> {
        let power = u32::from(resolution & 0x7f);
        let base: u64 = if resolution & 0x80 == 0 { 10 } else { 2 };
        Some(Self { steps_per_second: base.checked_pow(power)?, ..Self::MICROS })
    }

    /// The time `steps` stand for, since the Unix epoch; `None` past what an `i64` of nanoseconds reaches.
    pub(crate) fn time(self, steps: u64) -> Option<Nanos<i64>> {
        // spirit-level: allow(exact-units-in-bodies) wider than any unit type stores, until it is known to fit
        let nanos = u128::from(steps).checked_mul(1_000_000_000)? / u128::from(self.steps_per_second);
        let offset = i128::from(self.offset.get()).checked_mul(1_000_000_000)?;
        let time = i128::try_from(nanos).ok()?.checked_add(offset)?;
        i64::try_from(time).ok().map(Nanos::new)
    }
}

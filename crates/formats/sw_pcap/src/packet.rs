//! What a capture holds: packets, and the interfaces they came from.

use crate::Text;
use sw_net_items::LinkType;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos};

/// A packet as the file holds it, its bytes borrowed from the reader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet<'r> {
    /// What its bytes begin with.
    pub link: LinkType,
    /// The place of its interface in [Reader::interfaces](crate::Reader::interfaces).
    pub interface: u32,
    /// When it was captured, UTC since the Unix epoch; none where the file does not say, or says a time past the years
    /// an `i64` of nanoseconds reaches.
    pub time: Option<Nanos<i64>>,
    /// How long it was on the wire; never less than `data` holds, whatever the file says.
    pub length: Bytes<u32>,
    /// Its bytes: fewer than `length` where the capture cut it.
    pub data: &'r [u8],
    /// The name of its interface, where the file says it.
    pub interface_name: Option<&'r str>,
    /// Its comments, a line each; cut to [COMMENT_MAX](crate::COMMENT_MAX) bytes.
    pub comment: Option<Text>,
    /// Packets the capture lost between the one before it on its interface and this one; `None` where the file does not say.
    pub lost: Option<Count<Item, u64>>,
}

/// An interface packets were captured on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interface {
    /// What its packets begin with.
    pub link: LinkType,
    /// Its name, `eth0`, where the file says it; cut to [NAME_MAX](crate::NAME_MAX) bytes.
    pub name: Option<Text>,
    /// What it is, where the file says it; cut to [COMMENT_MAX](crate::COMMENT_MAX) bytes.
    pub description: Option<Text>,
    /// Its comments, a line each; cut to [COMMENT_MAX](crate::COMMENT_MAX) bytes.
    pub comment: Option<Text>,
    /// Packets the capture lost on it, as far as the file was read.
    pub lost: Count<Item, u64>,
    /// Most bytes kept of a packet; none where every byte was.
    pub(crate) snap: Option<Bytes<u32>>,
    pub(crate) clock: FileClock,
}

impl Interface {
    /// One of `link` that says nothing else, whose times count by `clock`; `snap` bytes are kept of a packet, or all for 0.
    pub(crate) fn new(link: LinkType, snap: Bytes<u32>, clock: FileClock) -> Self {
        Self {
            link,
            name: None,
            description: None,
            comment: None,
            lost: Count::new(0),
            snap: (snap.get() != 0).then_some(snap),
            clock,
        }
    }

    /// Whether the file says more of it than is kept.
    pub(crate) fn is_cut(&self) -> bool {
        [&self.name, &self.description, &self.comment].into_iter().flatten().any(|text| text.is_cut)
    }
}

/// How the times of an interface count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileClock {
    /// Its steps in a second; `u128::MAX` for a resolution finer than it counts.
    pub(crate) steps_per_second: u128,
    /// What to add to each time, in seconds.
    pub(crate) offset: ww_si::Secs<i64>,
}

/// How long a packet was on the wire that says it was `length` long, and of which the file keeps `kept` bytes: a writer
/// that did not know the length may have left it less, such as 0.
pub(crate) fn on_the_wire(length: u32, kept: u32) -> Bytes<u32> {
    Bytes::new(length.max(kept))
}

impl FileClock {
    /// Steps of 1 µs, as a file that says nothing has.
    pub(crate) const MICROS: Self = Self { steps_per_second: 1_000_000, offset: ww_si::Secs::new(0) };

    /// The clock of a resolution as an interface block writes it: a negative power of 10, or of 2 with the top bit
    /// set. Of one finer than a `u128` counts, all the steps a file can hold are less than 1 ns, and so they are with the
    /// finest it counts.
    pub(crate) fn of_resolution(resolution: u8) -> Self {
        let power = u32::from(resolution & 0x7f);
        let base: u128 = if resolution & 0x80 == 0 { 10 } else { 2 };
        Self { steps_per_second: base.saturating_pow(power), ..Self::MICROS }
    }

    /// The time `steps` stand for, since the Unix epoch; `None` past what an `i64` of nanoseconds reaches.
    pub(crate) fn time(self, steps: u64) -> Option<Nanos<i64>> {
        // spirit-level: allow(exact-units-in-bodies) wider than any unit type stores, until it is known to fit
        let nanos = u128::from(steps).checked_mul(1_000_000_000)?.checked_div(self.steps_per_second)?;
        let offset = i128::from(self.offset.get()).checked_mul(1_000_000_000)?;
        let time = i128::try_from(nanos).ok()?.checked_add(offset)?;
        i64::try_from(time).ok().map(Nanos::new)
    }
}

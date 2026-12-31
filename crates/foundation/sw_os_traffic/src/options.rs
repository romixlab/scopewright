//! What a module may ask of a capture beside its sources, as bytes: a closed form, checked on the side that reads it.

use crate::{Ask, BUFFER_MAX, FilterStep, Request, SNAP_MAX, STEPS_MAX, Times};
use ww_si::Bytes;

/// The first byte: the form written here.
const FORM: u8 = 1;
/// The bytes before the steps of the filter.
const HEAD: usize = 11;
/// The bytes of a step.
const STEP: usize = 8;

/// How the packets of a capture are taken. What it sees is not part of it: the person says that, as an [`Ask`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// Bytes kept of a packet, 1 to [`SNAP_MAX`].
    pub snap: Bytes<u32>,
    /// Memory the kernel holds packets in, for each source; 1 to [`BUFFER_MAX`].
    pub buffer: Bytes<u32>,
    /// What the kernel lets through; everything without one.
    pub filter: Option<Vec<FilterStep>>,
    /// Which clock tells the times.
    pub times: Times,
}

impl Options {
    /// They as bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let times = u8::from(self.times == Times::Card);
        let mut bytes = vec![FORM, times, u8::from(self.filter.is_some())];
        bytes.extend(self.snap.get().to_le_bytes());
        bytes.extend(self.buffer.get().to_le_bytes());
        for step in self.filter.iter().flatten() {
            bytes.extend(step.code.to_le_bytes());
            bytes.extend([step.jump_true, step.jump_false]);
            bytes.extend(step.value.to_le_bytes());
        }
        bytes
    }

    /// The options that `bytes` are; `None` for anything that [`Self::to_bytes`] would not write of options within their limits.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (head, steps) = bytes.split_first_chunk::<HEAD>()?;
        let [FORM, times, has_filter, s0, s1, s2, s3, b0, b1, b2, b3] = *head else {
            return None;
        };
        let steps = steps_of(steps)?;
        let filter = match (is(has_filter)?, steps.is_empty()) {
            (true, false) => Some(steps),
            (false, true) => None,
            _ => return None,
        };
        Some(Self {
            snap: size([s0, s1, s2, s3], SNAP_MAX)?,
            buffer: size([b0, b1, b2, b3], BUFFER_MAX)?,
            filter,
            times: if is(times)? { Times::Card } else { Times::Kernel },
        })
    }

    /// The request to the helper for what `ask` says.
    pub fn of(self, ask: Ask) -> Request {
        let Self { snap, buffer, filter, times } = self;
        let Ask { sources, reach } = ask;
        Request { sources, snap, buffer, filter, times, reach }
    }
}

/// Those of a request that names nothing but its sources.
impl Default for Options {
    fn default() -> Self {
        let Request { snap, buffer, filter, times, reach: _, sources: _ } = Request::new(Vec::new());
        Self { snap, buffer, filter, times }
    }
}

/// The size that `bytes` are, from 1 to `max`.
fn size(bytes: [u8; 4], max: Bytes<u32>) -> Option<Bytes<u32>> {
    let size = Bytes::new(u32::from_le_bytes(bytes));
    (size.get() > 0 && size <= max).then_some(size)
}

/// Yes or no, as 1 or 0.
fn is(byte: u8) -> Option<bool> {
    (byte <= 1).then_some(byte == 1)
}

/// The steps that `bytes` are, whole and no more than [`STEPS_MAX`].
fn steps_of(bytes: &[u8]) -> Option<Vec<FilterStep>> {
    let (steps, rest) = bytes.as_chunks::<STEP>();
    let is_whole = rest.is_empty() && steps.len() <= STEPS_MAX;
    let step = |[c0, c1, jump_true, jump_false, v0, v1, v2, v3]: &[u8; STEP]| FilterStep {
        code: u16::from_le_bytes([*c0, *c1]),
        jump_true: *jump_true,
        jump_false: *jump_false,
        value: u32::from_le_bytes([*v0, *v1, *v2, *v3]),
    };
    is_whole.then(|| steps.iter().map(step).collect())
}

//! The loop's scenes: each records into a store of its own, its run open until the scene ends so the timeline shows
//! it as it was written.

mod bits;

pub use bits::GPIO_LABEL;
pub(crate) use bits::Scene;

/// What the demo's store is told apart by, in place of a session's record id.
const RECORD: [u8; 16] = *b"scopewright-demo";

/// What tells the scene's run from other runs of its store.
const NONCE: u64 = 1;

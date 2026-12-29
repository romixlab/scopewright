//! The readers of sound files driven as an app drives them, over a carrier in memory.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

mod damage;
mod direct;
mod host;
mod known;
mod raw;
mod says;
mod whole;

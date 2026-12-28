//! The answers of `capture.ask` in a shape an agent can afford (AI-36).
//!
//! [answer] asks eventfull and gives its rows a shape: those evenly spaced as columns with a start and an exact step once
//! per stretch, those that are not with a time each. It takes three arguments for every question: `fields` picks the
//! columns, `bytes` limits the answer, `cursor` goes on where one was cut. The question `tones` is made here, from
//! eventfull's spectrum of each step of time.
//!
//! The answers keep the full precision of their numbers. [rounded] shortens them where they become text for an agent, and
//! `bytes` counts that text.

mod ask;
mod items;
mod listing;
mod paged;
mod refusal;
mod room;
mod rounding;
mod shapes;
mod table;
mod tones;

pub use ask::{Asking, answer};
pub use listing::listed;
pub use refusal::Refusal;
pub use rounding::{rounded, unwidened};

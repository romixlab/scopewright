//! VCD files, the value change dump of IEEE 1364, read in pieces.
//!
//! A file is words with white space between them: commands from `$name` to `$end` that define the scopes and signals, then
//! times (`#120`) and the values that changed there (`1!`, `b0101 "`, `r2.5 #`).
//!
//! [Head] reads the definitions into [Signals], those that are taken in and what is left out of them. [Changes] reads what
//! follows and hands each change to a [Keep](crate::keep::Keep). Both take the file as it comes, in pieces of any size.

mod changes;
mod head;
mod words;

pub use crate::counts::{Counts, Pause};
pub use crate::scopes::Scopes;
pub use crate::signals::{BANKS_MAX, Kind, Name, SIGNALS_MAX, Signal, Signals, Told};
pub use crate::time::{Moment, Step, TooLong};
pub use changes::Changes;
pub use head::{Head, HeadError};

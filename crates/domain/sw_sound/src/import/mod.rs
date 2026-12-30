//! A sound taken in from a reader of files (DATA-15): the samples come over a feed, and go on a run that nothing shows
//! until the whole import is there (FILE-2).

mod copy;
mod fault;
mod found;
mod room;
mod run;
mod writer;

pub use fault::{Halted, ImportFault};
pub use found::FoundSound;
pub use room::may_write;
pub use run::{NewRun, SoundImport, Written};

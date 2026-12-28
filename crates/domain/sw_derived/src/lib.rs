//! Tables made from a span of a recorded track (DATA-7): its events, its samples, a histogram or a spectrum.
//!
//! The rows are those the export of the track writes ([sw_export]), so a table holds what a file would. [check] says at once
//! what cannot be made, [derive()] makes it as a job, [again] names what makes a table once more, and [span_now] where its
//! span lies in the session. The run of a table keeps how it was made, in a [DerivedTable](sw_items::derived_table::DerivedTable).
//!
//! Who may call, and on which project, is checked before anything here is called.

mod asked;
mod columns;
mod convert;
mod error;
mod histogram;
mod job;
mod rows;

pub use asked::{Asked, Checked, check};
pub use convert::{again, span_now};
pub use error::Refusal;
pub use job::derive;

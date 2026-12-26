//! Steps on tables (DATA-16): a table and settings go into a step of any module, and new tables come out.
//!
//! [run] works on tables in memory, and what it makes is in memory too. The table that went in is never changed.

mod run;

pub use eventfull_table_host::{Progress, RunError};
pub use run::{GoesIn, Made, MadeTable, StepError, plan, run, run_within};

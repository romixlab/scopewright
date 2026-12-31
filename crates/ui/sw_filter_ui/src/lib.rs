//! The line a filter is typed in ([FilterLine]): what is wrong with it marked, the names that fit at the cursor offered.
//!
//! It knows no language. Its [Asking] says how a text is checked and which names there are.

mod complete;
mod line;

pub use complete::Name;
pub use line::{Asking, FilterLine};

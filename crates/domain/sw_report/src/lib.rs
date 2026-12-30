//! The parts of a bug report about the app (PLAT-80): its versions, its last log lines with the home folder, the user
//! and the host replaced, and what an area the person drew holds.
//!
//! - [`Names`]: what of this PC and its person never enters a report, and what stands in its place.
//! - [`versions`], [`log`], [`context`], [`values`]: the parts, each switched on or off as it starts.
//!
//! Each part is text the window shows whole. None carries bytes of a type of the app's own: the person could not see
//! what they say. Nothing here draws or sends: `vhrd_report` is the format and the sending, `ve_report_ui` the window.

mod area;
mod names;
mod parts;

pub use area::{CONTEXT, VALUES, context, values};
pub use names::{NameError, Names};
pub use parts::{LOG, LOG_BYTES_MAX, LOG_LINES_MAX, Versions, log, versions};

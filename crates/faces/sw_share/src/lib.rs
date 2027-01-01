//! Sharing by link (SHR-1, SHR-2, SHR-3): a saved project of this PC shown to another one, and one of another PC opened here.
//!
//! [Shares] does the work of the `share` commands. The person's app at either end makes an endpoint for each link; nothing
//! is served and no thread runs before the first one.
//!
//! What comes from the other side is bounded and checked before use: the gate and its places by `ww_iroh`, each guest's
//! requests in `serve`, the text of a link in `link`, names in `name`, the lists and bytes an owner sends in `road`, and where
//! people look in `looks` and `company`.
//! The secret of a link is a `Secret`, which prints blanked and is wiped when the link ends.

mod company;
mod files;
mod ground;
mod guests;
mod join;
mod kept;
mod link;
mod looks;
mod marks;
mod name;
mod rate;
mod road;
mod secret;
mod serve;
mod share;
mod shares;
mod time;

pub use shares::Shares;
pub use time::{SystemTime, Time};

/// The parts of the crate a test drives from the outside.
#[cfg(feature = "test-support")]
pub mod testing {
    pub use crate::road::testing::{Dialled, Silent};
    pub use crate::time::testing::ManualTime;
}

//! The Share panel (SHR-1, SHR-2): links to the project in front with their guests, and the links of other PCs opened here.
//!
//! Every action is a command of the `share` area, sent through the gate as the person at the window. The text of a link holds
//! its secret, so the panel never shows it: it goes from the command to the clipboard.

mod ask;
mod joins;
mod model;
mod new_link;
mod panel;
mod shares;
mod words;

pub use ask::{CONNECT, JOIN_TITLE, NAME_FIELD};
pub use panel::SharePanel;
pub use sw_share_api::is_link;
pub use words::Summary;

/// The panel's title, also its tool's name.
pub const SHARE_TITLE: &str = "Share";
/// What the panel is for, on its icon's hover card.
pub const SHARE_ABOUT: &str = "Let somebody look at this project from another PC by a link, see who looks, and end it";

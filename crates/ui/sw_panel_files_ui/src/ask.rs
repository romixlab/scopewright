//! What the person asked of a panel in one frame.

use sw_panel_files::add::Addition;
use sw_panel_files::step::Step;
use sw_panel_files::{NodeIndex, UseIndex};
use ww_self::ValueOwned;

/// One thing asked for. The panel changes only when the device or the project has answered.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Ask {
    /// The property `path` of a device to take this value.
    Set {
        device: UseIndex,
        path: String,
        value: ValueOwned,
        /// What it is then, in words: `3.3 V`.
        said: String,
    },
    /// The method `path` of a device to run.
    Call { device: UseIndex, path: String },
    /// A value for `path` that is not sent, and why.
    Refuse { device: UseIndex, path: String, why: String },
    /// A setting of the project to take this value, as a person types it.
    Setting { key: &'static str, text: String },
    /// This page of these tabs.
    Page { tabs: NodeIndex, page: usize },
    /// The device under this role for an entry of the panel.
    Role { device: UseIndex, role: String },
    /// The panel to be allowed what its list says.
    Allow,
    /// The parts to be unlocked for arranging, or locked again.
    Arrange,
    /// A step of arranging, for the file of the panel.
    Step(Step),
    /// A new part, of an item of the device under `role` where it shows one.
    Add { new: Box<Addition>, role: Option<String> },
    /// The part with this id to be the one that the next step is about.
    Pick(String),
    /// The board with this id to be arranged, inside a part of another one; `None` for those of the panel itself.
    Inside(Option<String>),
}

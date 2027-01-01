//! Panels as KDL files of a project (DEV-41).
//!
//! A panel is a file of the project, `panels/NAME.kdl` ([file]). Its words, limits and check are those of `ww_panel`, and
//! `ww_panel_kdl` reads the text. This crate says what each part of it stands for: [bind] finds what an entry names, [fit]
//! whether an item of a device's API can be shown or set that way, [number] what its numbers are in the unit of the
//! item, and [condition] whether a part is off. [allow] lists what a panel may set, for the person to allow. [place]
//! writes a part that was moved back into the text.
//!
//! Nothing here asks a device or draws.

pub mod allow;
pub mod bind;
pub mod condition;
pub mod file;
pub mod fit;
pub mod number;
pub mod place;

pub use ww_panel::{
    ComparisonOwned, ConditionOwned, Count, Index, KindOwned, NodeIndex, NodeOwned, PanelOwned, Position, UseIndex, UseKindOwned,
    ValueOwned, WORDS,
};

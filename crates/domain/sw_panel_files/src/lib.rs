//! Panels as KDL files of a project (DEV-41).
//!
//! A panel is a file of the project, `panels/NAME.kdl` ([mod@file]). Its words, limits and check are those of `ww_panel`, and
//! `ww_panel_kdl` reads the text. This crate says what each part of it stands for: [bind] finds what an entry names, [fit]
//! whether an item of a device's API can be shown or set that way, [number] what its numbers are in the unit of the
//! item, [condition] whether a part is off, and [places] which connected device is meant.
//! [faults] tells all that is wrong with a text. [part] judges one part with all of these, and [setting] reads the settings by their keys. [allow] lists what a panel may set, for the person to allow.
//! [place] writes a part that was moved back into the text, [add] a new one and [remove] takes one out; [step] is any of these.
//! [offer] tells which parts fit the items of a device, and [make] writes a panel of some of them.
//!
//! Nothing here asks a device or draws.

pub mod add;
pub mod allow;
pub mod bind;
pub mod condition;
pub mod edit;
pub mod faults;
pub mod file;
pub mod fit;
pub mod make;
pub mod name;
pub mod number;
pub mod offer;
pub mod part;
pub mod place;
pub mod places;
pub mod remove;
mod room;
pub mod setting;
pub mod step;
pub mod value;
pub mod word;

pub use ww_panel::{
    ComparisonOwned, ConditionOwned, Count, Index, KindOwned, NodeIndex, NodeOwned, PanelOwned, Position, UseIndex, UseKindOwned, UseOwned,
    ValueOwned, WORDS,
};

//! What is wrong with a panel, and what its parts find on the connected devices.

use crate::{
    PANEL_BINDINGS_MAX, PANEL_ENTRIES_MAX, PANEL_FAULTS_MAX, PANEL_ID_MAX, PANEL_LABEL_MAX, PANEL_LINE_MAX, PANEL_NAME_MAX, PANEL_TEXT_MAX,
    PANEL_WHY_MAX,
};
use sw_api_types::Role;
#[cfg(feature = "std")]
use sw_api_types::RoleOwned;
use ww_api::prelude::*;
use ww_si::IndexFrom1;
use ww_si::units::{Char, Line};

/// A panel to check.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum PanelText<'i> {
    /// The panel of this name in the project: `supply` for `files/panels/supply.kdl`.
    File(MaxLen<&'i str, PANEL_NAME_MAX>),
    /// This text, which need not be in the project.
    Text(MaxLen<&'i str, PANEL_TEXT_MAX>),
}

/// What a check of a panel found.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PanelCheck<'i> {
    /// Its title; `None` while it has faults.
    pub title: Option<MaxLen<&'i str, PANEL_LABEL_MAX>>,
    /// What is wrong with the text, the first [PANEL_FAULTS_MAX]; none for a panel. A fault of the text as a whole, of `uses` or of
    /// a group hides those after it or in it.
    pub faults: MaxLen<RefVec<'i, PanelFault<'i>>, PANEL_FAULTS_MAX>,
    /// The devices it names, each with the one connected that it stands for.
    pub devices: MaxLen<RefVec<'i, PanelSeat<'i>>, PANEL_ENTRIES_MAX>,
    /// What each part that shows, sets or calls something is bound to. A part stands here again for a condition that
    /// does not fit.
    pub parts: MaxLen<RefVec<'i, PanelBinding<'i>>, PANEL_BINDINGS_MAX>,
    /// What it sets and calls, a line each: what the person allows.
    pub sets: MaxLen<RefVec<'i, MaxLen<&'i str, PANEL_LINE_MAX>>, PANEL_ENTRIES_MAX>,
}

/// One thing wrong with the text of a panel.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PanelFault<'i> {
    /// The line, 1 the first.
    pub line: IndexFrom1<Line, u32>,
    /// The character in it, 1 the first.
    pub column: IndexFrom1<Char, u32>,
    /// What is wrong there.
    pub why: MaxLen<&'i str, PANEL_WHY_MAX>,
}

/// A device that a panel names, and the connected one it stands for.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PanelSeat<'i> {
    /// The id it has in the panel: `psu`.
    pub id: MaxLen<&'i str, PANEL_ID_MAX>,
    /// The crate of the API it needs.
    pub api: MaxLen<&'i str, PANEL_LABEL_MAX>,
    /// The role of the connected device; `None` while none fits.
    pub role: Option<Role<'i>>,
    /// Why there is none, or why it cannot be used.
    pub why: Option<MaxLen<&'i str, PANEL_WHY_MAX>>,
}

/// What a part of a panel is bound to.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PanelBinding<'i> {
    /// The id of the part.
    pub part: MaxLen<&'i str, PANEL_ID_MAX>,
    /// The line of the part, 1 the first.
    pub line: Option<IndexFrom1<Line, u32>>,
    /// What it names: `psu.output.voltage`, `timeline.fold_lanes`; empty for a part that needs a module.
    pub names: MaxLen<&'i str, PANEL_LINE_MAX>,
    /// What that is now.
    pub finds: PanelFinding,
    /// Why it does not work; `None` for one that fits.
    pub why: Option<MaxLen<&'i str, PANEL_WHY_MAX>>,
}

/// What the name that a part is bound to finds.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum PanelFinding {
    /// An item or a setting that fits the part.
    Fits,
    /// The device is not connected, so nothing is known of the item.
    NotConnected,
    /// The device has no such item, or a project no such setting.
    Missing,
    /// The item is there, of another type or unit than the part takes.
    Unfit,
    /// This part needs a module or a newer Scopewright, so it stays off.
    NotHere,
}

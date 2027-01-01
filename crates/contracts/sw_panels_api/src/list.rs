//! The panels of a project.

use crate::{PANEL_ID_MAX, PANEL_LABEL_MAX, PANEL_LINE_MAX, PANEL_NAME_MAX, PANEL_USES_LISTED_MAX, PANEL_WHY_MAX, PANELS_LISTED_MAX};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Item;

/// The panels of a project.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PanelList<'i> {
    /// Each, by name.
    pub panels: MaxLen<RefVec<'i, PanelEntry<'i>>, PANELS_LISTED_MAX>,
    /// How many more there are.
    pub left_out: Count<Item, u32>,
}

/// One panel of a project.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PanelEntry<'i> {
    /// Its name, that of its file without the ending.
    pub name: MaxLen<&'i str, PANEL_NAME_MAX>,
    /// Its title; `None` for a file that is no panel.
    pub title: Option<MaxLen<&'i str, PANEL_LABEL_MAX>>,
    /// Why its file does not read, the line first; `None` for one that does.
    pub trouble: Option<MaxLen<&'i str, PANEL_WHY_MAX>>,
    /// The devices it names.
    pub devices: MaxLen<RefVec<'i, PanelDevice<'i>>, PANEL_USES_LISTED_MAX>,
    /// What it sets and calls, a line each: what the person allows.
    pub sets: MaxLen<RefVec<'i, MaxLen<&'i str, PANEL_LINE_MAX>>, PANEL_USES_LISTED_MAX>,
    /// How many devices and lines are left out here; `check` tells all of them.
    pub left_out: Count<Item, u32>,
    /// Whether its controls work for the person.
    pub permission: PanelPermission,
}

/// A device that a panel names.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PanelDevice<'i> {
    /// The id it has in the panel: `psu`.
    pub id: MaxLen<&'i str, PANEL_ID_MAX>,
    /// The crate of its API.
    pub api: MaxLen<&'i str, PANEL_LABEL_MAX>,
}

/// Whether the person allowed a panel what it sets, on this PC and in this project. It is about the person's own clicks in the
/// tile: a call of an agent is judged by the item behind the part, whatever stands here.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum PanelPermission {
    /// It sets and calls nothing, so nobody is asked.
    NotNeeded,
    /// The person allowed exactly this list.
    Allowed,
    /// The person did not allow this list: the tile asks them. No command does that.
    NotAllowed,
}

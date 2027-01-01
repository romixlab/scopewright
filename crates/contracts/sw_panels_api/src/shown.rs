//! What a panel shows now.

#[cfg(feature = "std")]
use crate::PanelSeatOwned;
use crate::{PANEL_ENTRIES_MAX, PANEL_ID_MAX, PANEL_LABEL_MAX, PANEL_PARTS_MAX, PANEL_VALUE_MAX, PANEL_WHY_MAX, PanelSeat};
use ww_api::prelude::*;

/// What a panel shows now.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PanelShown<'i> {
    /// Its title.
    pub title: MaxLen<&'i str, PANEL_LABEL_MAX>,
    /// The devices it names, each with the one connected that it stands for.
    pub devices: MaxLen<RefVec<'i, PanelSeat<'i>>, PANEL_ENTRIES_MAX>,
    /// Its parts in their order, without the groups they stand in.
    pub parts: MaxLen<RefVec<'i, PanelPart<'i>>, PANEL_PARTS_MAX>,
}

/// What one part of a panel shows now.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PanelPart<'i> {
    /// Its id, which `set` and `press` take.
    pub part: MaxLen<&'i str, PANEL_ID_MAX>,
    /// Its word in the text: `reading`, `field`, `button`.
    pub kind: MaxLen<&'i str, PANEL_ID_MAX>,
    /// Its label.
    pub label: MaxLen<&'i str, PANEL_LABEL_MAX>,
    /// Its value, cut where it is long; `None` for a button, and for a part that shows none now.
    pub value: Option<MaxLen<&'i str, PANEL_VALUE_MAX>>,
    /// The unit of the value, empty for none.
    pub unit: MaxLen<&'i str, PANEL_ID_MAX>,
    /// Why it is off; `None` for one that works.
    pub off: Option<MaxLen<&'i str, PANEL_WHY_MAX>>,
    /// That its value is past a limit of the panel.
    pub warning: Option<MaxLen<&'i str, PANEL_WHY_MAX>>,
    /// What `set` takes here: the limits, or the labels of a choice, one in each line; empty where the panel sets none.
    pub takes: MaxLen<&'i str, PANEL_VALUE_MAX>,
}

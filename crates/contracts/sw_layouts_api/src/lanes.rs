//! The small lanes of the open panels, as `panel_lanes` lists them and `set_panel_lane` changes them (TL-379).

#[cfg(feature = "std")]
use sw_api_types::SourceRefOwned;
use sw_api_types::{SessionTime, SourceRef, TileNumber};
use ww_api::prelude::*;
use ww_si::Millis;

/// Most small lanes listed, and most values followed live at once in one project.
pub const PANEL_LANES_MAX: usize = 256;
/// Longest name of a small lane, in bytes.
pub const PANEL_LANE_NAME_MAX: usize = 64;
/// Longest path of a number in a value, in bytes.
pub const PANEL_LANE_FIELD_MAX: usize = 128;
/// Longest unit of a small lane, in bytes.
pub const PANEL_LANE_UNIT_MAX: usize = 32;
/// Longest text of how a small lane stands, in bytes.
pub const PANEL_LANE_STATE_MAX: usize = 256;
/// The longest span of a small lane: the app keeps live values for about as long.
pub const PANEL_LANE_SPAN_MAX: Millis<u32> = Millis::new(120_000);
/// The span of a small lane nobody changed.
pub const PANEL_LANE_SPAN_DEFAULT: Millis<u32> = Millis::new(8_000);

/// The values a small lane reaches from and to.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum PanelLaneScale {
    /// From zero to the highest value shown; below zero as far as the values go.
    FromZero,
    /// From the lowest value shown to the highest.
    Fitted,
}

/// How a small lane shows its values, as a person or a command chose it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct PanelLaneLook {
    /// How far back it reaches from now, at most [PANEL_LANE_SPAN_MAX] and never 0.
    pub span: Millis<u32>,
    /// The values it reaches from and to.
    pub scale: PanelLaneScale,
}

/// A small lane of an open panel.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct PanelLane<'i> {
    /// The tile of its panel.
    pub tile: TileNumber,
    /// Its name, which no other lane of the tile has: "Current".
    pub name: MaxLen<&'i str, PANEL_LANE_NAME_MAX>,
    /// The device and the property it shows: `meter.reading` of `portwright0`.
    pub source: SourceRef<'i>,
    /// Where the number is in the value: "current". `None` for a value that is one number.
    pub field: Option<MaxLen<&'i str, PANEL_LANE_FIELD_MAX>>,
    /// The unit of its numbers: "A". `None` before the first value and for a number without one.
    pub unit: Option<MaxLen<&'i str, PANEL_LANE_UNIT_MAX>>,
    /// How it shows them.
    pub look: PanelLaneLook,
    /// How it stands, as its panel says it: "live", or why it shows nothing.
    pub state: MaxLen<&'i str, PANEL_LANE_STATE_MAX>,
    /// The newest value; `None` before the first.
    pub newest: Option<PanelLaneValue>,
    /// The lowest and the highest of the values it shows; `None` where it shows none.
    pub extremes: Option<PanelLaneExtremes>,
}

/// A value of a small lane, in the lane's unit.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct PanelLaneValue {
    /// When the device took it, else when it came.
    pub at: SessionTime,
    /// The value.
    pub value: f64,
}

/// The lowest and the highest of the values a small lane shows, in the lane's unit.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct PanelLaneExtremes {
    /// The lowest.
    pub lowest: f64,
    /// The highest.
    pub highest: f64,
}

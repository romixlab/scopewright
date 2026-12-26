//! The charts that are open in the app.

use sw_layouts_api::OpenedWidget;
#[cfg(feature = "std")]
use sw_layouts_api::OpenedWidgetOwned;
use ww_api::prelude::*;

/// A chart just opened.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct OpenedChart<'i> {
    /// Its number, for `charts.set` and `charts.tiles`: its own until the app closes.
    pub number: u32,
    /// The widget it is in and its tile.
    pub opened: OpenedWidget<'i>,
}

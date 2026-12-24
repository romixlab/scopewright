//! The tile that the person asked for in the left panel ([StartAsk]): whether an open one is it, and a new one for it.

use crate::start::{StartAsk, What};
use crate::widget::{AgentWidget, is_start_page, tile_of};
use ve_widget::Widget;

impl StartAsk {
    /// Whether `widget` is the tile asked for.
    pub fn is(&self, widget: &dyn Widget) -> bool {
        match self.0 {
            What::Start(tile, _) => tile_of(widget) == Some(tile),
            What::Settings => is_start_page(widget),
        }
    }

    /// A new tile for it.
    pub fn widget(&self) -> Box<dyn Widget> {
        match self.0 {
            What::Start(tile, _) => Box::new(AgentWidget::of(tile)),
            What::Settings => Box::<AgentWidget>::default(),
        }
    }
}

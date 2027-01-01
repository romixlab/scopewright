//! The tile that the person asked for in the left panel ([StartAsk]): whether an open one is it, and a new one for it.

use crate::start::{Choice, StartAsk, What};
use crate::widget::{AgentWidget, is_start_page, tile_of};
use sw_agent::TileId;
use ve_widget::Widget;

impl StartAsk {
    /// Whether `widget` is the tile asked for.
    pub fn is(&self, widget: &dyn Widget) -> bool {
        match self.0 {
            What::Start(tile, _) => tile_of(widget) == Some(tile),
            What::Settings => is_start_page(widget),
            What::Terminal => sw_terminal_ask::TerminalAsk::list().is(widget),
        }
    }

    /// The tile whose last conversation it goes on with, which may lie in any window; `None` for one that no window has.
    pub fn goes_on_in(&self) -> Option<TileId> {
        match self.0 {
            What::Start(tile, Choice { resumes: true, .. }) => Some(tile),
            What::Start(..) | What::Settings | What::Terminal => None,
        }
    }

    /// A new tile for it.
    pub fn widget(&self) -> Box<dyn Widget> {
        match self.0 {
            What::Start(tile, _) => Box::new(AgentWidget::of(tile)),
            What::Settings => Box::<AgentWidget>::default(),
            // the panel offers it only where there is one
            What::Terminal => sw_terminal_ask::TerminalAsk::list().widget().unwrap_or_else(|| Box::<AgentWidget>::default()),
        }
    }
}

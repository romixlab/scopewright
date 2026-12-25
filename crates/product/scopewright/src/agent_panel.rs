//! The Agent panel of the left rail (AI-38): what the person starts there opens a tile beside it, on the desk of the project
//! the window shows.

use eframe::egui::{Context, Ui};
use sw_agent_ui::{StartAsk, StartPanel};
use sw_commands::Commands;
use sw_panels::Api;

use crate::pages::Page;
use crate::window::Window;

/// A window's Agent panel, and what was asked for in it.
pub(crate) struct Starter {
    panel: StartPanel,
    /// With the frame of the click: egui may draw a frame in two passes, and both see it. The next frame opens the tile.
    asked: Option<(u64, StartAsk)>,
}

impl Starter {
    /// The panel of the window whose connection is `commands`, its work done through `api`.
    pub(crate) fn new(commands: &Commands, api: Api) -> Self {
        Self { panel: StartPanel::new(commands.clone(), api), asked: None }
    }

    /// Draws the panel.
    pub(crate) fn ui(&mut self, ui: &mut Ui) {
        if let Some(asked) = self.panel.ui(ui) {
            self.asked = Some((ui.ctx().cumulative_frame_nr(), asked));
            ui.ctx().request_repaint();
        }
    }

    /// What was asked for in an earlier frame than the one `ctx` draws; given once.
    pub(crate) fn take(&mut self, ctx: &Context) -> Option<StartAsk> {
        let frame = ctx.cumulative_frame_nr();
        self.asked.take_if(|(asked, _)| *asked != frame).map(|(_, asked)| asked)
    }
}

impl Window {
    /// Brings the tile that `asked` is for to the front, or opens it, and lets it start its program.
    pub(crate) fn show_agent(&mut self, ctx: &Context, asked: StartAsk) {
        asked.send(ctx);
        let front = self.shell.owner().to_owned();
        // a tile on another project's desk may have the same number, in a copy of the project
        let is_open = self.shell.open_widgets().any(|open| open.owner == front && asked.is(open.widget));
        let revealed = if is_open {
            self.shell.reveal_widget(|widget| asked.is(widget))
        } else {
            None
        };
        match revealed {
            Some(revealed) => {
                if let Some(page) = Page::of(&revealed.page) {
                    self.show_page(page);
                }
            }
            None => self.open_widget(None, (asked.widget(), None)),
        }
        ctx.request_repaint();
    }
}

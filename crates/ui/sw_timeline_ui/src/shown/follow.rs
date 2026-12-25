//! A link followed to a place on the timeline (AI-28): the playhead goes to a moment, and the target is lit for a while.

use super::{Shown, pointed, selection_of, target};
use eventfull_time::FloatSecs;
use eventfull_view::ViewState;
use sw_api::sw_api_types::{SessionId, ViewStateOwned};
use sw_capture::Tick;
use sw_commands::Commands;

impl Shown {
    /// Follows the link followed last in `session`, if there is one, in `view`, which went where `read` says already. A
    /// timeline that reads the shared view for the first time (`is_first`) keeps its own place otherwise, so it goes there
    /// now: it was opened by this click. While the person `holds` the lanes, the link is dropped.
    pub(super) fn follow(
        &mut self,
        ctx: &egui::Context,
        (commands, session, read): (&Commands, SessionId, &ViewStateOwned),
        (view, holds, is_first): (&mut ViewState, bool, bool),
    ) -> Result<(), String> {
        let Some(followed) = commands.take_followed(session, read).filter(|_| !holds) else {
            return Ok(());
        };
        if is_first {
            view.select(selection_of(&read.selection));
            if let Some(span) = target(read.visible.range, None) {
                view.pan(FloatSecs::of(0.0)).map_err(|e| e.to_string())?;
                view.fit(span).map_err(|e| e.to_string())?;
            }
            (self.selection.moves, self.window.moves) = (true, true);
        }
        if let Some(at) = followed.playhead {
            view.scrub(Tick(at.raw()));
        }
        pointed::light(ctx, commands, (session, &followed.target));
        ctx.request_repaint();
        Ok(())
    }
}

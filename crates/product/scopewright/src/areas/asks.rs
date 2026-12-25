//! What the widgets under a drawing are asked and tell.

use eframe::egui::Context;
use sw_across::{Across, WindowId};
use ve_picture::{Outline, Question};

use super::board::{Followed, with_board};
use crate::context::{self, Under};
use crate::scene::Shown;

/// What the widgets of a window are asked about the drawing just made there.
pub(super) enum Asked {
    /// The window asks them in its next frame.
    Wanted(WindowId, Outline),
    /// They answer in the frames to come.
    Waiting(WindowId, Question),
    /// They answered.
    Told(Under),
}

impl Asked {
    /// Asks the widgets of the window `ctx` draws about `outline`.
    pub(super) fn of(ctx: &Context, outline: &Outline) -> Self {
        match context::ask(ctx, outline) {
            Some(question) => Self::Waiting(WindowId::of(ctx), question),
            None => Self::Told(Under::default()),
        }
    }

    /// The window that has yet to answer.
    fn window(&self) -> Option<WindowId> {
        match self {
            Self::Wanted(window, _) | Self::Waiting(window, _) => Some(*window),
            Self::Told(_) => None,
        }
    }
}

/// Has the widgets of `window` asked about `outline`, which the person did not draw just now.
pub(super) fn want_told(ctx: &Context, window: WindowId, outline: Outline) {
    with_board(ctx, |board| board.asked = Some(Asked::Wanted(window, outline)));
    Across::of(ctx).wake_window(window);
}

/// Asks the widgets of the window `ctx` draws, `shown`, about the drawing made there, and takes their answers.
pub(super) fn follow_asked(ctx: &Context, shown: &Shown) {
    let own = WindowId::of(ctx);
    let mine = |asked: &mut Asked| asked.window() == Some(own);
    // out of the board meanwhile: the widgets are asked without its lock
    let Some(asked) = with_board(ctx, |board| board.asked.take_if(mine)) else {
        return;
    };
    let asked = match asked {
        Asked::Wanted(_, outline) => Asked::of(ctx, &outline),
        Asked::Waiting(window, question) => {
            context::told(ctx, question, &shown.tiles).map_or_else(|| Asked::Waiting(window, question), Asked::Told)
        }
        Asked::Told(under) => Asked::Told(under),
    };
    let is_told = asked.window().is_none();
    with_board(ctx, |board| {
        // a drawing made meanwhile asked anew
        board.asked.get_or_insert(asked);
    });
    if is_told {
        Across::of(ctx).change(|_: &mut Followed| ());
    } else {
        ctx.request_repaint();
    }
}

/// What the widgets under the drawing just made told, once they did; given once. Those of a window that is not among
/// `open` tell nothing more.
pub(super) fn take_told(ctx: &Context, open: &[WindowId]) -> Option<Under> {
    with_board(ctx, |board| {
        let is_over = |asked: &mut Asked| asked.window().is_none_or(|window| !open.contains(&window));
        match board.asked.take_if(is_over)? {
            Asked::Told(under) => Some(under),
            Asked::Wanted(..) | Asked::Waiting(..) => Some(Under::default()),
        }
    })
}

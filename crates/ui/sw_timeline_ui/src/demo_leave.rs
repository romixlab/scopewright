//! Whether the start page's demo loop may play, and over which sessions it does (PLAT-56): the app says the one, the
//! timelines the other, whichever windows they are in.

use std::collections::HashSet;
use sw_across::Across;
use sw_api_types::SessionId;

/// Whether the loop may play, and where it does, in all windows.
#[derive(Clone, Default, PartialEq)]
struct Leave {
    /// [allow_demo] lets it.
    is_allowed: bool,
    /// [end_demo] ended it for the run.
    has_ended: bool,
    /// The sessions it plays over.
    over: HashSet<SessionId>,
}

impl Leave {
    /// Changes the one of all windows by `change`, which wakes nobody when it changes nothing.
    fn set(ctx: &egui::Context, change: impl FnOnce(&mut Self)) {
        let across = Across::of(ctx);
        let moved = across.with(|leave: &mut Self| {
            let before = leave.clone();
            change(leave);
            *leave != before
        });
        if moved {
            // nothing more to change: it wakes the windows that show it
            across.change(|_: &mut Self| ());
        }
    }
}

/// Lets the timelines of all windows play the start page's demo loop while their session holds no track (`on`), or not.
/// Until it is called they do not; the window calls it each frame from the setting `start.page`.
pub fn allow_demo(ctx: &egui::Context, on: bool) {
    Leave::set(ctx, |leave| leave.is_allowed = on);
}

/// Ends the start page's demo loop, or the person's own page, in all timelines for the rest of the run, whatever [allow_demo] says
/// after: New project and Close call it. The setting stays, so the next start plays the loop again.
pub fn end_demo(ctx: &egui::Context) {
    Leave::set(ctx, |leave| leave.has_ended = true);
}

/// Whether a timeline plays the demo loop over session `id`, at rest between scenes or paused included, as
/// it last drew: the session's tab is then named [`sw_demo::NAME`].
pub fn demo_plays_over(ctx: &egui::Context, id: SessionId) -> bool {
    allowed(ctx) && Across::of(ctx).show(ctx, |leave: &mut Leave| leave.over.contains(&id))
}

/// Whether the loop may play: [allow_demo] lets it and [end_demo] did not end it.
pub(crate) fn allowed(ctx: &egui::Context) -> bool {
    Across::of(ctx).show(ctx, |leave: &mut Leave| leave.is_allowed && !leave.has_ended)
}

/// Whether [end_demo] ended what plays on the start page for this run.
pub(crate) fn has_ended(ctx: &egui::Context) -> bool {
    Across::of(ctx).show(ctx, |leave: &mut Leave| leave.has_ended)
}

/// Says whether a loop plays over session `id`, for [demo_plays_over].
pub(crate) fn says_over(ctx: &egui::Context, id: SessionId, plays: bool) {
    Leave::set(ctx, |leave| {
        if plays {
            leave.over.insert(id);
        } else {
            leave.over.remove(&id);
        }
    });
}

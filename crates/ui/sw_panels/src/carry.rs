//! What the person drags from the timeline onto an agent's tile (AI-29): the payload of egui's drag and drop, so the
//! widget it leaves and the one it reaches need not know each other.
//!
//! The timeline [carry]s it, the tile under the pointer asks for it with [carried] and [take]s it on the drop. egui
//! drops the payload on Escape and at the end of the frame of a release. What goes over from a menu instead asks for
//! the tile's keyboard with [give_keys].

use egui::{Context, CursorIcon, DragAndDrop, Id};
use std::fmt::Debug;
use std::hash::Hash;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use sw_commands::HandOver;

/// Most passes from [give_keys] to the tile's next frame: a tile drawn before the menu's widget takes them in the next.
const KEYS_PASSES_MAX: u64 = 1;

/// What is under the pointer.
#[derive(Debug, Clone, PartialEq)]
pub struct Load {
    /// What a tile takes, or why there is nothing to take: the drop is answered with that reason.
    pub what: Result<HandOver, String>,
    /// What the person is told once it is handed over, when that is less than what they dragged.
    pub aside: Option<String>,
}

/// A hand-over under way with the pointer.
#[derive(Debug)]
pub struct Carried {
    load: Load,
    taken: AtomicBool,
    /// The pointer a tile showed for it, and the pass it did in.
    pointer: Mutex<Option<(u64, CursorIcon)>>,
}

impl Carried {
    /// Whether a tile took it: the widget it came from then undoes what the same drag did to it.
    pub fn is_taken(&self) -> bool {
        self.taken.load(Ordering::Acquire)
    }

    /// Whether there is nothing to take, only a reason why.
    pub fn is_refused(&self) -> bool {
        self.load.what.is_err()
    }

    /// Shows the pointer `icon`, for the tile it is over.
    pub fn point(&self, ctx: &Context, icon: CursorIcon) {
        ctx.set_cursor_icon(icon);
        *self.pointer.lock().unwrap_or_else(PoisonError::into_inner) = Some((ctx.cumulative_pass_nr(), icon));
    }

    /// Shows the pointer of the tile it is over again, for the widget it came from: that one may draw after the tile,
    /// and shows a pointer of its own while it is dragged.
    pub fn keep_pointer(&self, ctx: &Context) {
        let pointer = *self.pointer.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, icon)) = pointer.filter(|(pass, _)| *pass == ctx.cumulative_pass_nr()) {
            ctx.set_cursor_icon(icon);
        }
    }
}

/// Puts `load` under the pointer until the drag ends. The handle tells afterwards whether a tile took it.
pub fn carry(ctx: &Context, load: Load) -> Arc<Carried> {
    let carried = Arc::new(Carried { load, taken: AtomicBool::new(false), pointer: Mutex::default() });
    DragAndDrop::set_payload(ctx, Arc::clone(&carried));
    carried
}

/// The hand-over under the pointer.
pub fn carried(ctx: &Context) -> Option<Arc<Carried>> {
    DragAndDrop::payload::<Arc<Carried>>(ctx).map(|held| held.as_ref().clone())
}

/// Takes the hand-over from under the pointer, for the tile it was dropped on.
pub fn take(ctx: &Context) -> Option<Load> {
    let carried = DragAndDrop::take_payload::<Arc<Carried>>(ctx)?;
    carried.taken.store(true, Ordering::Release);
    Some(carried.load.clone())
}

/// Where the wish of [give_keys] for `tile` is kept, in the window `ctx` draws.
fn keys_id(ctx: &Context, tile: impl Hash + Debug) -> Id {
    Id::unique("hand-over-keys").with(ctx.viewport_id()).with(tile)
}

/// Gives the keyboard to the tile `tile` of the window `ctx` draws, with its next frame: the person goes on typing
/// after what was put on its prompt. A tile that is not drawn then does not take it later.
pub fn give_keys(ctx: &Context, tile: impl Hash + Debug) {
    let id = keys_id(ctx, tile);
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|data| data.insert_temp(id, pass));
    ctx.request_repaint();
}

/// Whether the keyboard was given to the tile `tile`, which asks for it once a frame; told once.
pub fn takes_keys(ctx: &Context, tile: impl Hash + Debug) -> bool {
    let id = keys_id(ctx, tile);
    let given = ctx.data_mut(|data| data.remove_temp::<u64>(id));
    given.is_some_and(|pass| ctx.cumulative_pass_nr().saturating_sub(pass) <= KEYS_PASSES_MAX)
}

#[cfg(test)]
mod tests {
    use super::{Load, carried, carry, give_keys, take, takes_keys};
    use egui::{Context, CursorIcon};
    use sw_api::sw_api_types::{SessionTime, TargetOwned};
    use sw_commands::HandOver;
    use ww_si::Nanos;

    fn load() -> Load {
        let target = TargetOwned::Time(SessionTime::new(Nanos::new(5)));
        let what = HandOver { target, name: "I2C1".to_owned(), what: "I2C1, 5 ns".to_owned() };
        Load { what: Ok(what), aside: None }
    }

    /// Runs `frame` as one frame of `ctx`; the pointer it ended with.
    fn frame(ctx: &Context, frame: impl FnMut(&mut egui::Ui)) -> CursorIcon {
        let mut drawn = ctx.run_ui(egui::RawInput::default(), frame);
        drawn.textures_delta.clear();
        drawn.platform_output.cursor_icon
    }

    #[test]
    fn what_is_carried_is_taken_once() {
        let ctx = Context::default();
        let held = carry(&ctx, load());
        assert!(carried(&ctx).is_some() && !held.is_taken(), "it is under way");
        assert_eq!(take(&ctx), Some(load()));
        assert!(held.is_taken(), "the widget it came from is told");
        assert!(carried(&ctx).is_none(), "nothing is under the pointer any more");
        assert_eq!(take(&ctx), None);
    }

    #[test]
    fn the_tiles_pointer_stays_when_the_widget_it_came_from_draws_later() {
        let ctx = Context::default();
        let held = carry(&ctx, load());
        let shown = frame(&ctx, |ui| {
            held.point(ui.ctx(), CursorIcon::Copy);
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            held.keep_pointer(ui.ctx());
        });
        assert_eq!(shown, CursorIcon::Copy);
        let shown = frame(&ctx, |ui| {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            held.keep_pointer(ui.ctx());
        });
        assert_eq!(shown, CursorIcon::Grabbing, "it left the tile");
    }

    #[test]
    fn the_keyboard_goes_to_the_named_tile_once_and_never_late() {
        let ctx = Context::default();
        let mut took = Vec::new();
        frame(&ctx, |ui| {
            give_keys(ui.ctx(), 7);
            took.push(takes_keys(ui.ctx(), 8));
        });
        frame(&ctx, |ui| took.extend([takes_keys(ui.ctx(), 7), takes_keys(ui.ctx(), 7)]));
        assert_eq!(took, [false, true, false]);

        frame(&ctx, |ui| give_keys(ui.ctx(), 7));
        frame(&ctx, |_| ());
        frame(&ctx, |ui| took.push(takes_keys(ui.ctx(), 7)));
        assert_eq!(took.last(), Some(&false), "a tile hidden meanwhile leaves the keyboard where it is");
    }
}

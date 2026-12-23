//! What the person drags from the timeline onto an agent's tile (AI-29): the payload of egui's drag and drop, so the
//! widget it leaves and the one it reaches need not know each other.
//!
//! The timeline [carry]s it, the tile under the pointer asks for it with [carried] and [take]s it on the drop. egui
//! drops the payload on Escape and at the end of the frame of a release.

use egui::{Context, DragAndDrop};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_commands::HandOver;

/// A hand-over under way with the pointer.
#[derive(Debug)]
pub struct Carried {
    what: HandOver,
    taken: AtomicBool,
}

impl Carried {
    /// Whether a tile took it: the widget it came from then undoes what the same drag did to it.
    pub fn is_taken(&self) -> bool {
        self.taken.load(Ordering::Acquire)
    }
}

/// Puts `what` under the pointer until the drag ends. The handle tells afterwards whether a tile took it.
pub fn carry(ctx: &Context, what: HandOver) -> Arc<Carried> {
    let carried = Arc::new(Carried { what, taken: AtomicBool::new(false) });
    DragAndDrop::set_payload(ctx, Arc::clone(&carried));
    carried
}

/// Whether a hand-over is under the pointer.
pub fn carried(ctx: &Context) -> bool {
    DragAndDrop::has_payload_of_type::<Arc<Carried>>(ctx)
}

/// Takes the hand-over from under the pointer, for the tile it was dropped on.
pub fn take(ctx: &Context) -> Option<HandOver> {
    let carried = DragAndDrop::take_payload::<Arc<Carried>>(ctx)?;
    carried.taken.store(true, Ordering::Release);
    Some(carried.what.clone())
}

#[cfg(test)]
mod tests {
    use super::{carried, carry, take};
    use egui::Context;
    use sw_api::sw_api_types::{SessionTime, TargetOwned};
    use sw_commands::HandOver;
    use ww_si::Nanos;

    #[test]
    fn what_is_carried_is_taken_once() {
        let ctx = Context::default();
        let target = TargetOwned::Time(SessionTime::new(Nanos::new(5)));
        let what = HandOver { target, name: "I2C1".to_owned(), what: "I2C1, 5 ns".to_owned() };
        let held = carry(&ctx, what.clone());
        assert!(carried(&ctx) && !held.is_taken(), "it is under way");
        assert_eq!(take(&ctx), Some(what));
        assert!(held.is_taken(), "the widget it came from is told");
        assert!(!carried(&ctx), "nothing is under the pointer any more");
        assert_eq!(take(&ctx), None);
    }
}

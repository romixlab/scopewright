//! Where a timeline that follows a recording or a playhead stands (TL-364). The shared view hears of it only once it
//! rests, so the composer of a comment asks here for the time the person sees meanwhile.

use egui::Context;
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use sw_across::Across;
use sw_api_types::{SessionId, SessionTime, TimeRange};

/// What a timeline that moves by itself shows now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Followed {
    /// Its cursor.
    pub cursor: Option<SessionTime>,
    /// Its window.
    pub visible: TimeRange,
}

/// What the timelines of all windows told, one a project. A project goes with the timeline that told of it.
#[derive(Default)]
struct Told(HashMap<SessionId, Weak<Followed>>);

/// Tells the windows of `ctx` that the leading timeline of `session` moves by itself and stands at `now`. It counts as
/// long as the answer is kept.
pub fn tell_followed(ctx: &Context, session: SessionId, now: Followed) -> Arc<Followed> {
    let kept = Arc::new(now);
    Across::of(ctx).with(|Told(told)| {
        told.retain(|_, other| other.strong_count() > 0);
        told.insert(session, Arc::downgrade(&kept));
    });
    kept
}

/// Where the timeline of `session` stands while it moves by itself; `None` at rest, when the shared view knows.
pub fn followed(ctx: &Context, session: SessionId) -> Option<Followed> {
    Across::of(ctx).with(|Told(told)| told.get(&session).and_then(Weak::upgrade).map(|now| *now))
}

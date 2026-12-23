//! A link's chip and its target light up together (AI-28): [point_at] marks the target in the linked views while the
//! pointer is over the chip, and [is_pointed] tells a chip that the pointer is over its target there.

use eventfull_view::{Highlight, SELECTION_ITEMS_MAX, Shared, ViewContext, ViewLink};
use std::sync::{Arc, Mutex, PoisonError};
use sw_api::sw_api_types::{ItemRef, SessionId, TargetOwned, TimeRange, TrackRef};
use sw_capture::Tick;
use sw_commands::Commands;

/// The target the pointer is over on a chip, marked in the linked views until it leaves. Dropped, it takes back what it
/// marked.
struct Pointed {
    session: SessionId,
    target: TargetOwned,
    /// Its part in the views' shared state: the item under the pointer and the time.
    link: ViewLink,
    /// The items it marked, and those marked before.
    marked: Option<(Highlight, Option<Highlight>)>,
    /// Where and when the chip was last under the pointer: the window, its pass, and the pointer.
    window: egui::ViewportId,
    pass: u64,
    at: Option<egui::Pos2>,
}

impl Drop for Pointed {
    fn drop(&mut self) {
        if let Some((own, before)) = self.marked.take() {
            self.link.push(|shared| {
                if shared.highlight.as_ref() == Some(&own) {
                    shared.highlight = before;
                }
            });
        }
    }
}

impl Pointed {
    /// Marks `target` of `session` in the views of `context`; its time is `at`.
    fn new((session, target): (SessionId, &TargetOwned), context: &ViewContext, at: Option<Tick>, ctx: &egui::Context) -> Self {
        let mut link = ViewLink::new(context);
        let (item, marks) = marks_of(target);
        link.set_hover(item);
        link.set_skim(at);
        let marked = marks.map(|own| {
            let mut before = None;
            link.push(|shared| before = shared.highlight.replace(own.clone()));
            (own, before)
        });
        Self {
            session,
            target: target.clone(),
            link,
            marked,
            window: ctx.viewport_id(),
            pass: ctx.cumulative_pass_nr(),
            at: ctx.pointer_latest_pos(),
        }
    }

    /// Whether the chip was not under the pointer in the last pass of its window. Asks for one more pass when the pointer
    /// moved since: that one tells.
    fn is_left(&self, ctx: &egui::Context) -> bool {
        if ctx.viewport_id() != self.window {
            return false;
        }
        let pass = ctx.cumulative_pass_nr();
        if self.pass.saturating_add(1) < pass {
            return true;
        }
        if self.pass < pass && ctx.pointer_latest_pos() != self.at {
            ctx.request_repaint();
        }
        false
    }
}

/// The one target pointed at, shared by the windows of `ctx`.
type Pointing = Arc<Mutex<Option<Pointed>>>;

/// Runs `with` on the target pointed at in `ctx`, after one the pointer left is taken back.
fn pointing<T>(ctx: &egui::Context, with: impl FnOnce(&mut Option<Pointed>) -> T) -> T {
    let id = egui::Id::new("sw_timeline_ui::pointed");
    let shared = ctx.data_mut(|data| data.get_temp_mut_or_default::<Pointing>(id).clone());
    let mut pointed = shared.lock().unwrap_or_else(PoisonError::into_inner);
    if pointed.as_ref().is_some_and(|pointed| pointed.is_left(ctx)) {
        *pointed = None;
        ctx.request_repaint();
    }
    with(&mut pointed)
}

/// The views' shared state of session `session`; `None` for one that is not open.
fn context_of(ctx: &egui::Context, commands: &Commands, session: SessionId) -> Option<ViewContext> {
    let captures = commands.captures_of(session)?;
    Some(crate::linked::view_context(ctx, captures.clock().key()))
}

/// Lights `target` of session `session` in the timeline and the views linked to it, for the pass a chip that leads there
/// is under the pointer.
///
/// An item is outlined as under the pointer, items in a row are marked, and a line shows where in time it starts. A whole
/// track and a source have no mark there.
pub fn point_at(ctx: &egui::Context, commands: &Commands, (session, target): (SessionId, &TargetOwned)) {
    pointing(ctx, |pointed| {
        if let Some(same) = pointed.as_mut().filter(|now| now.session == session && now.target == *target) {
            same.window = ctx.viewport_id();
            same.pass = ctx.cumulative_pass_nr();
            same.at = ctx.pointer_latest_pos();
            return;
        }
        // the last one first: it puts back what was marked before it
        *pointed = None;
        let Some(context) = context_of(ctx, commands, session) else {
            return;
        };
        let is_timed = !matches!(target, TargetOwned::Track(_) | TargetOwned::Source(_));
        let place = is_timed.then(|| commands.target_place(session, target)).flatten();
        let at = place.map(|(range, _)| Tick(range.start.raw()));
        *pointed = Some(Pointed::new((session, target), &context, at, ctx));
        ctx.request_repaint();
    });
}

/// Whether the pointer is over `target` of session `session` in a view, or over another chip that leads to it.
pub fn is_pointed(ctx: &egui::Context, commands: &Commands, (session, target): (SessionId, &TargetOwned)) -> bool {
    let by_chip = pointing(ctx, |pointed| {
        let pointed = pointed.as_ref()?;
        Some((pointed.session == session && pointed.target == *target, pointed.link.id()))
    });
    if by_chip.is_some_and(|(same, _)| same) {
        return true;
    }
    let Some(context) = context_of(ctx, commands, session) else {
        return false;
    };
    let Shared { hover, skim, .. } = context.get().1;
    let own = by_chip.map(|(_, id)| id);
    // what a chip marks is not under the pointer itself
    let item = hover.filter(|hover| own.is_none() || hover.by != own).map(|hover| hover.item);
    let time = skim.filter(|skim| own.is_none() || skim.by != own).map(|skim| skim.at);
    is_under(target, item, time)
}

/// The item of `target` to outline, and its items to mark: more than a selection holds are not marked.
fn marks_of(target: &TargetOwned) -> (Option<ItemRef>, Option<Highlight>) {
    match target {
        TargetOwned::Item(item) => (Some(*item), None),
        TargetOwned::Items { first, count } => {
            let few = usize::try_from(count.get()).is_ok_and(|count| count <= SELECTION_ITEMS_MAX);
            let ordinals = first.ordinal..first.ordinal.saturating_add(u64::from(count.get()));
            (Some(*first), few.then(|| Highlight::new((first.run, first.track), ordinals.collect())))
        }
        _ => (None, None),
    }
}

/// Whether `target` is under a pointer that is over `item`, at `time`.
fn is_under(target: &TargetOwned, item: Option<ItemRef>, time: Option<Tick>) -> bool {
    let on = |track: TrackRef| item.is_some_and(|item| item.run == track.run && item.track == track.track);
    let within = |range: &TimeRange| time.is_some_and(|at| (range.start.raw()..=range.end.raw()).contains(&at.0));
    match target {
        TargetOwned::Item(own) => item == Some(*own),
        TargetOwned::Items { first, count } => {
            let end = first.ordinal.saturating_add(u64::from(count.get()));
            on(TrackRef { run: first.run, track: first.track }) && item.is_some_and(|item| (first.ordinal..end).contains(&item.ordinal))
        }
        TargetOwned::Track(track) => on(*track),
        TargetOwned::Stretch { track, range } => on(*track) && within(range),
        TargetOwned::Range(range) => within(range),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::ww_si::{Count, Nanos};
    use sw_api::sw_api_types::{RunId, SessionTime, TrackId};

    const TRACK: TrackRef = TrackRef { run: RunId { record: [1; 16], nonce: 1 }, track: TrackId(7) };

    fn item(ordinal: u64) -> ItemRef {
        ItemRef { run: TRACK.run, track: TRACK.track, ordinal }
    }

    fn range(start: i64, end: i64) -> TimeRange {
        let at = |ns| SessionTime::new(Nanos::new(ns));
        TimeRange { start: at(start), end: at(end) }
    }

    #[test]
    fn a_target_is_lit_by_the_pointer_over_it_alone() {
        let other = ItemRef { track: TrackId(8), ..item(5) };
        let at = Some(Tick(15));
        let items = TargetOwned::Items { first: item(4), count: Count::new(2) };
        assert!(is_under(&items, Some(item(5)), at));
        assert!(!is_under(&items, Some(item(6)), at), "past its last");
        assert!(!is_under(&items, Some(other), at), "another lane");
        assert!(is_under(&TargetOwned::Track(TRACK), Some(item(9)), None));
        let stretch = TargetOwned::Stretch { track: TRACK, range: range(10, 20) };
        assert!(is_under(&stretch, Some(item(9)), at));
        assert!(!is_under(&stretch, Some(other), at));
        assert!(!is_under(&stretch, Some(item(9)), Some(Tick(21))));
        assert!(is_under(&TargetOwned::Range(range(10, 20)), None, at));
        assert!(!is_under(&TargetOwned::Range(range(10, 20)), None, None), "no pointer");
    }

    #[test]
    fn a_target_no_longer_pointed_at_gives_back_what_was_marked_before() {
        let egui = egui::Context::default();
        let context = ViewContext::new(sw_capture::SessionClock::new([1; 16], Tick(0)).key());
        let before = Highlight::new((TRACK.run, TRACK.track), vec![1]);
        context.update(|shared| shared.highlight = Some(before.clone())).expect("no window is set");
        let target = TargetOwned::Items { first: item(4), count: Count::new(2) };
        let pointed = Pointed::new((SessionId(1), &target), &context, Some(Tick(3)), &egui);
        let lit = context.get().1;
        assert_eq!(lit.highlight, Some(Highlight::new((TRACK.run, TRACK.track), vec![4, 5])));
        assert_eq!((lit.hover.map(|h| h.item), lit.skim.map(|s| s.at)), (Some(item(4)), Some(Tick(3))));
        drop(pointed);
        let dark = context.get().1;
        assert_eq!((dark.highlight, dark.hover, dark.skim), (Some(before), None, None));
    }
}

//! A link's chip and its target light up together (AI-28): [point_at] marks the target in the linked views while the
//! pointer is over the chip, and [is_pointed] tells a chip that the pointer is over its target there. The timeline takes
//! the mark back too ([sweep]), as a chip that is no longer drawn cannot. A target whose link was followed stays lit for
//! a while without the pointer ([light]).

use eventfull_view::{Highlight, SELECTION_ITEMS_MAX, Shared, ViewContext, ViewLink};
use sw_across::{Across, WindowId};
use sw_api::sw_api_types::ww_si::Millis;
use sw_api::sw_api_types::{ItemRef, SessionId, TargetOwned, TimeRange, TrackRef};
use sw_capture::Tick;
use sw_commands::Commands;

/// How long a mark stays without a pass of its chip's window, by the clock of another window; the window itself draws
/// again as late, where nothing else makes it.
const AGE_MAX: Millis<u64> = Millis::new(1_000);
/// The age at which that window is asked to draw.
const AGE_HALF: Millis<u64> = Millis::new(500);

/// How long the target of a followed link is lit.
const LIT: Millis<u64> = Millis::new(2_000);

/// The target the pointer is over on a chip, marked in the linked views until it leaves. Dropped, it takes back what it
/// marked.
struct Pointed {
    session: SessionId,
    target: TargetOwned,
    /// Its part in the views' shared state: the item under the pointer and the time.
    link: ViewLink,
    /// The items it marked, and those marked before.
    marked: Option<(Highlight, Option<Highlight>)>,
    /// The time it marks; `None` while it is not known.
    time: Option<Tick>,
    /// Where and when the chip was last under the pointer: the window, its pass, and the pointer.
    window: WindowId,
    pass: u64,
    at: Option<egui::Pos2>,
    /// Since when the other windows see the chip not drawn again, each by its own clock.
    seen: Vec<(WindowId, Millis<u64>)>,
    /// Until when it is lit whatever the pointer does, on the clock of all windows: its link was followed.
    lit_until: Option<Millis<u64>>,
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
            time: at,
            window: WindowId::of(ctx),
            pass: ctx.cumulative_pass_nr(),
            at: ctx.pointer_latest_pos(),
            seen: Vec::new(),
            lit_until: None,
        }
    }

    /// The chip is under the pointer in this pass of `ctx`; the time of its target is `at`, once it is known.
    fn renew(&mut self, at: Option<Tick>, ctx: &egui::Context) {
        if self.time.is_none() && at.is_some() {
            self.time = at;
            self.link.set_skim(at);
            ctx.request_repaint();
        }
        self.window = WindowId::of(ctx);
        self.pass = ctx.cumulative_pass_nr();
        self.at = ctx.pointer_latest_pos();
        self.seen.clear();
    }

    /// Whether the chip was not under the pointer in the last pass of its window. Asks for one more pass, which tells: at
    /// once when the pointer moved since.
    fn is_left(&mut self, ctx: &egui::Context) -> bool {
        if let Some(until) = self.lit_until {
            let rest = until.saturating_sub(sw_panels::window_time(ctx));
            if rest > Millis::new(0) {
                ctx.request_repaint_after(rest.into());
                return false;
            }
            // a chip still under the pointer marks it anew
            Across::of(ctx).wake_window(self.window);
            return true;
        }
        if WindowId::of(ctx) != self.window {
            return self.is_outlived(ctx);
        }
        let pass = ctx.cumulative_pass_nr();
        if self.pass.saturating_add(1) < pass {
            return true;
        }
        if self.pass < pass {
            if ctx.pointer_latest_pos() == self.at {
                ctx.request_repaint_after(AGE_MAX.into());
            } else {
                ctx.request_repaint();
            }
        }
        false
    }

    /// Whether the chip's window drew nothing for [AGE_MAX] of the clock of `ctx`, another window: it closed. Asks that
    /// window to draw once half of it is over.
    fn is_outlived(&mut self, ctx: &egui::Context) -> bool {
        let (own, now) = (WindowId::of(ctx), sw_panels::window_time(ctx));
        let since = self.seen.iter().find(|(window, _)| *window == own).map(|(_, since)| *since);
        let since = since.unwrap_or_else(|| {
            self.seen.push((own, now));
            now
        });
        let age = now.saturating_sub(since);
        if age >= AGE_MAX {
            return true;
        }
        if age >= AGE_HALF {
            Across::of(ctx).wake_window(self.window);
        }
        ctx.request_repaint_after(AGE_HALF.into());
        false
    }
}

/// The one target pointed at, in whichever window.
#[derive(Default)]
struct Pointing(Option<Pointed>);

/// Runs `with` on the target pointed at in `ctx`, after one the pointer left is taken back.
fn pointing<T>(ctx: &egui::Context, with: impl FnOnce(&mut Option<Pointed>) -> T) -> T {
    Across::of(ctx).with(|Pointing(pointed)| {
        if pointed.as_mut().is_some_and(|pointed| pointed.is_left(ctx)) {
            *pointed = None;
            ctx.request_repaint();
        }
        with(pointed)
    })
}

/// Takes back the mark of a chip the pointer left, for a frame of the timeline: the chip may be scrolled away, or its tile
/// closed.
pub(super) fn sweep(ctx: &egui::Context) {
    pointing(ctx, |_| ());
}

/// The views' shared state of session `session`; `None` for one that is not open.
fn context_of(ctx: &egui::Context, commands: &Commands, session: SessionId) -> Option<ViewContext> {
    let captures = commands.captures_of(session)?;
    Some(sw_linked_ui::linked::view_context(ctx, captures.clock().key()))
}

/// Lights `target` of session `session` in the timeline and the views linked to it, for the pass a chip that leads there
/// is under the pointer.
///
/// An item is outlined as under the pointer, items in a row are marked, and a line shows where in time it starts. A whole
/// track and a source have no mark there.
pub fn point_at(ctx: &egui::Context, commands: &Commands, (session, target): (SessionId, &TargetOwned)) {
    let at = start_of(commands, (session, target));
    let context = context_of(ctx, commands, session);
    pointing(ctx, |pointed| {
        if let Some(same) = pointed.as_mut().filter(|now| now.session == session && now.target == *target) {
            same.renew(at, ctx);
            return;
        }
        // the last one first: it puts back what was marked before it
        *pointed = None;
        let Some(context) = &context else {
            return;
        };
        *pointed = Some(Pointed::new((session, target), context, at, ctx));
        ctx.request_repaint();
    });
}

/// Lights `target` of session `session` for [LIT], as its link was followed.
pub(super) fn light(ctx: &egui::Context, commands: &Commands, (session, target): (SessionId, &TargetOwned)) {
    point_at(ctx, commands, (session, target));
    let until = sw_panels::window_time(ctx).saturating_add(LIT);
    Across::of(ctx).with(|Pointing(pointed)| {
        if let Some(pointed) = pointed {
            pointed.lit_until = Some(until);
        }
    });
    ctx.request_repaint_after(LIT.into());
}

/// Whether the pointer is over `target` of session `session` in a view, or over another chip that leads to it.
pub fn is_pointed(ctx: &egui::Context, commands: &Commands, (session, target): (SessionId, &TargetOwned)) -> bool {
    let by_chip = pointing(ctx, |pointed| {
        let pointed = pointed.as_ref()?;
        Some((pointed.session == session && pointed.target == *target, pointed.link.id()))
    });
    let Some(context) = context_of(ctx, commands, session) else {
        return by_chip.is_some_and(|(same, _)| same);
    };
    // the chip shows what the views hold, and what a chip marked shows in them
    sw_linked_ui::linked::draws(ctx, context.clock()).end(ctx);
    if by_chip.is_some_and(|(same, _)| same) {
        return true;
    }
    let Shared { hover, skim, .. } = context.get().1;
    let own = by_chip.map(|(_, id)| id);
    // what a chip marks is not under the pointer itself
    let item = hover.filter(|hover| own.is_none() || hover.by != own).map(|hover| hover.item);
    let time = skim.filter(|skim| own.is_none() || skim.by != own).map(|skim| skim.at);
    is_under(target, item, time)
}

/// When `target` of session `session` starts, as far as it is known without a wait for a file; `None` for a whole track and
/// a source.
fn start_of(commands: &Commands, (session, target): (SessionId, &TargetOwned)) -> Option<Tick> {
    let start = match target {
        TargetOwned::Time(at) => *at,
        TargetOwned::Range(range) | TargetOwned::Stretch { range, .. } => range.start,
        TargetOwned::Track(_) | TargetOwned::Source(_) | TargetOwned::Unknown(_) => return None,
        TargetOwned::Item(_) | TargetOwned::Items { .. } | TargetOwned::Entry(_) | TargetOwned::Area { .. } | TargetOwned::Shape(_) => {
            commands.place_known(session, target)?.0.start
        }
    };
    Some(Tick(start.raw()))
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
        let context = ViewContext::new(sw_session_clock::SessionClock::new([1; 16], Tick(0)).key());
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

    /// Whether a pass of `window` of `egui` at `time` finds the chip of `pointed` left.
    fn is_left_at(egui: &egui::Context, pointed: &mut Pointed, (window, time): (egui::ViewportId, f64)) -> bool {
        let info = egui::ViewportInfo::default();
        let input = egui::RawInput {
            viewport_id: window,
            viewports: core::iter::once((window, info)).collect(),
            time: Some(time),
            ..egui::RawInput::default()
        };
        egui.begin_pass(input);
        let is_left = pointed.is_left(egui);
        egui.end_pass().textures_delta.clear();
        is_left
    }

    #[test]
    fn a_mark_of_a_window_that_closed_goes_by_the_clock_of_another() {
        let egui = egui::Context::default();
        let context = ViewContext::new(sw_session_clock::SessionClock::new([1; 16], Tick(0)).key());
        let mut pointed = Pointed::new((SessionId(1), &TargetOwned::Item(item(4))), &context, None, &egui);
        let other = egui::ViewportId::from_hash_of("another window");
        assert!(!is_left_at(&egui, &mut pointed, (other, 5.0)), "seen for the first time");
        assert!(!is_left_at(&egui, &mut pointed, (other, 5.9)));
        pointed.renew(None, &egui);
        assert!(!is_left_at(&egui, &mut pointed, (other, 6.1)), "its window drew the chip again");
        assert!(!is_left_at(&egui, &mut pointed, (other, 6.9)));
        assert!(is_left_at(&egui, &mut pointed, (other, 7.2)), "its window draws no more");
    }
}

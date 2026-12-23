//! The timeline's selection and window in the session's shared view (AI-28). What a link, the palette or a followed
//! agent selects or shows there, the active timeline takes: it selects the same and glides to the range. Where the
//! person leaves the timeline goes the other way once it rests, so the view tells what the person sees, and a link
//! followed a second time moves the timeline back. The cursor goes by [crate::cursor].
//!
//! No loop: a value heard is applied only when it is neither the one heard before nor the timeline's own coming back
//! ([Echo]), and where the timeline comes to rest after it applied one is not sent. A person who holds a button on the
//! lanes wins: what is heard meanwhile is not applied, and their own place is sent when they let go.
//!
//! A link's chip and its target light up together: [point_at] marks the target in the linked views while the pointer is
//! over the chip, and [is_pointed] tells a chip that the pointer is over its target there.

use crate::drawn::Drawn;
use eventfull_time::FloatSecs;
use eventfull_view::{Highlight, SELECTION_ITEMS_MAX, Selection, Shared, ViewContext, ViewLink, ViewState};
use std::sync::{Arc, Mutex, PoisonError};
use sw_api::sw_api_types::ww_si::Nanos;
use sw_api::sw_api_types::{
    ItemRef, SELECTION_MAX, SelectionOwned, SessionId, SessionTime, TRACKS_SHOWN_MAX, TargetOwned, TimeRange, TrackRef, ViewStateOwned,
};
use sw_api::sw_session_api::ChangeKind;
use sw_capture::eventfull_store::Store;
use sw_capture::{Tick, TickSpan};
use sw_commands::Commands;
use sw_panels::{Api, Changes, Failed, Started};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Promise, Spec};
use ww_api::prelude::MaxLen;

/// The timeline's part in the shared view of the session it draws.
#[derive(Default)]
pub(crate) struct Shown {
    /// The session followed; another one starts anew.
    session: Option<SessionId>,
    feed: Option<Feed<ViewStateOwned, Failed, Changes>>,
    selection: Part<Selection, SelectionOwned>,
    window: Part<TimeRange, TimeRange>,
}

/// One value of the timeline, `L`, and the same in the shared view, `S`.
struct Part<L, S> {
    /// Where the timeline rested when the two last agreed; `None` before, and when the person's own place goes first.
    rested: Option<L>,
    echo: Echo<S>,
    /// The timeline moves to a value heard: where it comes to rest is not the person's.
    moves: bool,
    calls: Started<()>,
}

impl<L, S> Default for Part<L, S> {
    fn default() -> Self {
        Self {
            rested: None,
            echo: Echo::default(),
            moves: false,
            calls: Started::with_max(1),
        }
    }
}

/// Which values of the shared view are news to the timeline.
#[derive(Debug)]
struct Echo<S> {
    /// The value read last; `None` before the first read.
    heard: Option<S>,
    /// The timeline's own value on its way to the view, until it is read back.
    sent: Option<S>,
}

impl<S> Default for Echo<S> {
    fn default() -> Self {
        Self { heard: None, sent: None }
    }
}

impl<S: PartialEq + Clone> Echo<S> {
    /// Takes the value read `now`; whether it is news, set by another than this timeline. The first is where the view
    /// stood before, no news.
    fn hear(&mut self, now: &S) -> bool {
        // a read under way while a value was sent may still give the one before it
        if self.heard.as_ref() == Some(now) {
            return false;
        }
        let first = self.heard.replace(now.clone()).is_none();
        let own = self.sent.take().as_ref() == Some(now);
        !first && !own
    }

    /// Whether a value may be sent: one at a time, and none before the first read.
    fn is_free(&self) -> bool {
        self.heard.is_some() && self.sent.is_none()
    }

    /// Notes that `value` goes to the view; whether it has to, being another than the view holds.
    fn send(&mut self, value: &S) -> bool {
        if self.heard.as_ref() == Some(value) {
            return false;
        }
        self.sent = Some(value.clone());
        true
    }
}

impl<L: PartialEq, S: PartialEq + Clone> Part<L, S> {
    /// Takes the value read `now`: whether the timeline moves to it. While the person `holds` the lanes it does not, and
    /// where they leave it is sent, moved or not.
    fn hear(&mut self, now: &S, holds: bool) -> bool {
        let news = self.echo.hear(now);
        if news && holds {
            self.rested = None;
        }
        self.moves |= news && !holds;
        news && !holds
    }

    /// The timeline rests at `at`, which is `shared` in the view: the value to send, if the person moved it there.
    fn rest(&mut self, at: L, shared: impl FnOnce(&L) -> S) -> Option<S> {
        if core::mem::take(&mut self.moves) {
            self.rested = Some(at);
            return None;
        }
        if self.rested.as_ref() == Some(&at) || !self.echo.is_free() {
            return None;
        }
        let value = shared(&at);
        self.rested = Some(at);
        self.echo.send(&value).then_some(value)
    }

    /// Why the last send failed, once. A place refused is not sent again until the person moves on.
    fn failed(&mut self) -> Option<String> {
        let failure = self.calls.poll().into_iter().find_map(Result::err)?;
        self.echo.sent = None;
        Some(failure.to_string())
    }
}

impl Shown {
    /// A frame of `drawn`, just drawn on the session `commands` show: takes what the shared view holds anew, and sends
    /// through `api` where the timeline rests, `moving` false. Why a send failed, once. Of a project's timelines the active one takes and
    /// sends.
    pub(crate) fn frame(
        &mut self,
        ctx: &egui::Context,
        api: Option<&Api>,
        (commands, drawn, moving): (&Commands, &mut Drawn, bool),
    ) -> Option<String> {
        let api = api?;
        let session = commands.focused();
        if self.session != Some(session) {
            *self = Self { session: Some(session), ..Self::default() };
        }
        let feed = self.feed.get_or_insert_with(|| sw_panels::following(api.clone(), |kind| *kind == ChangeKind::View));
        let read = feed.poll(ctx, || view(api)).into_iter().filter_map(Result::ok).last();
        let failed = self.selection.failed().or_else(|| self.window.failed());
        let holds = held(ctx, drawn.lanes_area);
        let leads = drawn.view.leads();
        if holds {
            // the person takes over a move under way
            (self.selection.moves, self.window.moves) = (false, false);
        }
        let mut applied = Ok(());
        if let Some(read) = read {
            // one that does not lead only notes what the view holds
            applied = self.take(ctx, &read, (&mut drawn.view, holds || !leads));
        }
        if !leads {
            // another timeline is what the person sees: this one's place is sent anew once it leads again
            self.selection.rested = None;
            self.window.rested = None;
        } else if !moving && !holds && !drawn.view.gliding() {
            self.send(api, &drawn.view, commands.captures().store());
        }
        if !self.selection.calls.is_empty() || !self.window.calls.is_empty() {
            ctx.request_repaint();
        }
        let failed = failed.map(|why| format!("the view did not take what the timeline shows: {why}"));
        failed.or_else(|| applied.err().map(|why| format!("the timeline did not go where the view is: {why}")))
    }

    /// Moves `view` to what is new in `read`, unless it is held.
    fn take(&mut self, ctx: &egui::Context, read: &ViewStateOwned, (view, held): (&mut ViewState, bool)) -> Result<(), String> {
        let before = self.window.echo.heard;
        if self.selection.hear(&read.selection, held) {
            view.select(selection_of(&read.selection));
            ctx.request_repaint();
        }
        let range = read.visible.range;
        if self.window.hear(&range, held)
            && let Some(span) = target(range, before)
        {
            // lets go of the live edge or a playhead, as a pan of the person does
            view.pan(FloatSecs::of(0.0)).map_err(|e| e.to_string())?;
            view.fit(span).map_err(|e| e.to_string())?;
            ctx.request_repaint();
        }
        Ok(())
    }

    /// Sends the selection and the window of `view`, over `store`, where the person moved them.
    fn send(&mut self, api: &Api, view: &ViewState, store: &Store) {
        if let Some(selection) = self.selection.rest(view.selection().clone(), |own| shared_selection(own, store)) {
            let call = |caller: sw_api::Caller| async move { caller.view().select(&caller.cx(), selection).await.map_err(Failed::from) };
            // one call at a time: none waits, as nothing is sent before the last came back
            if self.selection.calls.start(|| sw_panels::spawn(api, "timeline.selection", call)).is_err() {
                (self.selection.rested, self.selection.echo.sent) = (None, None);
            }
        }
        let Ok(visible) = view.visible() else { return };
        if let Some(range) = self.window.rest(range_of(visible), |own| *own) {
            let call = |caller: sw_api::Caller| async move { caller.view().show(&caller.cx(), range, None).await.map_err(Failed::from) };
            if self.window.calls.start(|| sw_panels::spawn(api, "timeline.window", call)).is_err() {
                (self.window.rested, self.window.echo.sent) = (None, None);
            }
        }
    }
}

/// The session's shared view, on `api`'s runtime.
fn view(api: &Api) -> Promise<ViewStateOwned, Failed> {
    api.run(Spec::read("view.get"), |root, cx| async move { Ok(root.view().get(&cx).await?) })
}

/// Whether the person holds a button pressed on `lanes`.
fn held(ctx: &egui::Context, lanes: egui::Rect) -> bool {
    ctx.input(|input| input.pointer.any_down() && input.pointer.press_origin().is_some_and(|at| lanes.contains(at)))
}

/// The span to fit for `range` of the shared view, which showed `before`: its middle for a range as long as that, so
/// the zoom stays. `None` for the empty range of a view nobody moved yet.
fn target(range: TimeRange, before: Option<TimeRange>) -> Option<TickSpan> {
    let length = |range: TimeRange| range.end.raw().saturating_sub(range.start.raw());
    let long = length(range);
    if long <= 0 {
        return None;
    }
    if before.is_some_and(|before| length(before) == long) {
        return Some(TickSpan::instant(Tick(range.start.raw().saturating_add(long / 2))));
    }
    span_of(range)
}

/// `range` in ticks of the session's clock, one a nanosecond; `None` for one that ends before it starts.
fn span_of(range: TimeRange) -> Option<TickSpan> {
    TickSpan::new(Tick(range.start.raw()), Tick(range.end.raw()))
}

/// `span` in session time.
fn range_of(span: TickSpan) -> TimeRange {
    let at = |tick: Tick| SessionTime::new(Nanos::new(tick.0));
    TimeRange { start: at(span.start()), end: at(span.end()) }
}

/// What the timeline selects for `shared`: its items and its range on its tracks, on every track when it names none.
/// Tracks alone select nothing there.
fn selection_of(shared: &SelectionOwned) -> Selection {
    let items = Selection::new(shared.items.iter().copied(), None);
    match shared.range.and_then(span_of) {
        Some(range) if shared.tracks.is_empty() => items.with_range(range),
        Some(range) => items.with_range_on(range, shared.tracks.iter().map(|track| track.track)),
        None => items,
    }
}

/// The timeline's selection `own` for the shared view: a track of `store` stands for itself in each run that has it. Of
/// more items or tracks than the view holds, the first.
fn shared_selection(own: &Selection, store: &Store) -> SelectionOwned {
    let tracks = own.tracks().unwrap_or_default().iter();
    let tracks = tracks.flat_map(|&track| sw_jobs::runs_over(store, track).into_iter().map(move |run| TrackRef { run, track }));
    SelectionOwned {
        items: MaxLen::new(own.items().iter().copied().take(SELECTION_MAX).collect()).expect("cut to SELECTION_MAX"),
        range: own.range().map(range_of),
        tracks: MaxLen::new(tracks.take(TRACKS_SHOWN_MAX).collect()).expect("cut to TRACKS_SHOWN_MAX"),
    }
}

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
    use sw_api::sw_api_types::ww_si::Count;
    use sw_api::sw_api_types::{RunId, TrackId};

    const TRACK: TrackRef = TrackRef { run: RunId { record: [1; 16], nonce: 1 }, track: TrackId(7) };

    fn item(ordinal: u64) -> ItemRef {
        ItemRef { run: TRACK.run, track: TRACK.track, ordinal }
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

    fn range(start: i64, end: i64) -> TimeRange {
        range_of(TickSpan::new(Tick(start), Tick(end)).expect("in order"))
    }

    /// A window that read `at` first and rests there.
    fn resting(at: u8) -> Part<u8, u8> {
        let mut part = Part::default();
        assert!(!part.hear(&at, false), "where the view stood before is no news");
        assert_eq!(part.rest(at, |own| *own), None, "the view holds it");
        part
    }

    #[test]
    fn a_value_applied_is_not_sent_back() {
        let mut part = resting(1);
        assert!(part.hear(&2, false), "another moved the view");
        // the timeline fits it with a margin, so it rests at another value
        assert_eq!(part.rest(3, |own| *own), None);
        assert_eq!(part.rest(3, |own| *own), None);
        assert_eq!(part.rest(4, |own| *own), Some(4), "the person moved on");
    }

    #[test]
    fn a_value_sent_is_not_applied_when_it_comes_back() {
        let mut part = resting(1);
        assert_eq!(part.rest(2, |own| *own), Some(2));
        assert!(!part.hear(&1, false), "a read from before the send");
        assert_eq!(part.rest(3, |own| *own), None, "one at a time");
        assert!(!part.hear(&2, false), "its own");
        assert_eq!(part.rest(3, |own| *own), Some(3));
        assert!(part.hear(&1, false), "a link followed again moves the timeline back");
    }

    #[test]
    fn a_person_who_drags_wins() {
        let mut part = resting(1);
        assert!(!part.hear(&2, true), "the drag goes on");
        assert_eq!(part.rest(1, |own| *own), Some(1), "the view is told where the person is, moved or not");
    }

    #[test]
    fn a_range_as_long_as_before_keeps_the_zoom() {
        assert_eq!(target(range(10, 20), Some(range(0, 10))), Some(TickSpan::instant(Tick(15))));
        assert_eq!(target(range(10, 40), Some(range(0, 10))), TickSpan::new(Tick(10), Tick(40)));
        assert_eq!(target(range(0, 0), None), None, "nobody moved the view yet");
    }

    #[test]
    fn a_selection_of_the_view_covers_the_tracks_it_names() {
        let mut shared = SelectionOwned {
            items: MaxLen::new(Vec::new()).expect("empty"),
            range: Some(range(1, 5)),
            tracks: MaxLen::new(Vec::new()).expect("empty"),
        };
        let every = selection_of(&shared);
        assert_eq!((every.range(), every.tracks()), (TickSpan::new(Tick(1), Tick(5)), None));
        let track = sw_api_types::TrackId(7);
        let run = sw_api_types::RunId { record: [1; 16], nonce: 1 };
        shared.tracks = MaxLen::new(vec![TrackRef { run, track }]).expect("one");
        assert_eq!(selection_of(&shared).tracks(), Some(&[track][..]));
    }
}

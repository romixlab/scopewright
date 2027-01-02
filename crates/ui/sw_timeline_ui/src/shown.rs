//! The timeline's selection and window in the session's shared view (AI-28). What a link, the palette or a followed
//! agent selects or shows there, the active timeline takes: it selects the same and glides to the range. Where the
//! person leaves the timeline goes the other way once it rests, so the view tells what the person sees, and a link
//! followed a second time moves the timeline back. The cursor goes by [crate::cursor].
//!
//! No loop: a value heard is applied only when it is neither the one heard before, nor where the timeline stands, nor
//! the place of a timeline of the session coming back ([Echo], [Told]), and where the timeline comes to rest after it
//! applied one is not sent. One asked for again is applied though it was heard before, as by a second click on a link
//! while the timeline follows a recording ([Commands::shown_again]). A person who holds a button on the lanes wins: what
//! is heard meanwhile is not applied, and their own place is sent when they let go.
//!
//! A link followed to a place also moves the playhead and lights its target ([follow]).
//!
//! The lanes of what is shown or selected come on screen too ([lanes]).

mod follow;
mod lanes;
mod pointed;

pub use pointed::{is_pointed, point_at};

use crate::drawn::Drawn;
use eventfull_time::FloatSecs;
use eventfull_view::{Selection, ViewState};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_across::Across;
use sw_api::sw_api_types::ww_si::Nanos;
use sw_api::sw_api_types::{SELECTION_MAX, SelectionOwned, SessionId, SessionTime, TRACKS_SHOWN_MAX, TimeRange, TrackRef, ViewStateOwned};
use sw_api::sw_session_api::ChangeKind;
use sw_areas_ui::comment::{Followed, tell_followed};
use sw_capture::eventfull_store::Store;
use sw_capture::{Tick, TickSpan};
use sw_commands::{Commands, Led};
use sw_panels::{Api, Changes, Failed, Started};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Promise, Spec};
use ww_api::prelude::MaxLen;

/// The timeline's part in the shared view of the session it draws.
#[derive(Default)]
pub(crate) struct Shown {
    /// The session followed; another one starts anew.
    session: Option<SessionId>,
    /// Tells the session that this timeline goes where its view is moved.
    led: Option<Led>,
    /// How often the view was asked for what it held already, as of the last read; `None` before the first.
    asked: Option<(u64, u64)>,
    /// The tracks the view showed as of the last read; `None` before the first.
    tracks: Option<Vec<TrackRef>>,
    /// The lanes on their way on screen.
    bring: Option<lanes::Bring>,
    feed: Option<Feed<ViewStateOwned, Failed, Changes>>,
    selection: Part<Selection, SelectionOwned>,
    window: Part<TimeRange, TimeRange>,
    /// Where it stands while it moves by itself, as a comment on an area asks (TL-364).
    followed: Option<Arc<Followed>>,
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
    /// Takes the value read `now`; whether it is news, set by another than the timelines, which sent `told`, or asked for
    /// `again`. The first is where the view stood before, no news.
    fn hear(&mut self, (now, again): (&S, bool), told: &mut Vec<S>) -> bool {
        // a read under way while a value was sent may still give the one before it
        if self.heard.as_ref() == Some(now) {
            return again;
        }
        let first = self.heard.replace(now.clone()).is_none();
        self.sent = None;
        if let Some(own) = told.iter().position(|value| value == now) {
            // those sent before it were overwritten unread
            told.drain(..=own);
            return again;
        }
        if !first {
            told.clear();
        }
        !first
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
    /// Takes the value read `now`, asked for `again` or not: whether the timeline, which `stands` there and sent `told`,
    /// moves to it. One it stands at already does not move it. While the person `holds` the lanes it does not either, and
    /// where they leave it is sent, moved or not.
    fn hear(&mut self, (now, again): (&S, bool), (stands, told): (Option<&S>, &mut Vec<S>), holds: bool) -> bool {
        let news = self.echo.hear((now, again), told) && stands != Some(now);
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

/// Whether the timeline's lanes are on screen in a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lanes {
    /// They were just drawn.
    Drawn,
    /// The timeline's page or window is hidden: nobody holds them, and none is brought on screen before they are drawn.
    Unseen,
}

impl Shown {
    /// A frame of `drawn`, whose `lanes` are on screen or not, on the session `commands` show: takes what the shared view
    /// holds anew, and sends through `api` where the timeline rests, `moving` false. Why a send failed, once.
    ///
    /// Of a project's timelines only the active one does. One that takes the lead starts anew: it keeps its place and
    /// sends it.
    pub(crate) fn frame(
        &mut self,
        ctx: &egui::Context,
        api: Option<&Api>,
        (commands, drawn, moving): (&Commands, &mut Drawn, bool),
        lanes: Lanes,
    ) -> Option<String> {
        pointed::sweep(ctx);
        let api = api?;
        let session = commands.focused();
        if !self.leads(drawn.view.leads(), session) {
            return None;
        }
        self.led.get_or_insert_with(|| commands.lead_view());
        let feed = self.feed.get_or_insert_with(|| sw_panels::following(api.clone(), |kind| *kind == ChangeKind::View));
        let read = feed.poll(ctx, || view(api)).into_iter().filter_map(Result::ok).last();
        let failed = self.selection.failed().or_else(|| self.window.failed());
        let holds = lanes == Lanes::Drawn && held(ctx, drawn.lanes_area);
        if holds {
            // the person takes over a move under way
            (self.selection.moves, self.window.moves) = (false, false);
            self.bring = None;
        }
        let told = told(ctx, session);
        let captures = commands.captures();
        let mut applied = Ok(());
        if let Some(read) = read {
            let asked = commands.shown_again(session);
            let before = self.asked.replace(asked).unwrap_or(asked);
            let again = (asked.0 != before.0, asked.1 != before.1);
            let is_first = self.window.echo.heard.is_none();
            applied = self.take(ctx, (&read, again, &told), (&mut drawn.view, captures.store(), holds));
            let went = self.follow(ctx, (commands, session, &read), (&mut drawn.view, holds, is_first));
            applied = applied.and(went);
        }
        self.scroll(ctx, (session, captures.store()), drawn, lanes);
        if !moving && !holds && !drawn.view.gliding() {
            self.send((api, &told), &drawn.view, captures.store());
        }
        self.followed = standing(&drawn.view).filter(|_| moving).map(|now| tell_followed(ctx, session, now));
        self.await_calls(ctx);
        let failed = failed.map(|why| format!("the view did not take what the timeline shows: {why}"));
        failed.or_else(|| applied.err().map(|why| format!("the timeline did not go where the view is: {why}")))
    }

    /// Goes nowhere for now, as the start page stands in the timeline's place; it starts anew after that.
    pub(crate) fn step_back(&mut self) {
        *self = Self::default();
    }

    /// Asks for a frame while a call of its own has no answer.
    fn await_calls(&self, ctx: &egui::Context) {
        if !self.selection.calls.is_empty() || !self.window.calls.is_empty() {
            ctx.request_repaint();
        }
    }

    /// Whether the timeline `leads` its project's. One that does not, and one of another session than `session` before,
    /// starts anew.
    fn leads(&mut self, leads: bool, session: SessionId) -> bool {
        if !leads {
            *self = Self::default();
        } else if self.session != Some(session) {
            *self = Self { session: Some(session), ..Self::default() };
        }
        leads
    }

    /// Goes on with the lanes on their way on screen, once `lanes` are drawn: first the one of `store` that the list of
    /// lanes of `session` asked for.
    fn scroll(&mut self, ctx: &egui::Context, (session, store): (SessionId, &Store), drawn: &mut Drawn, lanes: Lanes) {
        if let Some(track) = crate::lane_list::wanted(ctx, session) {
            self.bring = lanes::Bring::new(&[track], store);
        }
        let Some(bring) = self.bring.as_mut().filter(|_| lanes == Lanes::Drawn) else {
            return;
        };
        if bring.step(drawn) {
            ctx.request_repaint();
        } else {
            self.bring = None;
        }
    }

    /// Moves `view`, over `store`, to what is new in `read` or was asked for `again`, the selection and the window, unless
    /// the person `holds` it.
    fn take(
        &mut self,
        ctx: &egui::Context,
        (read, again, told): (&ViewStateOwned, (bool, bool), &Mutex<Told>),
        (view, store, holds): (&mut ViewState, &Store, bool),
    ) -> Result<(), String> {
        let range = read.visible.range;
        let selected = shared_selection(view.selection(), store);
        let stands = view.visible().ok().map(range_of);
        // a timeline that went elsewhere on its own no longer shows what the view held
        let before = if again.1 { stands } else { self.window.echo.heard };
        let (selects, shows) = {
            let mut told = locked(told);
            let selects = self.selection.hear((&read.selection, again.0), (Some(&selected), &mut told.selection), holds);
            (selects, self.window.hear((&range, again.1), (stands.as_ref(), &mut told.window), holds))
        };
        let tracks = self.tracks.replace(read.visible.tracks.to_vec());
        if !holds {
            let asked = asked_tracks(read, tracks.as_deref(), selects || again.0);
            self.bring = lanes::Bring::new(&asked, store).or(self.bring.take());
        }
        if selects {
            view.select(selection_of(&read.selection));
            ctx.request_repaint();
        }
        if shows && let Some(span) = target(range, before) {
            // lets go of the live edge or a playhead, as a pan of the person does
            view.pan(FloatSecs::of(0.0)).map_err(|e| e.to_string())?;
            view.fit(span).map_err(|e| e.to_string())?;
            ctx.request_repaint();
        }
        Ok(())
    }

    /// Sends the selection and the window of `view`, over `store`, where the person moved them, and notes them in `told`.
    fn send(&mut self, (api, told): (&Api, &Mutex<Told>), view: &ViewState, store: &Store) {
        if let Some(selection) = self.selection.rest(view.selection().clone(), |own| shared_selection(own, store)) {
            let sent = selection.clone();
            let call = |caller: sw_api::Caller| async move { caller.view().select(&caller.cx(), sent).await.map_err(Failed::from) };
            // one call at a time: none waits, as nothing is sent before the last came back
            if self.selection.calls.start(|| sw_panels::spawn(api, "timeline.selection", call)).is_err() {
                (self.selection.rested, self.selection.echo.sent) = (None, None);
            } else {
                tell(&mut locked(told).selection, selection);
            }
        }
        let Ok(visible) = view.visible() else { return };
        if let Some(range) = self.window.rest(range_of(visible), |own| *own) {
            let call =
                |caller: sw_api::Caller| async move { caller.view().show(&caller.cx(), range, None).await.map(drop).map_err(Failed::from) };
            if self.window.calls.start(|| sw_panels::spawn(api, "timeline.window", call)).is_err() {
                (self.window.rested, self.window.echo.sent) = (None, None);
            } else {
                tell(&mut locked(told).window, range);
            }
        }
    }
}

/// The tracks to bring on screen for `read`: those it shows that were not among the ones shown `before`, else those of its
/// selection when that is `selected` anew. None for the first read, where the view stood already.
fn asked_tracks(read: &ViewStateOwned, before: Option<&[TrackRef]>, selected: bool) -> Vec<TrackRef> {
    let Some(before) = before else { return Vec::new() };
    let shown = read.visible.tracks.iter().copied();
    let new: Vec<TrackRef> = shown.filter(|track| !before.contains(track)).collect();
    if !new.is_empty() || !selected {
        return new;
    }
    let mut tracks = read.selection.tracks.to_vec();
    for item in read.selection.items.iter() {
        let track = TrackRef { run: item.run, track: item.track };
        if !tracks.contains(&track) {
            tracks.push(track);
        }
    }
    tracks
}

/// Most values a timeline sent that are kept until they are read back.
const TOLD_MAX: usize = 8;

/// What the timelines of one session sent to its view and did not read back yet, oldest first. A timeline that takes the
/// lead tells by it that a value still on its way is the last leader's place, not one to go to.
#[derive(Default)]
struct Told {
    selection: Vec<SelectionOwned>,
    window: Vec<TimeRange>,
}

/// What the timelines of each session sent, in all windows.
#[derive(Default)]
struct Sent(HashMap<SessionId, Arc<Mutex<Told>>>);

/// What the timelines of `session` in all windows sent.
fn told(ctx: &egui::Context, session: SessionId) -> Arc<Mutex<Told>> {
    Across::of(ctx).with(|Sent(sent)| Arc::clone(sent.entry(session).or_default()))
}

fn locked(told: &Mutex<Told>) -> MutexGuard<'_, Told> {
    told.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Adds `value` to those `told`; past [TOLD_MAX] the oldest goes.
fn tell<S>(told: &mut Vec<S>, value: S) {
    if told.len() >= TOLD_MAX {
        told.remove(0);
    }
    told.push(value);
}

/// The session's shared view, on `api`'s runtime.
fn view(api: &Api) -> Promise<ViewStateOwned, Failed> {
    api.run(Spec::read("view.get"), |root, cx| async move { Ok(root.view().get(&cx).await?) })
}

/// Whether the person holds a button pressed on `lanes`.
pub(crate) fn held(ctx: &egui::Context, lanes: egui::Rect) -> bool {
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

/// Where `view` stands: its cursor and its window.
fn standing(view: &ViewState) -> Option<Followed> {
    let cursor = view.cursor().map(|tick| SessionTime::new(Nanos::new(tick.0)));
    Some(Followed { cursor, visible: range_of(view.visible().ok()?) })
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

#[cfg(test)]
mod tests {
    use super::*;

    fn range(start: i64, end: i64) -> TimeRange {
        range_of(TickSpan::new(Tick(start), Tick(end)).expect("in order"))
    }

    /// A timeline's window and what the timelines sent.
    #[derive(Default)]
    struct Timeline {
        part: Part<u8, u8>,
        told: Vec<u8>,
    }

    impl Timeline {
        /// One that read `at` first and rests there.
        fn resting(at: u8) -> Self {
            let mut timeline = Self::default();
            assert!(!timeline.hear(at), "where the view stood before is no news");
            assert_eq!(timeline.rest(at), None, "the view holds it");
            timeline
        }

        /// Whether it moves to `now`, standing elsewhere.
        fn hear(&mut self, now: u8) -> bool {
            self.part.hear((&now, false), (None, &mut self.told), false)
        }

        /// What it sends, resting at `at`.
        fn rest(&mut self, at: u8) -> Option<u8> {
            let sent = self.part.rest(at, |own| *own);
            sent.into_iter().for_each(|value| tell(&mut self.told, value));
            sent
        }
    }

    #[test]
    fn a_value_applied_is_not_sent_back() {
        let mut timeline = Timeline::resting(1);
        assert!(timeline.hear(2), "another moved the view");
        // the timeline fits it with a margin, so it rests at another value
        assert_eq!(timeline.rest(3), None);
        assert_eq!(timeline.rest(3), None);
        assert_eq!(timeline.rest(4), Some(4), "the person moved on");
    }

    #[test]
    fn a_value_sent_is_not_applied_when_it_comes_back() {
        let mut timeline = Timeline::resting(1);
        assert_eq!(timeline.rest(2), Some(2));
        assert!(!timeline.hear(1), "a read from before the send");
        assert_eq!(timeline.rest(3), None, "one at a time");
        assert!(!timeline.hear(2), "its own");
        assert_eq!(timeline.rest(3), Some(3));
        assert!(timeline.hear(1), "a link followed again moves the timeline back");
    }

    #[test]
    fn a_timeline_that_takes_the_lead_keeps_its_place_and_sends_it() {
        let mut last = Timeline::resting(1);
        assert_eq!(last.rest(2), Some(2));
        // the lead changes while that place is on its way
        let mut next = Timeline { told: last.told, ..Timeline::default() };
        assert!(!next.hear(1), "where the view stood before");
        assert_eq!(next.rest(5), Some(5), "its own place");
        assert!(!next.hear(2), "the last leader's place moves nothing");
        assert!(!next.hear(5), "its own comes back");
        assert!(next.hear(2), "a link to that place does");
    }

    #[test]
    fn a_value_the_timeline_stands_at_moves_nothing() {
        let mut timeline = Timeline::resting(1);
        assert!(!timeline.part.hear((&2, false), (Some(&2), &mut timeline.told), false), "it is there");
        assert_eq!(timeline.rest(2), None, "the view holds it");
        assert_eq!(timeline.rest(3), Some(3), "the person's next move is sent");
    }

    #[test]
    fn a_value_asked_for_again_moves_a_timeline_that_left_on_its_own() {
        let mut timeline = Timeline::resting(1);
        assert!(timeline.hear(2), "a link is followed");
        assert_eq!(timeline.rest(2), None);
        assert!(!timeline.hear(2), "read once more");
        assert!(timeline.part.hear((&2, true), (Some(&7), &mut timeline.told), false), "followed again");
        assert!(!timeline.part.hear((&2, true), (Some(&2), &mut timeline.told), false), "it is there");
    }

    #[test]
    fn a_person_who_drags_wins() {
        let mut timeline = Timeline::resting(1);
        assert!(!timeline.part.hear((&2, false), (None, &mut timeline.told), true), "the drag goes on");
        assert_eq!(timeline.rest(1), Some(1), "the view is told where the person is, moved or not");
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

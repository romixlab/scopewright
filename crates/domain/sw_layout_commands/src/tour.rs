//! What the scripts that play started change of the view and the tiles (SCR-13): the caption with its Next button, the hand of
//! the person that takes the view from them, and the tiles, put back once play left the last stretch.

use crate::{LayoutHost, LayoutSession, layouts};
use core::future::poll_fn;
use std::sync::Arc;
use sw_api_types::{ActorId, EntryRef, SessionId};
use sw_recording::RecordedSession as _;
use sw_session::{Mover, WaitNumber};
use sw_session_api::ChangeKind;
use sw_session_host::lock::locked;
use sw_tiling::Back;
use sw_view_api::{CAPTION_MAX, CaptionOwned, ViewError};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// The task that waits until the tiles are back.
const TASK: &str = "sw-tour-tiles";
/// Why a second call does not wait for Next.
const WAITS_ALREADY: &str = "another script waits for Next in this project: one at a time";
/// Why a call that waited for Next ends without it.
const WAIT_OVER: &str = "the wait for Next ended: the project closed, or the caller left";
/// Why a script of play arranges no tiles.
const HELD_OFF: &str =
    "the person moved the view or a tile by hand: a script that play started moves neither until play starts the next one";

/// Takes that the run of `actor` entered the stretch `entry` of `session`.
pub fn began<H: LayoutHost>(process: &H, session: &H::Session, entry: EntryRef, _actor: ActorId) {
    let now = process.clock().now();
    locked(process.tiling()).enter(session.id(), entry, now);
}

/// Takes that play left the stretch `entry` of `session`.
pub fn ended<H: LayoutHost>(process: &H, session: &H::Session, entry: EntryRef) {
    let now = process.clock().now();
    let (back, tiler) = {
        let mut tiling = locked(process.tiling());
        (tiling.leave(session.id(), entry, now), tiling.tiler.clone())
    };
    let orders = match back {
        None => return,
        Some(Back::Layout(put_back)) => return put_back(),
        Some(Back::Desks(orders)) => orders,
    };
    let Some(tiler) = tiler else { return };
    // ordered here, before the next stretch orders anything
    let shown: Vec<_> = orders.into_iter().map(|order| tiler.arrange(order)).collect();
    let work = async move {
        for shown in shown {
            // refused while the person drags a tile: theirs stays
            let _refused = shown.await;
        }
    };
    if let Err(error) = process.tasks().spawn(TASK, Box::pin(work)) {
        let why = error.to_string();
        logweaver_marks::warn!(name: "tour.tiles", "nobody waits for the tiles a tour put back: {why}", why: str = &why);
    }
}

/// The caption of `session` now.
pub fn caption<S: LayoutSession>(session: &S) -> Option<CaptionOwned> {
    session.view().caption()
}

/// Sets the caption of `session` as `by`.
pub fn say<S: LayoutSession>(session: &S, by: Mover, text: MaxLen<String, CAPTION_MAX>) -> Result<(), CallError<ViewError>> {
    session.view().say(by, text).map_err(CallError::Api)?;
    session.note(ChangeKind::View);
    Ok(())
}

/// A wait for Next, over once it drops: its call was stopped, or ended.
struct Waits<'a, S: LayoutSession> {
    session: &'a S,
    number: WaitNumber,
}

impl<S: LayoutSession> Drop for Waits<'_, S> {
    fn drop(&mut self) {
        let is_ended = self.session.view().end_wait(self.number);
        if is_ended {
            self.session.note(ChangeKind::View);
        }
    }
}

/// Shows `text` in `session` as `by`, and waits until the person pressed Next.
pub async fn wait_next<S: LayoutSession>(session: &S, by: Mover, text: MaxLen<String, CAPTION_MAX>) -> Result<(), CallError<ViewError>> {
    let (now, project) = (session.clock().now(), session.key());
    let number = session.view().wait(by, text, now).map_err(CallError::Api)?;
    let number = number.ok_or_else(|| Error::unavailable(WAITS_ALREADY))?;
    let waits = Waits { session, number };
    session.note(ChangeKind::View);
    let pressed = poll_fn(|cx| waits.session.view().poll_wait(number, cx));
    let closed = async {
        session.ended(project).await;
        false
    };
    if futures_lite::future::or(pressed, closed).await {
        Ok(())
    } else {
        Err(Error::unavailable(WAIT_OVER).into())
    }
}

/// Presses Next in `session`; without a wait nothing happens.
pub fn next<S: LayoutSession>(session: &S) {
    let now = session.clock().now();
    let is_pressed = session.view().press_next(now);
    if is_pressed {
        session.note(ChangeKind::View);
    }
}

/// The person moved the view of `session` by hand: the scripts that play started leave it to them.
pub fn take_over<S: LayoutSession>(session: &S) {
    let is_taken = session.view().take_over();
    if is_taken {
        session.publish_presence();
        session.note(ChangeKind::View);
    }
}

/// The person moved the playhead or the view of `session` by hand: whoever they follow leaves it to them until they go on.
pub fn pause_follow<S: LayoutSession>(session: &S) {
    let is_paused = session.view().pause_follow();
    if is_paused {
        follow_changed(session);
    }
}

/// Tells that whom the person follows in `session` changed: the timeline and the Agents panel say it.
pub fn follow_changed<S: LayoutSession>(session: &S) {
    session.publish_presence();
    session.note(ChangeKind::View);
    session.note(ChangeKind::Actors);
}

/// The person moved a tile of project `session` by hand.
pub(crate) fn hand_on<H: LayoutHost>(process: &H, session: SessionId) {
    let session = process.session_by_id(session);
    if let Some(session) = session {
        take_over(&*session);
    }
}

/// Whether play started `actor`, the caller of `cx`, which arranges tiles; waits until those of the last stretch are back.
///
/// # Errors
///
/// The person's hand is on the view.
pub(crate) async fn may_arrange<H: LayoutHost>(process: &H, cx: &CallContext, actor: ActorId) -> Result<bool, Error> {
    let session = process.session_of(cx)?;
    let (is_led, is_held_off) = {
        let view = session.view();
        (view.is_led(actor), view.is_held_off(actor))
    };
    if is_held_off {
        return Err(Error::unavailable(HELD_OFF));
    }
    if is_led {
        tiles_are_back(process, session.id()).await;
    }
    Ok(is_led)
}

/// Waits until the tiles that a stretch of project `session` changed are back, or the time for it passed.
async fn tiles_are_back<H: LayoutHost>(process: &H, session: SessionId) {
    loop {
        let (until, news) = {
            let mut tiling = locked(process.tiling());
            let Some(until) = tiling.goes_back(session, process.clock().now()) else {
                return;
            };
            (until, tiling.news())
        };
        let told = async {
            // the sender goes with the session: then the time ends it
            if news.await.is_err() {
                core::future::pending::<()>().await;
            }
        };
        futures_lite::future::or(told, process.clock().sleep_until(until)).await;
    }
}

/// Before `actor`, the caller of `cx`, loads a layout: when play started it, in a stretch, keeps what shows the layout of
/// now again.
///
/// # Errors
///
/// The person's hand is on the view, or the window did not say in time how it is arranged.
pub(crate) async fn before_load<H: LayoutHost>(process: &Arc<H>, cx: &CallContext, actor: ActorId) -> Result<(), Error> {
    let is_led = may_arrange(&**process, cx, actor).await?;
    let session = process.session_of(cx)?.id();
    let is_toured = is_led && locked(process.tiling()).is_toured(session);
    if !is_toured {
        return Ok(());
    }
    if let Some(before) = layouts::put_back(process).await? {
        let now = process.clock().now();
        locked(process.tiling()).load_toured(session, before, now);
    }
    Ok(())
}

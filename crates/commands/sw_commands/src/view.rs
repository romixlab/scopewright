//! `view`: the shared view of the session, held by `sw_session`.

use crate::edits;
use crate::marks;
use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{
    ActorId, ActorKind, CursorId, EntryRef, MarkerKind, SelectionOwned, SessionTime, TRACKS_SHOWN_MAX, TargetOwned, TimeRange, TrackRef,
    ViewStateOwned,
};
use sw_layout_commands::tour;
use sw_session::{Cursor, Editor, Mover, PlayAsk, Pointer, Tapes, View};
use sw_session_api::ChangeKind;
use sw_session_host::calls::{connection, invalid};
use sw_session_host::lock::locked;
use sw_view_api::{
    CAPTION_MAX, CaptionOwned, Following, GLIDE_MAX, LINK_TEXT_MAX, LinkId, LinkInfoOwned, MARKER_NAME_MAX, NOTE_MAX, PlayTold,
    PresenceOwned, StretchJump, ViewError, ViewMove,
};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, ItemStream};
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// The fastest the timeline plays, in times real time.
const SPEED_TOP: i8 = 8;

/// The `view` area, as [Commands](crate::Commands) serves it.
pub struct ViewArea<'a> {
    process: &'a Arc<Process>,
}

impl<'a> ViewArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// The caller, as the view knows it.
    fn mover(&self, cx: &CallContext) -> Result<Mover, Error> {
        let me = self.process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
        Ok(Mover { actor: me.id, kind: me.kind })
    }

    /// Notes that `by` showed another place: when a person did, their hand is on the view.
    fn shown_by(&self, cx: &CallContext, by: Mover) -> Result<(), CallError<ViewError>> {
        if by.kind == ActorKind::Person {
            hand_on(&*self.process.session(cx)?);
        }
        Ok(())
    }

    /// Changes with `choose` which tracks are muted or soloed; when that is new, the project keeps it.
    fn choose_sounds(
        &self,
        cx: &CallContext,
        choose: impl FnOnce(&mut View, Mover) -> Result<bool, ViewError>,
    ) -> Result<(), CallError<ViewError>> {
        let session = self.process.session(cx)?;
        let by = self.mover(cx)?;
        let chosen = {
            let mut view = session.view();
            let is_new = choose(&mut view, by).map_err(CallError::Api)?;
            is_new.then(|| view.sounds().clone())
        };
        let Some(chosen) = chosen else { return Ok(()) };
        session.note(ChangeKind::View);
        // another process writes the project of a read-only session: there the choice lasts as long as the session
        if session.read_only() {
            return Ok(());
        }
        let kept = session.change_tapes(|tapes| tapes.keep_sounds(&chosen));
        kept.map_err(|e| Error::internal(format!("the project does not keep the tracks muted and soloed: {e}")).into())
    }

    /// What a move of the view of `session` comes to on screen.
    fn moves(&self, session: &Session) -> ViewMove {
        if session.view().has_timeline() {
            ViewMove::Goes
        } else if self.process.focused().id == session.id {
            ViewMove::NoTimeline
        } else {
            ViewMove::OtherInFront
        }
    }

    /// Asks `ask` of the session's timeline, and wakes it.
    fn ask_play(&self, cx: &CallContext, ask: PlayAsk) -> Result<(), CallError<ViewError>> {
        let session = self.process.session(cx)?;
        let (by, now) = (self.mover(cx)?, session.clock.now());
        session.view().ask_play(by, ask, now).map_err(CallError::Api)?;
        // the timeline takes it in its next frame, which a window at rest draws only for news
        session.note(ChangeKind::View);
        Ok(())
    }
}

impl sw_view_api::View for ViewArea<'_> {
    async fn get(&self, cx: &CallContext) -> Result<ViewStateOwned, CallError<ViewError>> {
        let session = self.process.session(cx)?;
        Ok(session.view().get().clone())
    }

    async fn select(&self, cx: &CallContext, selection: SelectionOwned) -> Result<(), CallError<ViewError>> {
        let session = self.process.session(cx)?;
        let by = self.mover(cx)?;
        session.change_view(|view| view.select(by, selection)).map_err(CallError::Api)
    }

    async fn set_cursor(&self, cx: &CallContext, cursor: CursorId, at: Option<SessionTime>) -> Result<(), CallError<ViewError>> {
        let session = self.process.session(cx)?;
        let by = self.mover(cx)?;
        let cursor = Cursor::of(cursor).ok_or_else(|| invalid(0, "a cursor this build does not know"))?;
        session.change_view(|view| view.set_cursor(by, cursor, at)).map_err(CallError::Api)
    }

    async fn show(
        &self,
        cx: &CallContext,
        range: TimeRange,
        tracks: Option<MaxLen<Vec<TrackRef>, 64>>,
    ) -> Result<ViewMove, CallError<ViewError>> {
        let session = self.process.session(cx)?;
        let by = self.mover(cx)?;
        let held = session.change_view(|view| -> Result<bool, ViewError> {
            let before = view.get().visible.range;
            view.show(by, range, tracks.map(MaxLen::into_inner))?;
            Ok(before == range)
        });
        if held.map_err(CallError::Api)? {
            sw_links::window_asked_again(&**self.process, &*session);
        }
        session.publish_presence();
        Ok(self.moves(&session))
    }

    async fn mark(
        &self,
        cx: &CallContext,
        target: TargetOwned,
        name: MaxLen<String, MARKER_NAME_MAX>,
        kind: MarkerKind,
    ) -> Result<EntryRef, CallError<ViewError>> {
        let session = self.process.session(cx)?;
        if name.trim().is_empty() {
            return Err(invalid(1, "a marker's name is not blank"));
        }
        let (to, targets) =
            crate::compare::route(self.process, cx, &session, core::slice::from_ref(&target)).map_err(crate::compare::elsewhere)?;
        let target = targets.into_iter().next().expect("one target routed is one");
        let mark = |tapes: &mut Tapes, by: Editor<'_>| tapes.mark(by, &target, &name, kind);
        let placed = to.edit(cx, edits::Args::FIRST, mark, |error| {
            edits::lookup(error).map(|lookup| ViewError::Lookup { lookup })
        })?;
        crate::compare::routed(&session, &to);
        // the marker stands, whatever the store says of the data around it
        if let Err(error) = to.change_tapes(|tapes| tapes.keep_marked(placed.item)) {
            marks::not_kept_around(&error);
        }
        Ok(placed.item)
    }

    async fn link(
        &self,
        cx: &CallContext,
        target: TargetOwned,
        name: MaxLen<String, MARKER_NAME_MAX>,
    ) -> Result<MaxLen<String, LINK_TEXT_MAX>, CallError<ViewError>> {
        sw_links::link(&**self.process, cx, target, name)
    }

    async fn linked(&self, cx: &CallContext, link: LinkId) -> Result<LinkInfoOwned, CallError<ViewError>> {
        let known = sw_links::linked(&**self.process, self.process.session(cx)?.id, link);
        let mut known = known.ok_or(CallError::Api(sw_links::UNKNOWN))?;
        if let TargetOwned::Area { area, .. } = known.target {
            known.area = sw_pictures::PictureArea::new(self.process).about(cx, area)?;
        }
        Ok(known)
    }

    async fn show_link(&self, cx: &CallContext, link: LinkId) -> Result<(), CallError<ViewError>> {
        let by = self.mover(cx)?;
        sw_links::show(&**self.process, cx, by, link)?;
        self.shown_by(cx, by)
    }

    async fn show_target(&self, cx: &CallContext, target: TargetOwned) -> Result<(), CallError<ViewError>> {
        let by = self.mover(cx)?;
        crate::show_target::show_target(self.process, cx, by, &target)?;
        self.shown_by(cx, by)
    }

    async fn follow(&self, cx: &CallContext, actor: ActorId, on: bool) -> Result<(), CallError<ViewError>> {
        let session = self.process.session(cx)?;
        if self.mover(cx)?.kind != ActorKind::Person {
            return Err(Error::denied("a person alone chooses whom the view follows").into());
        }
        // one that left is still taken off
        if on {
            let Some(actor) = self.process.actors.get(actor) else {
                return Err(invalid(0, "no such actor"));
            };
            if actor.kind == ActorKind::Person {
                return Err(invalid(0, "a person moves the view at any time: only agents and programs are followed"));
            }
        }
        session.view().follow(actor, on).map_err(CallError::Api)?;
        tour::follow_changed(&*session);
        Ok(())
    }

    async fn point(
        &self,
        cx: &CallContext,
        target: Option<TargetOwned>,
        note: Option<MaxLen<String, NOTE_MAX>>,
    ) -> Result<(), CallError<ViewError>> {
        let session = self.process.session(cx)?;
        let by = self.mover(cx)?;
        let pointer = target.map(|target| Pointer { target, note });
        session.view().point(by.actor, pointer).map_err(CallError::Api)?;
        session.publish_presence();
        Ok(())
    }

    async fn presence(&self, cx: &CallContext) -> Result<Result<((), ItemStream<PresenceOwned>), ViewError>, Error> {
        let of = self.process.fixed(cx)?;
        let now = of.1.view().presence();
        let stream = locked(&of.1.presence).watch(now);
        Ok(Ok(((), self.process.items_of(connection(cx), &of, Box::pin(stream)))))
    }

    async fn play_stretch(&self, cx: &CallContext) -> Result<(), CallError<ViewError>> {
        self.ask_play(cx, PlayAsk::Stretch)
    }

    async fn jump_stretch(&self, cx: &CallContext, to: StretchJump) -> Result<(), CallError<ViewError>> {
        let ask = match to {
            StretchJump::Previous => PlayAsk::Previous,
            StretchJump::Next => PlayAsk::Next,
            StretchJump::Start => PlayAsk::Start,
            StretchJump::PreviousOnAnyLane => PlayAsk::PreviousOnAnyLane,
            StretchJump::NextOnAnyLane => PlayAsk::NextOnAnyLane,
            StretchJump::Unknown(_) => return Err(invalid(0, "a jump this build does not know")),
        };
        self.ask_play(cx, ask)?;
        if self.mover(cx)?.kind == ActorKind::Person {
            tour::pause_follow(&*self.process.session(cx)?);
        }
        Ok(())
    }

    async fn play(
        &self,
        cx: &CallContext,
        from: Option<SessionTime>,
        to: Option<SessionTime>,
        speed: i8,
    ) -> Result<(), CallError<ViewError>> {
        if speed == 0 || speed.unsigned_abs() > SPEED_TOP.unsigned_abs() {
            return Err(CallError::Api(ViewError::Speed { speed, top: SPEED_TOP }));
        }
        self.ask_play(cx, PlayAsk::Play { from, to, speed })
    }

    async fn pause(&self, cx: &CallContext) -> Result<(), CallError<ViewError>> {
        self.ask_play(cx, PlayAsk::Pause)
    }

    async fn glide(&self, cx: &CallContext, range: TimeRange, during: Millis<u32>) -> Result<ViewMove, CallError<ViewError>> {
        if range.start >= range.end {
            return Err(CallError::Api(ViewError::NoRange));
        }
        if during > GLIDE_MAX {
            return Err(CallError::Api(ViewError::GlideTooLong { max: GLIDE_MAX }));
        }
        self.ask_play(cx, PlayAsk::Glide { to: range, during })?;
        if self.mover(cx)?.kind == ActorKind::Person {
            tour::pause_follow(&*self.process.session(cx)?);
        }
        let session = self.process.session(cx)?;
        // a glide of the person's is their hand on the view: who follows the presence hears of it
        session.publish_presence();
        Ok(self.moves(&session))
    }

    async fn set_play(&self, cx: &CallContext, play: PlayTold) -> Result<(), CallError<ViewError>> {
        sw_script_track::play_told(self.process, cx, play)?;
        self.process.session(cx)?.view().told(&play);
        Ok(())
    }

    async fn caption(&self, cx: &CallContext, text: MaxLen<String, CAPTION_MAX>) -> Result<(), CallError<ViewError>> {
        let session = self.process.session(cx)?;
        tour::say(&*session, self.mover(cx)?, text)
    }

    async fn wait_next(&self, cx: &CallContext, text: MaxLen<String, CAPTION_MAX>) -> Result<(), CallError<ViewError>> {
        let session = self.process.session(cx)?;
        tour::wait_next(&*session, self.mover(cx)?, text).await
    }

    async fn captioned(&self, cx: &CallContext) -> Result<Option<CaptionOwned>, CallError<ViewError>> {
        Ok(tour::caption(&*self.process.session(cx)?))
    }

    async fn next(&self, cx: &CallContext) -> Result<(), CallError<ViewError>> {
        tour::next(&*self.process.session(cx)?);
        Ok(())
    }

    async fn take_over(&self, cx: &CallContext) -> Result<(), CallError<ViewError>> {
        hand_on(&*self.process.session(cx)?);
        Ok(())
    }

    async fn silence(&self, cx: &CallContext, tracks: MaxLen<Vec<TrackRef>, TRACKS_SHOWN_MAX>) -> Result<(), CallError<ViewError>> {
        self.choose_sounds(cx, |view, by| view.silence(by, tracks))
    }

    async fn silenced(&self, cx: &CallContext) -> Result<MaxLen<Vec<TrackRef>, TRACKS_SHOWN_MAX>, CallError<ViewError>> {
        Ok(self.process.session(cx)?.view().sounds().muted.clone())
    }

    async fn solo(&self, cx: &CallContext, tracks: MaxLen<Vec<TrackRef>, TRACKS_SHOWN_MAX>) -> Result<(), CallError<ViewError>> {
        self.choose_sounds(cx, |view, by| view.solo(by, tracks))
    }

    async fn soloed(&self, cx: &CallContext) -> Result<MaxLen<Vec<TrackRef>, TRACKS_SHOWN_MAX>, CallError<ViewError>> {
        Ok(self.process.session(cx)?.view().sounds().soloed.clone())
    }

    async fn following(&self, cx: &CallContext) -> Result<Option<Following>, CallError<ViewError>> {
        Ok(self.process.session(cx)?.view().following())
    }

    async fn pause_follow(&self, cx: &CallContext) -> Result<(), CallError<ViewError>> {
        tour::pause_follow(&*self.process.session(cx)?);
        Ok(())
    }
}

/// The person's hand is on the view of `session`: neither the scripts that play started nor whoever they follow move it.
pub(crate) fn hand_on(session: &Session) {
    tour::take_over(session);
    tour::pause_follow(session);
}

//! `view`: the shared view of the session, held by `sw_session`.

use crate::Shared;
use std::sync::Arc;
use sw_api_types::{CursorId, EntryRef, SelectionOwned, SessionTime, TargetOwned, TimeRange, TrackRef, ViewStateOwned};
use sw_session::{Cursor, Mover, Pointer};
use sw_view_api::{MARKER_NAME_MAX, MarkerKind, NOTE_MAX, PresenceOwned, ViewError};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, ItemStream};
use ww_api::prelude::MaxLen;
use ww_api::ww_error::CommonErrorOwned;
use ww_si::Index;

/// Most callers that follow the presence at once; one more replaces the oldest.
pub const PRESENCE_WATCHERS_MAX: usize = 16;

/// The `view` area, as [Commands](crate::Commands) serves it.
pub struct ViewArea<'a> {
    shared: &'a Arc<Shared>,
}

impl<'a> ViewArea<'a> {
    pub(crate) fn new(shared: &'a Arc<Shared>) -> Self {
        Self { shared }
    }

    /// The caller, as the view knows it.
    fn mover(&self, cx: &CallContext) -> Result<Mover, Error> {
        let me = self.shared.actors.me(crate::connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
        Ok(Mover { actor: me.id, kind: me.kind })
    }
}

impl sw_view_api::View for ViewArea<'_> {
    async fn get(&self, _cx: &CallContext) -> Result<ViewStateOwned, CallError<ViewError>> {
        Ok(self.shared.view().get().clone())
    }

    async fn select(&self, cx: &CallContext, selection: SelectionOwned) -> Result<(), CallError<ViewError>> {
        let by = self.mover(cx)?;
        self.shared.view().select(by, selection).map_err(CallError::Api)
    }

    async fn set_cursor(&self, cx: &CallContext, cursor: CursorId, at: Option<SessionTime>) -> Result<(), CallError<ViewError>> {
        let by = self.mover(cx)?;
        let cursor = Cursor::of(cursor).ok_or_else(|| invalid(0, "a cursor this build does not know"))?;
        self.shared.view().set_cursor(by, cursor, at).map_err(CallError::Api)
    }

    async fn show(
        &self,
        cx: &CallContext,
        range: TimeRange,
        tracks: Option<MaxLen<Vec<TrackRef>, 64>>,
    ) -> Result<(), CallError<ViewError>> {
        let by = self.mover(cx)?;
        self.shared.view().show(by, range, tracks.map(MaxLen::into_inner)).map_err(CallError::Api)?;
        self.shared.publish_presence();
        Ok(())
    }

    async fn mark(
        &self,
        _cx: &CallContext,
        _target: TargetOwned,
        _name: MaxLen<String, MARKER_NAME_MAX>,
        _kind: MarkerKind,
    ) -> Result<EntryRef, CallError<ViewError>> {
        // TODO(PLAT-8): a marker is a user item of the project, written to the eventfull store.
        Err(Error::unimplemented("view.mark").into())
    }

    async fn point(
        &self,
        cx: &CallContext,
        target: Option<TargetOwned>,
        note: Option<MaxLen<String, NOTE_MAX>>,
    ) -> Result<(), CallError<ViewError>> {
        let by = self.mover(cx)?;
        let pointer = target.map(|target| Pointer { target, note });
        self.shared.view().point(by.actor, pointer).map_err(CallError::Api)?;
        self.shared.publish_presence();
        Ok(())
    }

    async fn presence(&self, _cx: &CallContext) -> Result<Result<((), ItemStream<PresenceOwned>), ViewError>, Error> {
        let now = self.shared.view().presence();
        let stream = crate::locked(&self.shared.presence).watch(now);
        Ok(Ok(((), Box::pin(stream))))
    }
}

/// Argument `arg` of the call (from 0) is invalid, for `reason`.
fn invalid(arg: u8, reason: &str) -> CallError<ViewError> {
    let reason = MaxLen::new(reason.to_owned()).expect("a short reason");
    CallError::Common(CommonErrorOwned::InvalidArgument { arg: Index::new(arg), reason })
}

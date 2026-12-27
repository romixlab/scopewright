//! `session.history`: the caller's entries taken back and done again, and the feed of what changed.

use super::{Reply, edit_in};
use crate::edits::Args;
use crate::following;
use crate::lane_checks::Before;
use crate::process::Process;
use crate::undo_next;
use std::sync::Arc;
use sw_api_types::EntryRef;
use sw_api_types::eventfull_core::UndoKinds;
use sw_session::{Editor, ItemError, Tapes};
use sw_session_api::{Change, ChangeKind, Revision, SessionError};
use sw_session_host::calls::connection;
use wire_weaver::CallContext;
use wire_weaver::call::{Error, ItemStream};
use wire_weaver::stream::{Cursor, Positioned};

/// The `history` level of `session`, as [Commands](crate::Commands) serves it.
pub struct HistoryLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> HistoryLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// The kinds of edits that the caller's undo and redo step over, as the settings say now.
    fn stepped_over(&self, cx: &CallContext) -> Reply<UndoKinds> {
        let session = self.process.session(cx)?;
        let me = self.process.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
        Ok(undo_next::stepped_over(self.process, session.id, me.kind))
    }

    /// Takes entries back or does them again by `edit`, and tells the scripts whose text that changed.
    async fn back(
        &self,
        (cx, is_redo): (&CallContext, bool),
        edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<EntryRef, ItemError>,
    ) -> Reply<()> {
        let session = self.process.session(cx)?;
        let me = self.process.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
        let before = Before::of(&session);
        let made = edit_in(&session, cx, Args::FIRST, edit)?;
        let store = Arc::clone(session.tapes().captures().store());
        if !store.paths_changed_by(made).is_empty() {
            session.note(ChangeKind::Data);
            crate::data_settings::follow(self.process, &session);
        }
        sw_scripts::project_changed(&**self.process, &session, me.id).await;
        before.settle(self.process, &session, (me.id, connection(cx), is_redo));
        // the entry may have chosen a look
        self.process.looks.moved();
        Ok(())
    }
}

impl sw_session_api::history::History for HistoryLevel<'_> {
    async fn undo(&self, cx: &CallContext) -> Reply<()> {
        let over = self.stepped_over(cx)?;
        self.back((cx, false), |tapes, by| tapes.undo_over(by, over)).await
    }

    async fn redo(&self, cx: &CallContext) -> Reply<()> {
        let over = self.stepped_over(cx)?;
        self.back((cx, true), |tapes, by| tapes.redo_over(by, over)).await
    }

    async fn revert(&self, cx: &CallContext, entry: EntryRef) -> Reply<()> {
        self.back((cx, false), |tapes, by| tapes.revert(by, entry)).await
    }

    async fn changes(
        &self,
        cx: &CallContext,
        after: Option<Revision>,
    ) -> Result<Result<((), ItemStream<Positioned<Change>>), SessionError>, Error> {
        let of = self.process.fixed(cx)?;
        let changes = of.1.feed.changes(after)?;
        Ok(Ok(((), following::follow(self.process, connection(cx), &of, changes))))
    }

    async fn changes_resume(&self, cx: &CallContext, cursor: Cursor) -> Result<ItemStream<Positioned<Change>>, Error> {
        let of = self.process.fixed(cx)?;
        let changes = of.1.feed.resume(cursor)?;
        Ok(following::follow(self.process, connection(cx), &of, changes))
    }
}

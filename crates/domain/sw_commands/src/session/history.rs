//! `session.history`: the caller's entries taken back and done again, and the feed of what changed.

use super::{Reply, edit_in};
use crate::calls::connection;
use crate::edits::Args;
use crate::following;
use crate::process::Process;
use std::sync::Arc;
use sw_api_types::EntryRef;
use sw_session::Tapes;
use sw_session_api::{Change, Revision, SessionError};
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
}

impl sw_session_api::history::History for HistoryLevel<'_> {
    async fn undo(&self, cx: &CallContext) -> Reply<()> {
        edit_in(&self.process.session(cx), cx, Args::FIRST, Tapes::undo).map(drop)
    }

    async fn redo(&self, cx: &CallContext) -> Reply<()> {
        edit_in(&self.process.session(cx), cx, Args::FIRST, Tapes::redo).map(drop)
    }

    async fn revert(&self, cx: &CallContext, entry: EntryRef) -> Reply<()> {
        edit_in(&self.process.session(cx), cx, Args::FIRST, |tapes, by| tapes.revert(by, entry)).map(drop)
    }

    async fn changes(
        &self,
        cx: &CallContext,
        after: Option<Revision>,
    ) -> Result<Result<((), ItemStream<Positioned<Change>>), SessionError>, Error> {
        let session = self.process.session(cx);
        let changes = session.feed.changes(after)?;
        Ok(Ok(((), following::follow(self.process, connection(cx), session.id, changes))))
    }

    async fn changes_resume(&self, cx: &CallContext, cursor: Cursor) -> Result<ItemStream<Positioned<Change>>, Error> {
        let session = self.process.session(cx);
        let changes = session.feed.resume(cursor)?;
        Ok(following::follow(self.process, connection(cx), session.id, changes))
    }
}

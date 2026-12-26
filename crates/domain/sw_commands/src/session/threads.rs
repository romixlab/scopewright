//! `session.threads`: comment threads and markers of the caller's session: listed, written and edited.

use super::{Reply, SessionArea, edit_in, worded};
use crate::compare;
use crate::edits::Args;
use crate::process::Process;
use crate::threads_area;
use std::sync::Arc;
use sw_api_types::eventfull_core::CommentOwned;
use sw_api_types::{EntryRef, MarkerKind, TargetOwned, ThreadState};
use sw_session_api::{COMMENT_MAX, ENTRIES_MAX, TAG_MAX, TAGS_MAX, TARGETS_MAX, ThreadPageOwned, ThreadQueryOwned, UserItemPageOwned};
use sw_session_host::calls::invalid;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Index;
use ww_si::units::Item;

/// The `threads` level of `session`, as [Commands](crate::Commands) serves it.
pub struct ThreadsLevel<'a> {
    /// The area it is a level of, whose helpers it shares.
    area: SessionArea<'a>,
}

impl<'a> ThreadsLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { area: SessionArea::new(process) }
    }
}

impl sw_session_api::threads::Threads for ThreadsLevel<'_> {
    async fn list(&self, cx: &CallContext, query: ThreadQueryOwned, after: Option<EntryRef>, limit: u16) -> Reply<ThreadPageOwned> {
        let session = self.area.session(cx)?;
        if limit == 0 {
            return Err(invalid(2, "a page holds at least one thread"));
        }
        Ok(session.tapes().threads(&query, after, usize::from(limit)))
    }

    async fn user_items(&self, cx: &CallContext, after: Option<EntryRef>, limit: u16) -> Reply<UserItemPageOwned> {
        let session = self.area.session(cx)?;
        if limit == 0 {
            return Err(invalid(1, "a page holds at least one item"));
        }
        Ok(session.tapes().user_items(after, usize::from(limit)))
    }

    async fn comment(
        &self,
        cx: &CallContext,
        targets: MaxLen<Vec<TargetOwned>, TARGETS_MAX>,
        text: MaxLen<String, COMMENT_MAX>,
        tags: MaxLen<Vec<MaxLen<String, TAG_MAX>>, TAGS_MAX>,
    ) -> Reply<EntryRef> {
        worded(1, &text)?;
        let tags = tags.into_inner().into_iter().map(MaxLen::into_inner).collect();
        let comment = CommentOwned { text: text.into_inner(), tags, state: None };
        let from = self.area.session(cx)?;
        if let Some(area) = threads_area::area_in(&targets)? {
            return threads_area::comment(self.area.process, cx, &from, (area, comment)).await;
        }
        let (targets, outlines) = sw_areas::outlined(targets.into_inner())?;
        let (to, targets) = compare::route(self.area.process, cx, &from, &targets)?;
        let outlines = sw_areas::seated(outlines, &targets);
        let placed = edit_in(&to, cx, Args::FIRST, |tapes, by| tapes.comment_with(by, &targets, comment, &outlines))?;
        compare::routed(&from, &to);
        Ok(placed.item)
    }

    async fn reply(
        &self,
        cx: &CallContext,
        thread: EntryRef,
        text: MaxLen<String, COMMENT_MAX>,
        state: Option<ThreadState>,
    ) -> Reply<EntryRef> {
        if state.is_none() {
            worded(1, &text)?;
        }
        Ok(self.area.edit(cx, |tapes, by| tapes.reply(by, thread, &text, state))?.item)
    }

    async fn resolve(&self, cx: &CallContext, thread: EntryRef, resolved: bool) -> Reply<EntryRef> {
        let state = if resolved { ThreadState::Resolved } else { ThreadState::Reopened };
        Ok(self.area.edit(cx, |tapes, by| tapes.reply(by, thread, "", Some(state)))?.item)
    }

    async fn edit(
        &self,
        cx: &CallContext,
        post: EntryRef,
        read_at: Option<EntryRef>,
        text: MaxLen<String, COMMENT_MAX>,
        tags: MaxLen<Vec<MaxLen<String, TAG_MAX>>, TAGS_MAX>,
    ) -> Reply<()> {
        worded(2, &text)?;
        let tags = tags.into_inner().into_iter().map(MaxLen::into_inner).collect();
        let args = Args { targets: 0, text: 2, tags: 3 };
        self.area
            .edit_at(cx, args, |tapes, by| tapes.edit_comment(by, post, read_at, &text, tags))
            .map(drop)
    }

    async fn add_targets(
        &self,
        cx: &CallContext,
        thread: EntryRef,
        read_at: Option<EntryRef>,
        targets: MaxLen<Vec<TargetOwned>, TARGETS_MAX>,
    ) -> Reply<()> {
        let args = Args { targets: 2, ..Args::FIRST };
        self.area.edit_at(cx, args, |tapes, by| tapes.add_targets(by, thread, read_at, &targets)).map(drop)
    }

    async fn remove_target(&self, cx: &CallContext, thread: EntryRef, read_at: Option<EntryRef>, index: Index<Item, u8>) -> Reply<()> {
        let args = Args { targets: 2, ..Args::FIRST };
        self.area.edit_at(cx, args, |tapes, by| tapes.remove_target(by, thread, read_at, index)).map(drop)
    }

    async fn edit_items(
        &self,
        cx: &CallContext,
        entries: MaxLen<Vec<EntryRef>, ENTRIES_MAX>,
        text: MaxLen<String, COMMENT_MAX>,
    ) -> Reply<()> {
        worded(1, &text)?;
        self.area.edit(cx, |tapes, by| tapes.edit_items(by, &entries, &text)).map(drop)
    }

    async fn delete_items(&self, cx: &CallContext, entries: MaxLen<Vec<EntryRef>, ENTRIES_MAX>) -> Reply<()> {
        self.area.edit(cx, |tapes, by| tapes.delete_items(by, &entries)).map(drop)
    }

    async fn set_marker_kind(&self, cx: &CallContext, marker: EntryRef, kind: MarkerKind) -> Reply<()> {
        self.area.edit(cx, |tapes, by| tapes.set_marker_kind(by, marker, kind)).map(drop)
    }
}

//! The project's comment threads as `session.threads.list` lists them (MRK-5): eventfull's threads, their targets on
//! the command API.

use super::read::{PAGE_TEXT_MAX, cut, span_of};
use crate::tapes::Tapes;
use sw_api_types::EntryRef;
use sw_capture::eventfull_store::{Openness, Post, Thread, ThreadFilter};
use sw_session_api::{PostInfoOwned, REPLIES_MAX, THREADS_PAGE_MAX, ThreadInfoOwned, ThreadPageOwned, ThreadQueryOwned};
use ww_api::prelude::MaxLen;
use ww_si::Count;

impl Tapes {
    /// The threads of the project `query` names after the thread `after`, by the id of their first comment, at most
    /// `limit` of them.
    pub fn threads(&self, query: &ThreadQueryOwned, after: Option<EntryRef>, limit: usize) -> ThreadPageOwned {
        let limit = limit.clamp(1, THREADS_PAGE_MAX);
        let filter = ThreadFilter {
            state: query.resolved.map(|resolved| if resolved { Openness::Resolved } else { Openness::Open }),
            author: query.author,
            tag: query.tag.as_ref().map(|tag| tag.as_str().to_owned()),
            text: query.text.as_ref().map(|text| text.as_str().to_owned()),
            on: None,
        };
        let mut threads = self.captures().store().project().threads(&filter);
        threads.sort_by_key(|thread| thread.root.id);
        let mut rest = threads.into_iter().filter(|thread| after.is_none_or(|after| thread.root.id > after)).peekable();
        let (mut listed, mut text) = (Vec::new(), 0);
        while let Some(thread) = rest.next_if(|thread| listed.is_empty() || text + text_len(thread) <= PAGE_TEXT_MAX) {
            text += text_len(&thread);
            listed.push(self.thread_info(&thread));
            if listed.len() == limit {
                break;
            }
        }
        let next = rest.peek().and_then(|_| listed.last()).map(|thread: &ThreadInfoOwned| thread.root.id);
        ThreadPageOwned {
            threads: MaxLen::new(listed).expect("at most the limit of a page"),
            next,
        }
    }

    /// `thread` as `session.threads.list` lists it.
    fn thread_info(&self, thread: &Thread) -> ThreadInfoOwned {
        let older = thread.replies.len().saturating_sub(REPLIES_MAX);
        let replies = thread.replies[older..].iter().map(post_info).collect();
        let tags = thread.root.comment.tags.iter().take(sw_session_api::TAGS_MAX).map(|tag| cut(tag)).collect();
        ThreadInfoOwned {
            root: post_info(&thread.root),
            tags: MaxLen::new(tags).expect("at most TAGS_MAX were taken"),
            targets: MaxLen::new(self.targets_of(&thread.anchors)).expect("at most TARGETS_MAX were taken"),
            range: span_of(&self.captures().placement(), &thread.anchors),
            resolved: thread.is_resolved(),
            replies: MaxLen::new(replies).expect("at most REPLIES_MAX were taken"),
            older: Count::new(u32::try_from(older).unwrap_or(u32::MAX)),
        }
    }
}

/// `post` as `session.threads.list` lists it, what another program wrote longer than its limits cut.
fn post_info(post: &Post) -> PostInfoOwned {
    PostInfoOwned {
        id: post.id,
        changed: post.edited.as_ref().map_or(post.made, |edited| edited.version),
        actor: post.author.id,
        author: post.author.name.as_deref().map(cut),
        text: cut(&post.comment.text),
        state: post.comment.state,
    }
}

/// The bytes of text of `thread` a page holds: its first comment and the replies it lists.
fn text_len(thread: &Thread) -> usize {
    let replies = thread.replies.iter().rev().take(REPLIES_MAX);
    thread.root.comment.text.len() + replies.map(|reply| reply.comment.text.len()).sum::<usize>()
}

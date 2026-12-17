//! `session`: the one session of the process, its tapes through [sw_session::Tapes], its jobs and what changed in it.
//!
//! A project opens, saves and closes through [crate::project], and its comments and markers are edited through
//! [crate::edits] (PLAT-8). Its jobs are long commands in the background, such as a spectrogram (TL-10). More sessions, sources and decoders answer `unimplemented` until their features land; each
//! names its feature.

use crate::calls::{invalid, tape_error};
use crate::edits::{self, Args, Made};
use crate::lock::locked;
use crate::project;
use crate::shared::{SESSION, Shared};
use crate::sources::{source_info, streaming};
use std::sync::Arc;
use sw_api_types::{EntryRef, LimitError, SessionId, SessionTime, TAPE_NAME_MAX, TapeId, TargetOwned, ThreadState, TrackRef};
use sw_session::{Editor, ItemError, TakeBackError, Tape, Tapes, ThreadError};
use sw_session_api::{
    Attached, AttachmentId, COMMENT_MAX, Change, DecoderParamsOwned, ENTRIES_MAX, FilePathOwned, JOBS_MAX, JobId, JobInfoOwned,
    ProjectPathOwned, Revision, SESSIONS_MAX, SOURCES_MAX, SPECTROGRAMS_MAX, SessionError, SessionInfoOwned, SourceInfoOwned,
    SpectrogramInfo, SpectrogramSettings, TAG_MAX, TAGS_MAX, TAPES_MAX, TARGETS_MAX, TapeInfoOwned, ThreadPageOwned, ThreadQueryOwned,
    UserItemPageOwned,
};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, ItemStream};
use wire_weaver::stream::{Cursor, Positioned};
use ww_api::prelude::MaxLen;
use ww_si::Index;
use ww_si::units::Item;

/// The name of a session that has no project yet.
pub const UNTITLED: &str = "untitled";

const _: () = assert!(sw_session::TAPES_MAX <= TAPES_MAX, "every tape of the session fits in `session.tapes`");

/// Why the browser computes no spectrogram.
#[cfg(target_arch = "wasm32")]
const NO_SPECTROGRAMS: &str = "the web build reads no sound tracks yet";

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// The `session` area, as [Commands](crate::Commands) serves it.
pub struct SessionArea<'a> {
    shared: &'a Arc<Shared>,
}

impl<'a> SessionArea<'a> {
    pub(crate) fn new(shared: &'a Arc<Shared>) -> Self {
        Self { shared }
    }

    fn info(&self) -> SessionInfoOwned {
        let saved = locked(&self.shared.project).as_ref().and_then(|project| project.saved().cloned());
        let untitled = || MaxLen::new(UNTITLED.to_owned()).expect("the name is short");
        SessionInfoOwned {
            id: SESSION,
            name: saved.as_ref().map_or_else(untitled, |saved| saved.name.clone()),
            path: saved.map(|saved| ProjectPathOwned(saved.path)),
            unsaved: self.shared.tapes().unstored(),
        }
    }

    /// Runs `edit` of the project's comments and markers as the caller.
    fn edit<T: Made>(&self, cx: &CallContext, edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<T, ItemError>) -> Reply<T> {
        self.edit_at(cx, Args::FIRST, edit)
    }

    /// [Self::edit] of a command that takes its targets, text and tags as `args` says.
    fn edit_at<T: Made>(
        &self,
        cx: &CallContext,
        args: Args,
        edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<T, ItemError>,
    ) -> Reply<T> {
        self.shared.edit(cx, args, edit, |error| match error {
            ItemError::TakeBack(TakeBackError::Nothing) => Some(SessionError::NothingToUndo),
            ItemError::Thread(ThreadError::Conflict) => Some(SessionError::Conflict),
            ItemError::Thread(ThreadError::TooManyTargets) => {
                let max = u32::try_from(TARGETS_MAX).expect("the limit fits u32");
                Some(SessionError::Limit { limit: LimitError::TooMany { max } })
            }
            other => edits::lookup(other).map(|lookup| SessionError::Lookup { lookup }),
        })
    }
}

/// Refuses a blank text of a comment or marker, the argument `arg` of its command.
fn worded(arg: u8, text: &str) -> Reply<()> {
    if text.trim().is_empty() {
        Err(invalid(arg, "the text is not blank"))
    } else {
        Ok(())
    }
}

/// `tape` as `session.tapes` lists it.
fn tape_info(tape: &Tape) -> TapeInfoOwned {
    TapeInfoOwned {
        tape: tape.id(),
        name: tape_name(tape),
        start: tape.start(),
        end: tape.end(),
    }
}

/// The name of `tape` on the wire.
pub(crate) fn tape_name(tape: &Tape) -> MaxLen<String, TAPE_NAME_MAX> {
    tape.name().clone()
}

impl sw_session_api::Session for SessionArea<'_> {
    async fn list(&self, _cx: &CallContext) -> Result<MaxLen<Vec<SessionInfoOwned>, SESSIONS_MAX>, Error> {
        Ok(MaxLen::new(vec![self.info()]).expect("one session"))
    }

    async fn current(&self, _cx: &CallContext) -> Reply<SessionInfoOwned> {
        Ok(self.info())
    }

    async fn attach(&self, _cx: &CallContext, session: SessionId) -> Reply<()> {
        // Every connection is on the one session already.
        if session == SESSION {
            Ok(())
        } else {
            Err(invalid(0, "no such session"))
        }
    }

    async fn new(&self, _cx: &CallContext, _name: MaxLen<String, 64>) -> Reply<SessionId> {
        // TODO(PLAT-8): open a second session.
        Err(Error::unimplemented("session.new").into())
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn open(&self, cx: &CallContext, path: ProjectPathOwned) -> Reply<SessionId> {
        // The process's one session takes the project in place of its own.
        #[cfg(not(target_arch = "wasm32"))]
        return project::open(self.shared, cx, &path.0).map(|()| SESSION);
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    async fn save(&self, _cx: &CallContext) -> Reply<()> {
        project::save(self.shared)
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn save_as(&self, cx: &CallContext, path: ProjectPathOwned) -> Reply<()> {
        #[cfg(not(target_arch = "wasm32"))]
        return project::save_as(self.shared, cx, &path.0);
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    async fn close(&self, _cx: &CallContext) -> Reply<()> {
        project::close(self.shared, false)
    }

    async fn discard_and_close(&self, _cx: &CallContext) -> Reply<()> {
        project::close(self.shared, true)
    }

    async fn tapes(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<TapeInfoOwned>, TAPES_MAX>> {
        let tapes = self.shared.tapes().list().iter().map(tape_info).collect();
        Ok(MaxLen::new(tapes).expect("a session holds at most TAPES_MAX tapes"))
    }

    async fn rename_tape(&self, _cx: &CallContext, tape: TapeId, name: MaxLen<String, TAPE_NAME_MAX>) -> Reply<()> {
        if name.trim().is_empty() {
            return Err(invalid(1, "a tape name is not blank"));
        }
        self.shared.change_tapes(|tapes| tapes.rename(tape, name)).map_err(tape_error)
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser opens no files by path"))]
    async fn open_sound(&self, cx: &CallContext, path: FilePathOwned, start: Option<SessionTime>) -> Reply<TapeId> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::sound::open(self.shared, cx, &path.0, start);
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    async fn remove_tape(&self, _cx: &CallContext, tape: TapeId) -> Reply<()> {
        self.shared.change_tapes(|tapes| tapes.remove(tape)).map_err(tape_error)?;
        #[cfg(not(target_arch = "wasm32"))]
        crate::spectrogram::drop_of_tape(self.shared, tape);
        Ok(())
    }

    // TODO(DEC-1): what decoders and tapes make, once a decoder takes them as inputs.
    async fn sources(&self, cx: &CallContext) -> Reply<MaxLen<Vec<SourceInfoOwned>, SOURCES_MAX>> {
        let devices = streaming(self.shared, cx).await;
        let sources: Vec<_> = devices
            .iter()
            .flat_map(|device| device.streams.iter().map(|stream| source_info(&device.role, stream)))
            .collect();
        if sources.len() > SOURCES_MAX {
            let max = u32::try_from(SOURCES_MAX).expect("the limit fits u32");
            return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } }));
        }
        Ok(MaxLen::new(sources).expect("checked against SOURCES_MAX"))
    }

    async fn attach_decoder(
        &self,
        _cx: &CallContext,
        _decoder: MaxLen<String, 64>,
        _inputs: MaxLen<Vec<sw_api_types::SourceRefOwned>, 8>,
        _params: DecoderParamsOwned,
    ) -> Reply<Attached> {
        // TODO(DEC-1): attach a decoder through the decoder host.
        Err(Error::unimplemented("session.attach_decoder").into())
    }

    async fn detach_decoder(&self, _cx: &CallContext, _attachment: AttachmentId) -> Reply<()> {
        // TODO(DEC-1): detach a decoder through the decoder host.
        Err(Error::unimplemented("session.detach_decoder").into())
    }

    async fn user_items(&self, _cx: &CallContext, after: Option<EntryRef>, limit: u16) -> Reply<UserItemPageOwned> {
        if limit == 0 {
            return Err(invalid(1, "a page holds at least one item"));
        }
        Ok(self.shared.tapes().user_items(after, usize::from(limit)))
    }

    async fn threads(&self, _cx: &CallContext, query: ThreadQueryOwned, after: Option<EntryRef>, limit: u16) -> Reply<ThreadPageOwned> {
        if limit == 0 {
            return Err(invalid(2, "a page holds at least one thread"));
        }
        Ok(self.shared.tapes().threads(&query, after, usize::from(limit)))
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
        let placed = self.edit(cx, |tapes, by| tapes.comment(by, &targets, &text, tags))?;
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
        Ok(self.edit(cx, |tapes, by| tapes.reply(by, thread, &text, state))?.item)
    }

    async fn resolve(&self, cx: &CallContext, thread: EntryRef, resolved: bool) -> Reply<EntryRef> {
        let state = if resolved { ThreadState::Resolved } else { ThreadState::Reopened };
        Ok(self.edit(cx, |tapes, by| tapes.reply(by, thread, "", Some(state)))?.item)
    }

    async fn edit_comment(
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
        self.edit_at(cx, args, |tapes, by| tapes.edit_comment(by, post, read_at, &text, tags)).map(drop)
    }

    async fn add_targets(
        &self,
        cx: &CallContext,
        thread: EntryRef,
        read_at: Option<EntryRef>,
        targets: MaxLen<Vec<TargetOwned>, TARGETS_MAX>,
    ) -> Reply<()> {
        let args = Args { targets: 2, ..Args::FIRST };
        self.edit_at(cx, args, |tapes, by| tapes.add_targets(by, thread, read_at, &targets)).map(drop)
    }

    async fn remove_target(&self, cx: &CallContext, thread: EntryRef, read_at: Option<EntryRef>, index: Index<Item, u8>) -> Reply<()> {
        let args = Args { targets: 2, ..Args::FIRST };
        self.edit_at(cx, args, |tapes, by| tapes.remove_target(by, thread, read_at, index)).map(drop)
    }

    async fn edit_items(
        &self,
        cx: &CallContext,
        entries: MaxLen<Vec<EntryRef>, ENTRIES_MAX>,
        text: MaxLen<String, COMMENT_MAX>,
    ) -> Reply<()> {
        worded(1, &text)?;
        self.edit(cx, |tapes, by| tapes.edit_items(by, &entries, &text)).map(drop)
    }

    async fn delete_items(&self, cx: &CallContext, entries: MaxLen<Vec<EntryRef>, ENTRIES_MAX>) -> Reply<()> {
        self.edit(cx, |tapes, by| tapes.delete_items(by, &entries)).map(drop)
    }

    async fn undo(&self, cx: &CallContext) -> Reply<()> {
        self.edit(cx, Tapes::undo).map(drop)
    }

    async fn redo(&self, cx: &CallContext) -> Reply<()> {
        self.edit(cx, Tapes::redo).map(drop)
    }

    async fn revert(&self, cx: &CallContext, entry: EntryRef) -> Reply<()> {
        self.edit(cx, |tapes, by| tapes.revert(by, entry)).map(drop)
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser reads no sound tracks"))]
    async fn spectrogram(&self, cx: &CallContext, track: TrackRef, settings: SpectrogramSettings) -> Reply<JobId> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::spectrogram::start(self.shared, cx, track, settings);
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(NO_SPECTROGRAMS).into());
    }

    async fn spectrograms(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<SpectrogramInfo>, SPECTROGRAMS_MAX>> {
        #[cfg(not(target_arch = "wasm32"))]
        let list = crate::spectrogram::list(self.shared);
        #[cfg(target_arch = "wasm32")]
        let list = Vec::new();
        Ok(MaxLen::new(list).expect("the session keeps at most SPECTROGRAMS_MAX"))
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser reads no sound tracks"))]
    async fn drop_spectrogram(&self, _cx: &CallContext, track: TrackRef) -> Reply<()> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::spectrogram::drop_one(self.shared, track);
        #[cfg(target_arch = "wasm32")]
        return Err(CallError::Api(SessionError::NotFound));
    }

    async fn jobs(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<JobInfoOwned>, JOBS_MAX>> {
        let jobs = locked(&self.shared.jobs).list().cloned().collect();
        Ok(MaxLen::new(jobs).expect("the session keeps at most JOBS_MAX"))
    }

    async fn job(&self, _cx: &CallContext, job: JobId) -> Reply<JobInfoOwned> {
        locked(&self.shared.jobs).get(job).cloned().ok_or(CallError::Api(SessionError::UnknownJob))
    }

    async fn cancel_job(&self, _cx: &CallContext, job: JobId) -> Reply<()> {
        if locked(&self.shared.jobs).cancel(job) {
            Ok(())
        } else {
            Err(CallError::Api(SessionError::UnknownJob))
        }
    }

    async fn changes(
        &self,
        _cx: &CallContext,
        after: Option<Revision>,
    ) -> Result<Result<((), ItemStream<Positioned<Change>>), SessionError>, Error> {
        Ok(Ok(((), self.shared.feed.changes(after)?)))
    }

    async fn changes_resume(&self, _cx: &CallContext, cursor: Cursor) -> Result<ItemStream<Positioned<Change>>, Error> {
        self.shared.feed.resume(cursor)
    }
}

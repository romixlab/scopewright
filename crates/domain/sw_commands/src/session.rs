//! `session`: the sessions of the process, and the caller's: its tapes through [sw_session::Tapes], its jobs and
//! what changed in it.
//!
//! Sessions are made, opened, attached to and closed through [crate::opening], a project saved through
//! [crate::project], and its comments and markers are edited through [crate::edits] (PLAT-8). A session's jobs are
//! long commands in the background, such as a spectrogram (TL-10). Decoders answer `unimplemented` until their
//! feature lands.

use crate::calls::{connection, invalid, tape_error};
use crate::edits::{self, Args, Made};
use crate::lock::locked;
use crate::process::Process;
use crate::project;
use crate::sources::{source_info, streaming};
use crate::state::Session;
use crate::{colour, compare, following, opening, similar, tabs};
use std::sync::Arc;
use sw_api_types::{EntryRef, LimitError, RunId, SessionId, SessionTime, TAPE_NAME_MAX, TapeId, TargetOwned, ThreadState, TrackRef};
use sw_session::{Editor, ItemError, TakeBackError, Tape, Tapes, ThreadError};
use sw_session_api::{
    AlignmentOwned, Attached, AttachmentId, BURSTS_MAX, BurstsInfo, BurstsPresetOwned, BurstsSettings, COMMENT_MAX, COMPARED_MAX, Change,
    ChangeKind, ComparisonOwned, DecoderParamsOwned, ENTRIES_MAX, EXTRACT_TRACKS_MAX, FileOpened, FilePathOwned, FileTime, JOBS_MAX, JobId,
    JobInfoOwned, ONTO_TRACKS_MAX, OntoStart, OntoTrackOwned, OpenedFile, PRESETS_MAX, ProjectPathOwned, RATES_MAX, RUNS_MAX,
    RateInfoOwned, RateSettingsOwned, Revision, RunInfo, RunKind, SESSION_NAME_MAX, SESSIONS_MAX, SOURCES_MAX, SPECTROGRAMS_MAX,
    SessionError, SessionInfoOwned, SourceInfoOwned, SpectrogramInfo, SpectrogramSettings, Spill, TAG_MAX, TAGS_MAX, TAPES_MAX,
    TARGETS_MAX, TapeInfoOwned, ThreadPageOwned, ThreadQueryOwned, UNTITLED_MAX, UntitledInfoOwned, UserItemPageOwned, ViewLayoutOwned,
};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, ItemStream};
use wire_weaver::stream::{Cursor, Positioned};
use ww_api::prelude::MaxLen;
use ww_si::Index;
use ww_si::Secs;
use ww_si::units::{Entry, Item};

/// The name of a session that has no project yet.
pub const UNTITLED: &str = "untitled";

const _: () = assert!(sw_session::TAPES_MAX <= TAPES_MAX, "every tape of the session fits in `session.tapes`");
const _: () = assert!(sw_session::RUNS_MAX <= RUNS_MAX, "every run of a tape fits in its `TapeInfo`");

/// Why the browser computes no spectrogram.
#[cfg(target_arch = "wasm32")]
const NO_SPECTROGRAMS: &str = "the web build reads no sound tracks yet";

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// The `session` area, as [Commands](crate::Commands) serves it.
pub struct SessionArea<'a> {
    process: &'a Arc<Process>,
}

impl<'a> SessionArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// The caller's session.
    fn session(&self, cx: &CallContext) -> Arc<Session> {
        self.process.session(cx)
    }

    /// The actor the caller is, who a job it starts is of.
    fn me(&self, cx: &CallContext) -> Reply<sw_api_types::ActorId> {
        let me = self.process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
        Ok(me.id)
    }

    /// The session an analysis of `track` runs in: the caller's, or in a comparison the compared project's.
    fn analysed(&self, cx: &CallContext, track: TrackRef) -> Reply<Arc<Session>> {
        Ok(compare::route(self.process, cx, &self.session(cx), &[TargetOwned::Track(track)])?.0)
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
        edit_in(&self.session(cx), cx, args, edit)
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
    let runs = tape.runs().iter().map(|run| RunInfo {
        run: run.id(),
        kind: match run.kind() {
            sw_session::RunKind::Recording => RunKind::Recording,
            sw_session::RunKind::Bench => RunKind::Bench,
            sw_session::RunKind::File => RunKind::File,
        },
        start: run.start(),
        end: run.end(),
    });
    TapeInfoOwned {
        tape: tape.id(),
        name: tape_name(tape),
        start: tape.start(),
        end: tape.end(),
        estimated: tape.runs().iter().any(|run| run.place().is_estimated()),
        gathers: tape.gathers(),
        runs: MaxLen::new(runs.collect()).expect("a tape holds at most RUNS_MAX runs"),
    }
}

/// The name of `tape` on the wire.
pub(crate) fn tape_name(tape: &Tape) -> MaxLen<String, TAPE_NAME_MAX> {
    tape.name().clone()
}

impl sw_session_api::Session for SessionArea<'_> {
    async fn list(&self, _cx: &CallContext) -> Result<MaxLen<Vec<SessionInfoOwned>, SESSIONS_MAX>, Error> {
        let infos = self.process.sessions().iter().map(|session| session.info()).take(SESSIONS_MAX).collect();
        Ok(MaxLen::new(infos).expect("at most SESSIONS_MAX"))
    }

    async fn current(&self, cx: &CallContext) -> Reply<SessionInfoOwned> {
        Ok(self.session(cx).info())
    }

    async fn similar(&self, cx: &CallContext) -> Reply<MaxLen<Vec<SessionId>, SESSIONS_MAX>> {
        let similar = similar::to(self.process, &self.session(cx))?;
        Ok(MaxLen::new(similar).expect("at most SESSIONS_MAX sessions are open"))
    }

    async fn attach(&self, cx: &CallContext, session: SessionId) -> Reply<()> {
        opening::attach(self.process, cx, session)
    }

    async fn tab(&self, cx: &CallContext, session: SessionId) -> Reply<()> {
        tabs::tab(self.process, cx, session)
    }

    async fn set_colour(&self, _cx: &CallContext, session: SessionId, index: Index<Entry, u8>) -> Reply<()> {
        colour::set_colour(self.process, session, index)
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn compare(
        &self,
        cx: &CallContext,
        sessions: MaxLen<Vec<SessionId>, COMPARED_MAX>,
        alignment: AlignmentOwned,
    ) -> Reply<SessionId> {
        #[cfg(not(target_arch = "wasm32"))]
        return compare::compare(self.process, cx, &sessions, &alignment).await;
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    async fn compared(&self, cx: &CallContext) -> Reply<ComparisonOwned> {
        compare::compared(self.process, &self.session(cx))
    }

    async fn align(&self, cx: &CallContext, alignment: AlignmentOwned) -> Reply<()> {
        compare::align(&self.session(cx), cx, &alignment)
    }

    async fn set_layout(&self, cx: &CallContext, layout: ViewLayoutOwned) -> Reply<()> {
        compare::set_layout(&self.session(cx), &layout)
    }

    async fn new(&self, cx: &CallContext, name: MaxLen<String, SESSION_NAME_MAX>) -> Reply<SessionId> {
        opening::new(self.process, cx, name)
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn open(&self, cx: &CallContext, path: ProjectPathOwned) -> Reply<SessionId> {
        #[cfg(not(target_arch = "wasm32"))]
        return opening::open(self.process, cx, &path.0);
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn untitled(&self, _cx: &CallContext) -> Result<MaxLen<Vec<UntitledInfoOwned>, UNTITLED_MAX>, Error> {
        #[cfg(not(target_arch = "wasm32"))]
        let list = self
            .process
            .recoverable()
            .into_iter()
            .filter_map(|found| {
                let path = ProjectPathOwned(MaxLen::new(found.path.to_str()?.to_owned()).ok()?);
                let age = u32::try_from(found.age.get()).unwrap_or(u32::MAX);
                Some(UntitledInfoOwned { path, bytes: found.bytes, age: Secs::new(age) })
            })
            .collect();
        #[cfg(target_arch = "wasm32")]
        let list: Vec<UntitledInfoOwned> = Vec::new();
        Ok(MaxLen::new(list).expect("the process keeps at most UNTITLED_MAX"))
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn discard_untitled(&self, cx: &CallContext, path: ProjectPathOwned) -> Reply<()> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let folders = locked(&self.process.folders).clone().ok_or_else(|| Error::unavailable(project::NO_FILES))?;
            let file = project::file_for(&folders, &self.process.actors, (cx, sw_actors::Access::Write), &path.0)?;
            let found = self.process.take_recoverable(&file).ok_or(CallError::Api(SessionError::NotFound))?;
            std::fs::remove_dir_all(&found.path).map_err(|error| project::io("removed", &error))
        }
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    async fn save(&self, cx: &CallContext) -> Reply<()> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::saving::save(&self.session(cx), cx, None).await;
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn save_as(&self, cx: &CallContext, path: ProjectPathOwned) -> Reply<()> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::saving::save(&self.session(cx), cx, Some(&path.0))
            .await
            .inspect(|()| self.process.note(ChangeKind::Sessions));
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn suggest_path(&self, cx: &CallContext) -> Reply<ProjectPathOwned> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::suggest::path(self.process, &self.session(cx));
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    async fn spill(&self, cx: &CallContext) -> Reply<()> {
        crate::memory::spill(&self.session(cx), sw_session_api::SpillWhy::Asked).await.map(|_| ())
    }

    async fn close(&self, cx: &CallContext) -> Reply<()> {
        opening::close(self.process, cx, false)
    }

    async fn discard_and_close(&self, cx: &CallContext) -> Reply<()> {
        opening::close(self.process, cx, true)
    }

    async fn tapes(&self, cx: &CallContext) -> Reply<MaxLen<Vec<TapeInfoOwned>, TAPES_MAX>> {
        let session = self.session(cx);
        let tapes = session.tapes().list().iter().map(tape_info).collect();
        Ok(MaxLen::new(tapes).expect("a session holds at most TAPES_MAX tapes"))
    }

    async fn rename_tape(&self, cx: &CallContext, tape: TapeId, name: MaxLen<String, TAPE_NAME_MAX>) -> Reply<()> {
        let session = self.session(cx);
        if name.trim().is_empty() {
            return Err(invalid(1, "a tape name is not blank"));
        }
        session.change_tapes(|tapes| tapes.rename(tape, name)).map_err(tape_error)
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser opens no files by path"))]
    async fn open_sound(&self, cx: &CallContext, path: FilePathOwned, start: Option<SessionTime>, own_tape: bool) -> Reply<OpenedFile> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::sound::open(self.process, cx, &path.0, (start, own_tape));
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser opens no files by path"))]
    async fn open_file(&self, cx: &CallContext, path: FilePathOwned, at: Option<SessionTime>, spill: Spill) -> Reply<FileOpened> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::file::open(self.process, cx, &path.0, (at, spill));
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser opens no files by path"))]
    async fn open_file_onto(
        &self,
        cx: &CallContext,
        path: FilePathOwned,
        track: TrackRef,
        start: OntoStart,
        spill: Spill,
    ) -> Reply<FileOpened> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::onto::open(self.process, cx, &path.0, (track, start, spill));
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser opens no files by path"))]
    async fn file_time(&self, cx: &CallContext, path: FilePathOwned) -> Reply<FileTime> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::onto::file_time(self.process, cx, &path.0);
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser opens no files by path"))]
    async fn onto_tracks(&self, cx: &CallContext, path: FilePathOwned) -> Reply<MaxLen<Vec<OntoTrackOwned>, ONTO_TRACKS_MAX>> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::onto::tracks(self.process, cx, &path.0);
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser opens no files by path"))]
    async fn remove_file_run(&self, cx: &CallContext, run: RunId) -> Reply<()> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::onto::remove(self.process, (cx, self.me(cx)?), run);
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    async fn extract_tape(
        &self,
        cx: &CallContext,
        tracks: MaxLen<Vec<TrackRef>, EXTRACT_TRACKS_MAX>,
        name: Option<MaxLen<String, TAPE_NAME_MAX>>,
    ) -> Reply<TapeId> {
        crate::extract::extract(&self.session(cx), cx, &tracks, name)
    }

    async fn remove_tape(&self, cx: &CallContext, tape: TapeId) -> Reply<()> {
        let session = self.session(cx);
        let runs = session.change_tapes(|tapes| {
            let runs: Vec<_> = tapes.tape(tape).iter().flat_map(|tape| tape.runs()).map(sw_session::Run::id).collect();
            tapes.remove(tape).map(|()| runs)
        });
        let runs = runs.map_err(tape_error)?;
        sw_jobs::drop_of_runs(&*session, &runs);
        Ok(())
    }

    // TODO(DEC-1): what decoders and tapes make, once a decoder takes them as inputs.
    async fn sources(&self, cx: &CallContext) -> Reply<MaxLen<Vec<SourceInfoOwned>, SOURCES_MAX>> {
        let devices = streaming(self.process, cx).await;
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

    async fn user_items(&self, cx: &CallContext, after: Option<EntryRef>, limit: u16) -> Reply<UserItemPageOwned> {
        let session = self.session(cx);
        if limit == 0 {
            return Err(invalid(1, "a page holds at least one item"));
        }
        Ok(session.tapes().user_items(after, usize::from(limit)))
    }

    async fn threads(&self, cx: &CallContext, query: ThreadQueryOwned, after: Option<EntryRef>, limit: u16) -> Reply<ThreadPageOwned> {
        let session = self.session(cx);
        if limit == 0 {
            return Err(invalid(2, "a page holds at least one thread"));
        }
        Ok(session.tapes().threads(&query, after, usize::from(limit)))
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
        let from = self.session(cx);
        let (to, targets) = compare::route(self.process, cx, &from, &targets)?;
        let placed = edit_in(&to, cx, Args::FIRST, |tapes, by| tapes.comment(by, &targets, &text, tags))?;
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
        let session = self.analysed(cx, track)?;
        #[cfg(not(target_arch = "wasm32"))]
        return sw_jobs::spectrogram::start((&session, self.me(cx)?), track, settings);
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(NO_SPECTROGRAMS).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser starts no spectrogram"))]
    async fn spectrograms(&self, cx: &CallContext) -> Reply<MaxLen<Vec<SpectrogramInfo>, SPECTROGRAMS_MAX>> {
        #[cfg(not(target_arch = "wasm32"))]
        let list = sw_jobs::spectrogram::list(&*self.session(cx));
        #[cfg(target_arch = "wasm32")]
        let list = Vec::new();
        Ok(MaxLen::new(list).expect("the session keeps at most SPECTROGRAMS_MAX"))
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser reads no sound tracks"))]
    async fn drop_spectrogram(&self, cx: &CallContext, track: TrackRef) -> Reply<()> {
        let session = self.session(cx);
        #[cfg(not(target_arch = "wasm32"))]
        return sw_jobs::spectrogram::drop_one(&*session, track);
        #[cfg(target_arch = "wasm32")]
        return Err(CallError::Api(SessionError::NotFound));
    }

    async fn find_bursts(&self, cx: &CallContext, track: TrackRef, settings: BurstsSettings) -> Reply<JobId> {
        sw_jobs::bursts::start((&self.analysed(cx, track)?, self.me(cx)?), track, settings)
    }

    async fn bursts(&self, cx: &CallContext) -> Reply<MaxLen<Vec<BurstsInfo>, BURSTS_MAX>> {
        let list = sw_jobs::bursts::list(&*self.session(cx));
        Ok(MaxLen::new(list).expect("the session keeps at most BURSTS_MAX"))
    }

    async fn drop_bursts(&self, cx: &CallContext, track: TrackRef) -> Reply<()> {
        sw_jobs::bursts::drop_one(&*self.session(cx), track)
    }

    async fn count_rate(&self, cx: &CallContext, track: TrackRef, settings: RateSettingsOwned) -> Reply<JobId> {
        sw_jobs::rate::start((&self.analysed(cx, track)?, self.me(cx)?), (track, settings))
    }

    async fn rates(&self, cx: &CallContext) -> Reply<MaxLen<Vec<RateInfoOwned>, RATES_MAX>> {
        let list = sw_jobs::rate::list(&*self.session(cx));
        Ok(MaxLen::new(list).expect("the session keeps at most RATES_MAX"))
    }

    async fn drop_rate(&self, cx: &CallContext, track: TrackRef) -> Reply<()> {
        sw_jobs::rate::drop_one(&*self.session(cx), track)
    }

    async fn keep_derived(&self, cx: &CallContext, track: TrackRef) -> Reply<()> {
        sw_jobs::recipes::keep_derived(&*self.session(cx), track)
    }

    async fn bursts_presets(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<BurstsPresetOwned>, PRESETS_MAX>> {
        let presets = locked(&self.process.bursts_presets).clone();
        Ok(MaxLen::new(presets).expect("the process keeps at most PRESETS_MAX"))
    }

    async fn jobs(&self, cx: &CallContext) -> Reply<MaxLen<Vec<JobInfoOwned>, JOBS_MAX>> {
        let session = self.session(cx);
        let jobs = session.work.jobs().list().cloned().collect();
        Ok(MaxLen::new(jobs).expect("the session keeps at most JOBS_MAX"))
    }

    async fn job(&self, cx: &CallContext, job: JobId) -> Reply<JobInfoOwned> {
        let session = self.session(cx);
        session.work.jobs().get(job).cloned().ok_or(CallError::Api(SessionError::UnknownJob))
    }

    async fn cancel_job(&self, cx: &CallContext, job: JobId) -> Reply<()> {
        let session = self.session(cx);
        #[cfg(not(target_arch = "wasm32"))]
        if crate::saving::uncancellable(&session, job) {
            return Err(crate::saving::busy());
        }
        if session.work.jobs().cancel(job) {
            Ok(())
        } else {
            Err(CallError::Api(SessionError::UnknownJob))
        }
    }

    async fn changes(
        &self,
        cx: &CallContext,
        after: Option<Revision>,
    ) -> Result<Result<((), ItemStream<Positioned<Change>>), SessionError>, Error> {
        let session = self.session(cx);
        let changes = session.feed.changes(after)?;
        Ok(Ok(((), following::follow(self.process, connection(cx), session.id, changes))))
    }

    async fn changes_resume(&self, cx: &CallContext, cursor: Cursor) -> Result<ItemStream<Positioned<Change>>, Error> {
        let session = self.session(cx);
        let changes = session.feed.resume(cursor)?;
        Ok(following::follow(self.process, connection(cx), session.id, changes))
    }
}

/// [SessionArea::edit_at] in `session`, which a comparison routes an edit to.
fn edit_in<T: Made>(
    session: &Session,
    cx: &CallContext,
    args: Args,
    edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<T, ItemError>,
) -> Reply<T> {
    session.edit(cx, args, edit, |error| match error {
        ItemError::TakeBack(TakeBackError::Nothing) => Some(SessionError::NothingToUndo),
        ItemError::Thread(ThreadError::Conflict) => Some(SessionError::Conflict),
        ItemError::Thread(ThreadError::TooManyTargets) => {
            let max = u32::try_from(TARGETS_MAX).expect("the limit fits u32");
            Some(SessionError::Limit { limit: LimitError::TooMany { max } })
        }
        other => edits::lookup(other).map(|lookup| SessionError::Lookup { lookup }),
    })
}

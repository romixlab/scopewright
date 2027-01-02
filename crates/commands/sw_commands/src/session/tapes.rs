//! `session.tapes`: the tapes of the caller's session, and the files opened onto them.

use super::{Reply, SessionArea, own_date, tape_info};
use crate::process::Process;
use crate::reaching;
use std::sync::Arc;
use sw_api_types::{LimitError, RunId, SessionTime, TAPE_NAME_MAX, TapeId, TrackRef};
use sw_session::{ItemError, TapeError, Tapes};
use sw_session_api::{
    ChangeKind, EXTRACT_TRACKS_MAX, FAR_FILES_MAX, FarFilesOwned, FileOpened, FilePathOwned, FileTime, MOVE_RUNS_MAX, ONTO_TRACKS_MAX,
    OntoStart, OntoTrackOwned, OpenedFile, STRAYS_MAX, SessionError, Spill, StrayRunOwned, TAPES_MAX, TapeInfoOwned,
};
use sw_session_host::calls::{invalid, tape_error};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// The name of the look a command of the tapes takes at a file it names, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
pub const FILE_OPEN_TASK: &str = "sw-file-open";

/// The `tapes` level of `session`, as [Commands](crate::Commands) serves it.
pub struct TapesLevel<'a> {
    /// The area it is a level of, whose helpers it shares.
    area: SessionArea<'a>,
}

impl<'a> TapesLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { area: SessionArea::new(process) }
    }

    /// Runs `work`, which looks at a file, where it may wait for the disk and for the file's reader.
    #[cfg(not(target_arch = "wasm32"))]
    async fn reads_file<T: Send + 'static>(
        &self,
        cx: &CallContext,
        work: impl FnOnce(&Process, &CallContext) -> Reply<T> + Send + 'static,
    ) -> Reply<T> {
        let (process, cx) = (Arc::clone(self.area.process), *cx);
        let tasks = Arc::clone(&process.tasks);
        sw_session_host::host::blocking(&*tasks, FILE_OPEN_TASK, move || work(&process, &cx)).await?
    }
}

/// The files of `tapes` that stand far from its other runs, as `session.tapes.far_files` lists them; `now` is where a run
/// still written has come to.
fn far_files(tapes: &Tapes, now: SessionTime) -> Vec<FarFilesOwned> {
    let wall_zero = tapes.captures().session().wall_zero();
    let listed = tapes.far_files(now).into_iter().take(FAR_FILES_MAX).map(|mut far| {
        let first = far.runs.first().and_then(|run| tapes.run(*run)).map(|(_, run)| run);
        far.runs.truncate(MOVE_RUNS_MAX);
        FarFilesOwned {
            name: first.and_then(sw_session::Run::file).and_then(|name| MaxLen::new(name.to_owned()).ok()),
            start: far.start,
            own_date: first.and_then(|run| own_date(run, wall_zero)),
            away: far.away,
            near: far.near,
            runs: MaxLen::new(far.runs).expect("at most MOVE_RUNS_MAX are left"),
        }
    });
    listed.collect()
}

impl sw_session_api::tapes::Tapes for TapesLevel<'_> {
    async fn list(&self, cx: &CallContext) -> Reply<MaxLen<Vec<TapeInfoOwned>, TAPES_MAX>> {
        let session = self.area.session(cx)?;
        let tapes = session.tapes();
        let wall_zero = tapes.captures().session().wall_zero();
        let tapes = tapes.list().iter().map(|tape| tape_info(tape, wall_zero)).collect();
        Ok(MaxLen::new(tapes).expect("a session holds at most TAPES_MAX tapes"))
    }

    async fn rename(&self, cx: &CallContext, tape: TapeId, name: MaxLen<String, TAPE_NAME_MAX>) -> Reply<()> {
        let session = self.area.session(cx)?;
        if name.trim().is_empty() {
            return Err(invalid(1, "a tape name is not blank"));
        }
        session.change_tapes(|tapes| tapes.rename(tape, name)).map_err(tape_error)
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser opens no files by path"))]
    async fn open_sound(&self, cx: &CallContext, path: FilePathOwned, start: Option<SessionTime>, own_tape: bool) -> Reply<OpenedFile> {
        #[cfg(not(target_arch = "wasm32"))]
        return self
            .reads_file(cx, move |process, cx| sw_sound_commands::sound::open(process, cx, &path.0, (start, own_tape)))
            .await;
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(crate::project::NO_FILES).into());
    }

    #[cfg_attr(
        target_arch = "wasm32",
        expect(unused_variables, reason = "a page imports no sound, which these place")
    )]
    async fn open_file(&self, cx: &CallContext, path: FilePathOwned, at: Option<SessionTime>, spill: Spill) -> Reply<FileOpened> {
        if let Some(files) = crate::page_files::of(self.area.process) {
            return crate::page_files::open_file(self.area.process, cx, &*files, &path.0);
        }
        #[cfg(not(target_arch = "wasm32"))]
        return self
            .reads_file(cx, move |process, cx| sw_sound_commands::file::open(process, cx, &path.0, (at, spill)))
            .await;
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(crate::project::NO_FILES).into());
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
        return self
            .reads_file(cx, move |process, cx| sw_sound_commands::onto::open(process, cx, &path.0, (track, start, spill)))
            .await;
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(crate::project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser opens no files by path"))]
    async fn file_time(&self, cx: &CallContext, path: FilePathOwned) -> Reply<Option<FileTime>> {
        #[cfg(not(target_arch = "wasm32"))]
        return self
            .reads_file(cx, move |process, cx| sw_sound_commands::onto::file_time(process, cx, &path.0))
            .await;
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(crate::project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser opens no files by path"))]
    async fn onto_tracks(&self, cx: &CallContext, path: FilePathOwned) -> Reply<MaxLen<Vec<OntoTrackOwned>, ONTO_TRACKS_MAX>> {
        #[cfg(not(target_arch = "wasm32"))]
        return self.reads_file(cx, move |process, cx| sw_sound_commands::onto::tracks(process, cx, &path.0)).await;
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(crate::project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser opens no files by path"))]
    async fn remove_file_run(&self, cx: &CallContext, run: RunId) -> Reply<()> {
        #[cfg(not(target_arch = "wasm32"))]
        return sw_sound_commands::onto::remove(&**self.area.process, (cx, self.area.me(cx)?), run);
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(crate::project::NO_FILES).into());
    }

    async fn extract(
        &self,
        cx: &CallContext,
        tracks: MaxLen<Vec<TrackRef>, EXTRACT_TRACKS_MAX>,
        name: Option<MaxLen<String, TAPE_NAME_MAX>>,
    ) -> Reply<TapeId> {
        crate::extract::extract(&*self.area.session(cx)?, cx, &tracks, name)
    }

    async fn move_runs(&self, cx: &CallContext, runs: MaxLen<Vec<RunId>, MOVE_RUNS_MAX>, start: SessionTime) -> Reply<()> {
        let session = self.area.session(cx)?;
        let who = session.who(cx)?;
        let moved = session.edit_as(&who, |tapes, by| tapes.move_files(by, (&runs, start)).map_err(ItemError::Tape));
        let entries = moved.map_err(|error| match error {
            ItemError::Tape(TapeError::Unknown | TapeError::Unmovable) => CallError::Api(SessionError::NotFileRun),
            ItemError::Tape(other) => tape_error(other),
            other => Error::internal(other.to_string()).into(),
        })?;
        for entry in entries {
            session.note(ChangeKind::Entry(entry));
        }
        Ok(())
    }

    async fn far_files(&self, cx: &CallContext) -> Reply<MaxLen<Vec<FarFilesOwned>, FAR_FILES_MAX>> {
        let session = self.area.session(cx)?;
        let now = session.clock.now();
        let found = far_files(&session.tapes(), now);
        Ok(MaxLen::new(found).expect("at most FAR_FILES_MAX are listed"))
    }

    async fn remove(&self, cx: &CallContext, tape: TapeId) -> Reply<()> {
        let (session, saw) = reaching::checked(self.area.process, cx, reaching::REMOVING)?;
        let runs = session.change_tapes(|tapes| {
            // another tape goes without a word of the recording
            let cuts = tapes.recording().map(|(at, _)| at).filter(|at| at.tape == tape);
            saw.lets(cuts)?;
            let runs: Vec<_> = tapes.tape(tape).iter().flat_map(|tape| tape.runs()).map(sw_session::Run::id).collect();
            tapes.remove(tape).map(|()| runs).map_err(tape_error)
        })?;
        sw_jobs::drop_of_runs(&*session, &runs);
        Ok(())
    }

    async fn on_no_tape(&self, cx: &CallContext) -> Reply<MaxLen<Vec<StrayRunOwned>, STRAYS_MAX>> {
        let found = sw_recording::stray::listed(&*self.area.session(cx)?).map_err(tape_error)?;
        Ok(MaxLen::new(found).expect("at most STRAYS_MAX are listed"))
    }

    async fn adopt(&self, cx: &CallContext, run: RunId) -> Reply<TapeId> {
        sw_recording::stray::adopt(&*self.area.session(cx)?, run).map_err(|error| match error {
            TapeError::TooMany { max } => {
                let max = u32::try_from(max).expect("the limit fits u32");
                CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } })
            }
            other => tape_error(other),
        })
    }
}

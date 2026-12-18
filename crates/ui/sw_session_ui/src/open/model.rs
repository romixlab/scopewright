//! The commands the opening sends: a dialog if asked, then `session.tapes.open_file`, or `session.tapes.open_file_onto`
//! for a file dropped on a sound lane (FILE-4), on the window's connection as the person at it; the reads of the jobs
//! that read sound files, and their cancels (FILE-2); `session.tapes.remove_file_run` of the files a drop moves; and
//! for File, Import the dialog and `session.tapes.onto_tracks`, the tracks the picked file can go onto (FILE-5).

use super::{Folders, PICKED_MAX, PickKind, Picker};
use std::path::PathBuf;
use std::sync::Arc;
use sw_api::sw_api_types::{RunId, SessionTime, TrackRef};
use sw_api::sw_session_api::{FileOpened, FilePathOwned, JobId, JobInfoOwned, OntoStart, OntoTrackOwned, PROJECT_PATH_MAX, Spill};
use sw_panels::Api;
use ww_api::prelude::MaxLen;

/// Where the path of an open comes from.
pub(crate) enum Pick {
    /// The person picks a file of this kind in a dialog that opens where the last pick of that kind came from.
    Ask(Arc<dyn Picker>, PickKind, Folders),
    /// It is known: a file dropped.
    Path(PathBuf),
}

/// Where an open places a sound file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum How {
    /// On a track of its own, from this time; none: the time its header says, else now.
    New(Option<SessionTime>),
    /// Onto this track, from where this says.
    Onto(TrackRef, OntoStart),
}

/// What an open came from, which says what follows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// File, Open, or a drop off the sound lanes: nothing follows.
    Plain,
    /// The drop on a sound lane with this key, whose place the bar offers to change (FILE-4).
    Drop(u32),
    /// File, Import: the timeline glides to the file once it is read (FILE-5).
    Import,
}

impl Origin {
    /// The key of the drop it came from.
    pub(crate) fn drop_key(self) -> Option<u32> {
        match self {
            Self::Drop(key) => Some(key),
            Self::Plain | Self::Import => None,
        }
    }
}

/// How a call of the opening ended.
#[derive(Debug)]
pub(crate) enum Done {
    /// The person closed the dialog without a pick.
    Cancelled,
    /// The files File, Import picked, each with the tracks of the session that hold files of its kind, oldest first,
    /// or why those were not read.
    Picked {
        /// The files read, up to `PICKED_MAX`.
        picked: Vec<(PathBuf, Result<Vec<OntoTrackOwned>, String>)>,
        /// The picks past `PICKED_MAX`, not read.
        left: Vec<PathBuf>,
    },
    /// The file was opened, or why not.
    Opened {
        /// The file.
        file: PathBuf,
        /// Where it was asked to go.
        how: How,
        /// What it came from.
        origin: Origin,
        /// What opened, or why it did not.
        result: Result<FileOpened, String>,
    },
    /// The runs of the drop `offer` were removed to be placed again, or why not.
    Removed {
        /// The drop.
        offer: u32,
        /// Why a removal failed; the runs before it are gone.
        result: Result<(), String>,
    },
    /// The jobs of the reads, each as the session lists it or why not.
    Jobs(Vec<(JobId, Result<JobInfoOwned, String>)>),
    /// A read's job was asked to stop, or why not.
    Stopped {
        /// The job.
        job: JobId,
        /// Why the cancel failed.
        result: Result<(), String>,
    },
}

/// Gets the path, then opens it as `how` says, answering a large sound's question by `spill`, for `origin`.
pub(crate) async fn open(api: Api, pick: Pick, (how, spill): (How, Spill), origin: Origin) -> Done {
    let file = match pick {
        Pick::Path(file) => file,
        Pick::Ask(picker, kind, folders) => match picker.pick(kind, folders.of(kind)).await.into_iter().next() {
            Some(file) => {
                folders.picked(kind, &file);
                file
            }
            None => return Done::Cancelled,
        },
    };
    let result = send(&api, &file, (how, spill)).await;
    Done::Opened { file, how, origin, result }
}

/// Asks for sound files to import, then reads the tracks each can go onto.
pub(crate) async fn pick_import(api: Api, (picker, folders): (Arc<dyn Picker>, Folders)) -> Done {
    let mut files = picker.pick(PickKind::Audio, folders.of(PickKind::Audio)).await;
    let Some(first) = files.first() else {
        return Done::Cancelled;
    };
    folders.picked(PickKind::Audio, first);
    let left = files.split_off(files.len().min(PICKED_MAX));
    let mut picked = Vec::with_capacity(files.len());
    for file in files {
        let tracks = match file_path(&file) {
            Ok(path) => api
                .session()
                .tapes()
                .onto_tracks(&api.cx(), path)
                .await
                .map(|tracks| tracks.into_inner())
                .map_err(|e| e.to_string()),
            Err(why) => Err(why),
        };
        picked.push((file, tracks));
    }
    Done::Picked { picked, left }
}

/// Removes `runs`, the files of the drop `offer`, in order; stops at the first that fails.
pub(crate) async fn remove(api: Api, offer: u32, runs: Vec<RunId>) -> Done {
    let cx = api.cx();
    for run in runs {
        if let Err(error) = api.session().tapes().remove_file_run(&cx, run).await {
            return Done::Removed { offer, result: Err(error.to_string()) };
        }
    }
    Done::Removed { offer, result: Ok(()) }
}

/// Reads the jobs `jobs`.
pub(crate) async fn jobs(api: Api, jobs: Vec<JobId>) -> Done {
    let cx = api.cx();
    let mut read = Vec::with_capacity(jobs.len());
    for job in jobs {
        read.push((job, api.session().jobs().one(&cx, job).await.map_err(|e| e.to_string())));
    }
    Done::Jobs(read)
}

/// Asks job `job` to stop.
pub(crate) async fn cancel(api: Api, job: JobId) -> Done {
    let result = api.session().jobs().cancel(&api.cx(), job).await.map_err(|e| e.to_string());
    Done::Stopped { job, result }
}

/// `session.tapes.open_file` of `file`, or `session.tapes.open_file_onto` where `how` names a track.
async fn send(api: &Api, file: &std::path::Path, (how, spill): (How, Spill)) -> Result<FileOpened, String> {
    let (path, cx) = (file_path(file)?, api.cx());
    let opened = match how {
        How::New(at) => api.session().tapes().open_file(&cx, path, at, spill).await,
        How::Onto(track, start) => api.session().tapes().open_file_onto(&cx, path, track, start, spill).await,
    };
    opened.map_err(|e| e.to_string())
}

/// The path of `file` as the commands take it, or why it cannot be.
fn file_path(file: &std::path::Path) -> Result<FilePathOwned, String> {
    let text = file.to_str().ok_or_else(|| "its path is not text".to_owned())?;
    let path =
        MaxLen::<String, PROJECT_PATH_MAX>::new(text.to_owned()).map_err(|e| format!("a path is at most {PROJECT_PATH_MAX} bytes: {e}"))?;
    Ok(FilePathOwned(path))
}

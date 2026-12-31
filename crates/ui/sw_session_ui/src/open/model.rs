//! The commands the opening sends: a dialog if asked, then `session.tapes.open_file`, or `session.tapes.open_file_onto`
//! for a file dropped on a sound lane (FILE-4), on the window's connection as the person at it; the reads of the jobs
//! that read sound files, and their cancels (FILE-2); `session.tapes.remove_file_run` of the files a drop moves; and
//! for File, Import the dialog and `session.tapes.onto_tracks`, the tracks the picked file can go onto (FILE-5), with
//! `session.tapes.file_time` of each file, the session as [Placing] reads it, and `session.tapes.move_runs` of the
//! undated runs the person anchors (FILE-13).

use super::any::{Sorted, ends_in};
use super::placing::{Moved, Placing};
use super::{Folders, PICKED_MAX, PickKind, PickedData, Picker};
use std::path::PathBuf;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_api_types::{RunId, SessionTime, TrackRef};
use sw_api::sw_session_api::{
    FileOpened, FilePathOwned, FileTime, JobId, JobInfoOwned, MOVE_RUNS_MAX, OntoStart, OntoTrackOwned, PROJECT_PATH_MAX, Spill,
};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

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

/// A file File, Import picked, as read before the question: the tracks of the session that hold files of its kind,
/// oldest first, and when it says it was made; each or why it was not read.
#[derive(Debug)]
pub(crate) struct Listed {
    /// The file.
    pub(crate) file: PathBuf,
    /// The tracks it can go onto.
    pub(crate) tracks: Result<Vec<OntoTrackOwned>, String>,
    /// When it says it was made; `None` for a file without a date.
    pub(crate) time: Result<Option<FileTime>, String>,
}

/// How a call of the opening ended.
#[derive(Debug)]
pub(crate) enum Done {
    /// The person closed the dialog without a pick, or why it did not open.
    Cancelled(Option<String>),
    /// The files File, Import picked, and the session they go into, or why it was not read.
    Picked {
        /// The files read, up to `PICKED_MAX`.
        picked: Vec<Listed>,
        /// The picks past `PICKED_MAX`, not read.
        left: Vec<PathBuf>,
        /// The session.
        placing: Result<Placing, String>,
    },
    /// The undated runs were anchored, or why not; the files to import next as `how` says.
    Anchored {
        /// Why the move failed.
        result: Result<(), String>,
        /// Where the files go.
        how: How,
        /// The files.
        files: Vec<PathBuf>,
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
    /// What the person picked for the project's data.
    Data(PickedData),
    /// Files of any kind that the person picked in one dialog.
    Sorted(Sorted),
    /// The file is a saved bug report, which is no part of a session (PLAT-80).
    Report(PathBuf),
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
pub(crate) async fn open(api: Caller, pick: Pick, (how, spill): (How, Spill), origin: Origin) -> Done {
    let file = match pick {
        Pick::Path(file) => Some(file),
        Pick::Ask(picker, kind, folders) => match ask(picker, kind, &folders).await {
            Ok(files) => files.into_iter().next(),
            Err(why) => return Done::Cancelled(why),
        },
    };
    let Some(file) = file else { return Done::Cancelled(None) };
    if is_report(&file) {
        return Done::Report(file);
    }
    let result = send(&api, &file, (how, spill)).await;
    Done::Opened { file, how, origin, result }
}

/// The files of `kind` that `picker` gives, at least one, their folder kept for the next dialog; else why
/// none did, `None` when the person closed the dialog.
pub(crate) async fn ask(picker: Arc<dyn Picker>, kind: PickKind, folders: &Folders) -> Result<Vec<PathBuf>, Option<String>> {
    let files = picker.pick(kind, folders.of(kind)).await.map_err(Some)?;
    let first = files.first().ok_or(None)?;
    folders.picked(kind, first);
    Ok(files)
}

/// Whether `file` is a saved bug report by its name; no session reads a zip.
pub(crate) fn is_report(file: &std::path::Path) -> bool {
    ends_in(file, &["zip"])
}

/// The ending of a project.
const PROJECT: &str = "wwt";

/// The endings of the captures of network packets a session opens (NET-2).
pub(crate) const PACKETS: [&str; 3] = ["pcap", "pcapng", "cap"];

/// The endings of the CAN logs a session opens (CAN-8). An `.asc` may be a table too: [is_can_log] tells them apart.
pub(crate) const CAN_LOGS: [&str; 2] = ["log", "asc"];

/// The endings of the sound files a session opens (FILE-2, FILE-22).
pub(crate) const SOUNDS: [&str; 14] = [
    "wav", "flac", "ogg", "oga", "opus", "mp3", "m4a", "mp4", "aif", "aiff", "aifc", "caf", "w64", "rf64",
];

/// Whether a drop of `file` opens it, by its name: a project, a sound file, a capture of packets, a log of candump or a bug
/// report.
pub fn opens(file: &std::path::Path) -> bool {
    is_report(file) || is_sound(file) || ends_in(file, &PACKETS) || ends_in(file, &["log", PROJECT])
}

/// Whether the `.asc` file `file` is a log of a CAN bus and no table, by its first lines. It reads them from the disk.
pub(crate) fn is_can_log(file: &std::path::Path) -> bool {
    use std::io::Read as _;
    let head = || {
        let mut head = Vec::new();
        std::fs::File::open(file)?.take(CAN_HEAD.get()).read_to_end(&mut head)?;
        std::io::Result::Ok(head)
    };
    // a file that does not open is told where it is imported
    ends_in(file, &["asc"]) && head().is_ok_and(|head| sw_can::log::format_of(&head).is_some())
}

/// Bytes of a file that tell a log of a CAN bus.
const CAN_HEAD: Bytes<u64> = Bytes::new(4 << 10);

/// Whether `file` is a sound file by its name.
pub(crate) fn is_sound(file: &std::path::Path) -> bool {
    ends_in(file, &SOUNDS)
}

/// Asks for sound files to import, then reads the tracks each can go onto.
pub(crate) async fn pick_import(api: Caller, (picker, folders): (Arc<dyn Picker>, Folders)) -> Done {
    match ask(picker, PickKind::Audio, &folders).await {
        Ok(files) => read_picked(&api, files).await,
        Err(why) => Done::Cancelled(why),
    }
}

/// Reads the tracks each of the sounds `files` can go onto, and the session they go into.
pub(crate) async fn read_picked(api: &Caller, mut files: Vec<PathBuf>) -> Done {
    let left = files.split_off(files.len().min(PICKED_MAX));
    let mut picked = Vec::with_capacity(files.len());
    for file in files {
        let (tracks, time) = match file_path(&file) {
            Ok(path) => {
                let tracks = api.session().tapes().onto_tracks(&api.cx(), path.clone()).await;
                let time = api.session().tapes().file_time(&api.cx(), path).await;
                (tracks.map(|tracks| tracks.into_inner()).map_err(|e| e.to_string()), time.map_err(|e| e.to_string()))
            }
            Err(why) => (Err(why.clone()), Err(why)),
        };
        picked.push(Listed { file, tracks, time });
    }
    let placing = Placing::read(api).await;
    Done::Picked { picked, left, placing }
}

/// Asks for files of `kind` for the project's data.
pub(crate) async fn pick_data(picker: Arc<dyn Picker>, kind: PickKind, folders: Folders) -> Done {
    match ask(picker, kind, &folders).await {
        Ok(files) => Done::Data(PickedData { files, is_kept: kind == PickKind::File }),
        Err(why) => Done::Cancelled(why),
    }
}

/// Moves the undated runs as `moved` says, then answers the files to import as `how` says.
pub(crate) async fn anchor(api: Caller, moved: Moved, (how, files): (How, Vec<PathBuf>)) -> Done {
    let count = moved.runs.len();
    let result = match MaxLen::<Vec<RunId>, MOVE_RUNS_MAX>::new(moved.runs) {
        Ok(runs) => api.session().tapes().move_runs(&api.cx(), runs, moved.to).await.map_err(|e| e.to_string()),
        Err(e) => Err(format!("{count} runs are more than one move takes, {MOVE_RUNS_MAX}: {e}")),
    };
    Done::Anchored { result, how, files }
}

/// Removes `runs`, the files of the drop `offer`, in order; stops at the first that fails.
pub(crate) async fn remove(api: Caller, offer: u32, runs: Vec<RunId>) -> Done {
    let cx = api.cx();
    for run in runs {
        if let Err(error) = api.session().tapes().remove_file_run(&cx, run).await {
            return Done::Removed { offer, result: Err(error.to_string()) };
        }
    }
    Done::Removed { offer, result: Ok(()) }
}

/// Reads the jobs `jobs`.
pub(crate) async fn jobs(api: Caller, jobs: Vec<JobId>) -> Done {
    let cx = api.cx();
    let mut read = Vec::with_capacity(jobs.len());
    for job in jobs {
        read.push((job, api.session().jobs().one(&cx, job).await.map_err(|e| e.to_string())));
    }
    Done::Jobs(read)
}

/// Asks job `job` to stop.
pub(crate) async fn cancel(api: Caller, job: JobId) -> Done {
    let result = api.session().jobs().cancel(&api.cx(), job).await.map_err(|e| e.to_string());
    Done::Stopped { job, result }
}

/// `session.tapes.open_file` of `file`, or `session.tapes.open_file_onto` where `how` names a track.
async fn send(api: &Caller, file: &std::path::Path, (how, spill): (How, Spill)) -> Result<FileOpened, String> {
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

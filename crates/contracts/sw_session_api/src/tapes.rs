//! `session.tapes`: the tapes of the caller's session, and the files opened onto them.

use crate::{
    EXTRACT_TRACKS_MAX, FAR_FILES_MAX, FarFiles, FileOpened, FilePath, FileTime, MOVE_RUNS_MAX, ONTO_TRACKS_MAX, OntoStart, OntoTrack,
    OpenedFile, STRAYS_MAX, SessionError, Spill, StrayRun, TAPES_MAX, TapeInfo,
};
use sw_api_types::{RunId, SessionTime, TAPE_NAME_MAX, TapeId, TrackRef};
use ww_api::prelude::*;

/// The tapes of the caller's session and the files opened onto them (FILE-4).
#[ww_trait(local = "Tapes")]
pub trait TapesApi {
    /// The session's tapes, at most [TAPES_MAX].
    #[effect(read)]
    fn list() -> Result<MaxLen<RefVec<'i, TapeInfo<'i>>, TAPES_MAX>, SessionError>;

    /// Renames a tape.
    #[effect(edit)]
    fn rename(tape: TapeId, name: MaxLen<&'i str, TAPE_NAME_MAX>) -> Result<(), SessionError>;

    /// Opens a sound file (WAV, FLAC, Ogg, MP3, MP4, AIFF, CAF, W64) into the session as a run of the gathering tape,
    /// or of a tape of its own when `own_tape`, a track holding its samples, from `start` or else from now. A job reads
    /// it; the run joins its tape once read. A session without a disk refuses a file that does not fit its RAM limit
    /// with `NoRoom`, before reading. An agent's relative path is looked up as `open_file` does. A recording goes on
    /// meanwhile.
    #[effect(edit)]
    fn open_sound(path: FilePath<'i>, start: Option<SessionTime>, own_tape: bool) -> Result<OpenedFile, SessionError>;

    /// Opens the file at `path` by its extension: a project (`.wwt`) in a new session the caller is bound to, as `open`
    /// does; a sound file (`.wav`, `.flac`, `.ogg`, `.oga`, `.opus`, `.mp3`, `.m4a`, `.mp4`, `.aif`, `.aiff`, `.aifc`,
    /// `.caf`, `.w64`, `.rf64`) into the session, as `open_sound` does on the gathering tape, a large one first
    /// spilling the session as `spill` says. A sound starts at `at`, else at the time its own header says (a Broadcast
    /// WAV's `bext` origination), else now. A capture of network packets (`.pcap`, `.pcapng`, `.cap`) goes onto the gathering
    /// tape, its packets where their own times are, and is decoded (NET-2). A CAN log (`.log` of candump, `.asc`, or a capture of CAN frames) gives a track of frames for
    /// each bus (CAN-8). An MCAP file (`.mcap`) gives a track for each number and state of its topics, for its log lines and for its CAN buses (FILE-28). A VCD file (`.vcd`) gives one bank of the signals of a simulation or a logic analyzer, and a track for each real number, text and event, at most 1,000; one that counts below a nanosecond gives a track for each signal; `data.import` takes the scopes to read (FILE-38). An FST file (`.fst`) and a GHW file (`.ghw`) of a simulation are read the same way (FILE-40). A capture of sigrok or PulseView (`.sr`) gives a bank of its digital channels and a curve for each analog one; an export of Saleae Logic 2 comes by `data.import` (FILE-39). Any other extension is refused with `NotOpenable`. An agent's relative path is looked up in the app's folders: a project in the projects folder, a sound in the sounds folder, then in the
    /// projects folder (AI-9).
    #[effect(edit)]
    fn open_file(path: FilePath<'i>, at: Option<SessionTime>, spill: Spill) -> Result<FileOpened, SessionError>;

    /// Opens the sound file at `path` onto the sound track `track` of an earlier file, as `open_file` does a sound
    /// (FILE-4): its run joins the tape of the track's run and shows on the same lane, over its own span, from `start`.
    /// The run keeps its own file's name. A track of no sound file is refused with `NotSound`, a file of another
    /// channel count with `OtherChannels`; any rate fits. A large file asks first as `open_file` does.
    #[effect(edit)]
    fn open_file_onto(path: FilePath<'i>, track: TrackRef, start: OntoStart, spill: Spill) -> Result<FileOpened, SessionError>;

    /// When the sound file at `path` says it was made, and what says so (FILE-4): its `bext`, else its `ICRD`, else
    /// its FLAC `DATE` tag, else the time it was last modified. A time before 1981 is the zero of a clock nobody set
    /// and counts as none: `None` for a file that holds no date. An agent's path is as `open_file` takes it.
    #[effect(read)]
    fn file_time(path: FilePath<'i>) -> Result<Option<FileTime>, SessionError>;

    /// The tracks of the session that hold files of the kind of the file at `path`, which `open_file_onto` places it
    /// onto (FILE-5): for a sound, the sound tracks, oldest first, each with why it would refuse the file there. A path
    /// of no kind a track holds is refused with `NotOpenable`. An agent's path is as `open_file` takes it.
    #[effect(read)]
    fn onto_tracks(path: FilePath<'i>) -> Result<MaxLen<RefVec<'i, OntoTrack<'i>>, ONTO_TRACKS_MAX>, SessionError>;

    /// Removes run `run` of a file opened into the session, from its tape and its lane (FILE-4), so it can be opened
    /// again elsewhere; a tape left without runs goes. Refused with `NotFileRun` for any other run, and for a file
    /// still read.
    #[effect(destructive)]
    fn remove_file_run(run: RunId) -> Result<(), SessionError>;

    /// Moves runs `runs` of files on the session's clock as one group (FILE-13): the earliest to start at `start`, the
    /// others keeping their distance to it, each with its tracks, layers and results. The samples stay as read. Refused
    /// with `NotFileRun` for a run of no file, a file still read, or a file opened before a file's run could move. Each run
    /// is an entry of its own, which `session.history.undo` takes back.
    #[effect(edit)]
    fn move_runs(runs: MaxLen<RefVec<'i, RunId>, MOVE_RUNS_MAX>, start: SessionTime) -> Result<(), SessionError>;

    /// The files that stand at least a day from the rest of the session, at most [FAR_FILES_MAX] groups, the earliest first
    /// (FILE-13). The rest is what was recorded, or, among files alone, the one opened first and those near it. A file with a date stands at that date. `move_runs` with a group's `runs` and `near` puts it beside the
    /// rest; nothing moves by itself. Empty while all lies together, and for a session of one file.
    #[effect(read)]
    fn far_files() -> Result<MaxLen<RefVec<'i, FarFiles<'i>>, FAR_FILES_MAX>, SessionError>;

    /// Moves the runs of `tracks` to a new tape named `name`, else "tape-N", as one entry that `undo` takes back. A
    /// run moves whole, so `tracks` names every track of each; a tape left without runs goes.
    #[effect(edit)]
    fn extract(
        tracks: MaxLen<RefVec<'i, TrackRef>, EXTRACT_TRACKS_MAX>,
        name: Option<MaxLen<&'i str, TAPE_NAME_MAX>>,
    ) -> Result<TapeId, SessionError>;

    /// Removes a tape and its tracks from the session.
    #[effect(destructive)]
    fn remove(tape: TapeId) -> Result<(), SessionError>;

    /// The recordings the project holds that are on no tape, at most [STRAYS_MAX], the earliest first (REC-24): a crash
    /// or a full disk leaves one. The results of analyses, decoders and scripts lie on no tape by design and are not
    /// listed.
    #[effect(read)]
    fn on_no_tape() -> Result<MaxLen<RefVec<'i, StrayRun<'i>>, STRAYS_MAX>, SessionError>;

    /// Puts recording `run`, one `on_no_tape` lists, on a tape of its own named after its source, and gives the tape. It
    /// stands where it was recorded, or now where nothing tells when that was; a sound's can be moved after. Refused
    /// with `UnknownTape` for any other run.
    #[effect(edit)]
    fn adopt(run: RunId) -> Result<TapeId, SessionError>;
}

#[cfg(feature = "local")]
pub use crate::local::{Tapes, TapesDyn};

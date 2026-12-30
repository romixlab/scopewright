//! `session.tapes.open_sound`: a sound file opened into the session as a run of the gathering tape, or
//! of a tape of its own (FILE-2, PLAT-8).
//!
//! The app's own reader of sound files looks at the file and then reads it, both in the worker's process ([sw_data::import]):
//! the app itself parses nothing of a file from outside. A job ([crate::reading]) writes the samples on a series track of
//! the file's run, which then closes; the store holds the sound from then on, so a saved project keeps it without the file.
//! A person's path is used as given. An agent's is looked up in the app's sounds folder, then in its projects folder
//! ([folder_of]), and reaches any file the user can read while the setting `agents.read_anywhere` is on, else only
//! these folders (AI-9).
//! A file at least as large as the setting `session.new_tape_offer_bytes` that joins the gathering tape is offered a
//! tape of its own. A session without a disk refuses a file whose samples do not fit its RAM limit, before reading.

#[cfg(not(target_arch = "wasm32"))]
mod by_path;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use by_path::{file_date, find, folder_of, made_or_now, named_file, not_read, on_session, open, refused, sound_file};

use crate::edits::Who;
use crate::memory::Room;
use crate::process::Process;
use crate::reading::{self, Plan, Readers, Rewrite};
use crate::state::Session;
use std::path::Path;
use std::sync::Arc;
use sw_api_types::{SessionTime, TAPE_NAME_MAX, TapeId, TrackId};
use sw_data::import::{FileBytes as _, Looked, ReadAs};
use sw_imports::SourceFile;
use sw_items::tape::FileDate;
use sw_session::Joins;
use sw_session_api::{OpenedFile, SessionError, Spill};
use sw_session_host::calls::cut;
use sw_session_host::lock::locked;
use sw_settings::Bytes;
use sw_sound::{FoundSound, SoundError, Stored};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// What the log says of a sound file that did not open.
pub(crate) const NOT_OPENED: &str = "a sound file did not open";

/// The path of the job of a sound the person takes in from the import window: what a command that opened it would have.
const WINDOW: &str = "session.tapes.open_file";

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// A sound file found and opened, not read yet.
pub(crate) struct Found {
    /// The file, open: what was looked at is what is read.
    pub(crate) source: SourceFile,
    /// When it was last modified, as UTC since the Unix epoch; none where that is no date (FILE-13).
    #[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "a page places no file by its date"))]
    pub(crate) modified: Option<Nanos<i64>>,
    /// How its reader read it, and reads it again.
    pub(crate) read_as: ReadAs,
    /// What its reader found in it.
    pub(crate) looked: Looked,
    /// The sound in that.
    pub(crate) sound: FoundSound,
    /// Bytes its samples take in the store; the file's size where nothing counts them.
    pub(crate) bytes: Bytes,
}

/// Where a sound file's first sample goes, and what dates the run there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Start {
    /// Where, on the session's clock.
    pub(crate) at: SessionTime,
    /// What says the file was made then; `None` for a time asked or now (FILE-13).
    pub(crate) dated: Option<FileDate>,
}

impl Start {
    /// At `at`, undated: a time asked, or now.
    pub(crate) fn undated(at: SessionTime) -> Self {
        Self { at, dated: None }
    }
}

/// Where a sound file's run goes.
#[cfg_attr(
    target_arch = "wasm32",
    expect(dead_code, reason = "a page takes each sound onto a track of its own")
)]
pub(crate) enum Placing {
    /// On the gathering tape, a track of its own.
    Gathering,
    /// On a tape of its own, named after the file.
    OwnTape,
    /// Onto the track of an earlier file, a layer of it (FILE-4).
    Layer(Layer),
}

/// The track of an earlier file a sound file is placed onto (FILE-4).
pub(crate) struct Layer {
    /// The tape of its run, which the new run joins.
    pub(crate) tape: TapeId,
    /// The track, which the new run writes on.
    pub(crate) track: TrackId,
    /// The name of the earlier file, which names the track: the new run writes under it to land on that track.
    pub(crate) file: MaxLen<String, TAPE_NAME_MAX>,
    /// How the track stores a sample once the file is on it: the narrowest that holds both the file's samples and
    /// the track's (FILE-10). The new run stores so, so the store shows every run on it.
    pub(crate) stored: Stored,
    /// The runs the track shows, oldest first, written anew as `stored` where the track widens; empty where not.
    pub(crate) rewrites: Vec<Rewrite>,
    /// Bytes those runs take written anew.
    pub(crate) rewritten: Bytes,
}

impl Found {
    /// The sound that a reader `looked` at in `source` as `read_as` says.
    fn of(source: SourceFile, read_as: ReadAs, looked: Looked, modified: Option<Nanos<i64>>) -> Result<Self, SoundError> {
        let sound = FoundSound::of(&looked.found)?;
        let bytes = sound.bytes_as(sound.stored()).unwrap_or_else(|| source.size());
        Ok(Self { source, modified, read_as, looked, sound, bytes })
    }
}

/// Starts the job that reads `source` into `session` for `who`, as a reader `looked` at it as `read_as` says: from now, on a
/// track of its own. It is what the person takes in from the import window (DATA-15). A large one has the session go to disk
/// first.
///
/// # Errors
///
/// Why nothing is read, in a sentence.
pub(crate) fn take_in(
    process: &Process,
    (session, who): (&Arc<Session>, Who),
    (source, read_as, looked): (SourceFile, ReadAs, Looked),
) -> Result<OpenedFile, String> {
    let found = Found::of(source, read_as, looked, None).map_err(|error| error.to_string())?;
    let is_large = found.bytes >= locked(&process.tape_settings).import_spill_bytes;
    let spill = if is_large { Spill::First } else { Spill::Later };
    let start = Start::undated(session.clock.now());
    read(process, (session, who), found, (start, Placing::Gathering, spill), WINDOW).map_err(|error| error.to_string())
}

/// Starts the job of `command` that reads `found` into `session` for `who` from `start`, where `placing` says. The
/// session spills to disk first when `spill` is [Spill::First], or when the file would not fit its RAM limit
/// otherwise; a session without a disk refuses such a file. The file is written without the tapes' lock, which the
/// app takes every frame.
pub(crate) fn read(
    process: &Process,
    (session, who): (&Arc<Session>, Who),
    found: Found,
    (start, placing, spill): (Start, Placing, Spill),
    command: &'static str,
) -> Reply<OpenedFile> {
    let rewritten = match &placing {
        Placing::Layer(layer) => layer.rewritten,
        Placing::Gathering | Placing::OwnTape => Bytes::new(0),
    };
    let needed = Bytes::new(found.bytes.get().saturating_add(rewritten.get()));
    let spill_first = match crate::memory::room_for(session, needed) {
        Room::Full(memory_max) => return Err(CallError::Api(SessionError::NoRoom { bytes: needed, memory_max })),
        Room::Spill => true,
        Room::Fits => spill == Spill::First && crate::memory::can_spill(session),
    };
    let named = Path::new(found.source.name());
    let file = name_of(named);
    let large = found.source.size() >= locked(&process.tape_settings).new_tape_offer_bytes;
    let gathers = matches!(placing, Placing::Gathering);
    let own = found.sound.stored();
    let (name, joins, layer, (stored, rewrites)) = match placing {
        Placing::Gathering => (name_of(named), Joins::Gathering, None, (own, Vec::new())),
        Placing::OwnTape => (name_of(named), Joins::Own(Some(name_of(named))), None, (own, Vec::new())),
        Placing::Layer(Layer { tape, track, file, stored, rewrites, .. }) => (file, Joins::Tape(tape), Some(track), (stored, rewrites)),
    };
    let bytes = found.bytes;
    let plan = Plan {
        found,
        name,
        file,
        layer,
        joins,
        start,
        stored,
        rewrites,
        spill_first,
        command,
    };
    let readers = Readers {
        importer: locked(&process.importer).clone(),
        in_use: process.modules_in_use().readers,
    };
    let (job, run) = reading::start(session, who, (plan, readers))?;
    Ok(OpenedFile { job, run, bytes, offer_own_tape: large && gathers })
}

/// The file's name cut to `N` bytes: the name of its track, of its own tape (`TAPE_NAME_MAX`) and of its run's file
/// (`sw_items::tape::FILE_NAME_MAX`, FILE-4).
pub(crate) fn name_of<const N: usize>(file: &Path) -> MaxLen<String, N> {
    let name = file.file_name().map_or_else(|| "sound".into(), |name| name.to_string_lossy());
    MaxLen::new(cut(&name, N).to_owned()).expect("cut to N bytes")
}

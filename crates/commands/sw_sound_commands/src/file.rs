//! `session.tapes.open_file`: a file opened by its extension, a project or a sound (FILE-3).
//!
//! A project (`.wwt`) opens in a new session the caller is bound to, as `session.open` does. A sound
//! ([sw_sound_files::EXTENSIONS]) joins the gathering tape, as `session.tapes.open_sound` does, from the
//! time asked, else the time its own header says it was made, else now. A sound whose samples take at least
//! `session.import_spill_bytes`, opened into a session in RAM with a disk, is read only once the caller says whether the
//! session spills first (FILE-2). A file of items, such as a capture of packets, is read by the app's reader of its
//! kind. Any other extension is refused, and the refusal says what opens.

use crate::items_file::{self, ItemsFile};
use crate::{SoundHost, SoundSession as _, sound};
use std::path::Path;
use sw_api_types::SessionTime;
use sw_session_api::{FileOpened, SessionError, Spill};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;

/// What a file the app opens is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A Scopewright project.
    Project,
    /// A sound file.
    Sound,
    /// A file of items.
    Items(ItemsFile),
}

/// What the file at `path` is by its extension, in any case; `None` for one nothing opens.
pub(crate) fn kind(path: &str) -> Option<Kind> {
    let extension = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "wwt" => Some(Kind::Project),
        sound if sw_sound_files::EXTENSIONS.contains(&sound) => Some(Kind::Sound),
        items => ItemsFile::of(items).map(Kind::Items),
    }
}

/// Opens the file at `path` as the caller's: see the module.
pub fn open<H: SoundHost>(
    process: &H,
    cx: &CallContext,
    path: &str,
    (at, spill): (Option<SessionTime>, Spill),
) -> Result<FileOpened, CallError<SessionError>> {
    match kind(path) {
        Some(Kind::Project) => process.open_project(cx, path).map(FileOpened::Project),
        Some(Kind::Sound) => open_sound(process, cx, path, (at, spill)),
        Some(Kind::Items(kind)) => items_file::open(process, cx, (path, kind), (at, spill)),
        None => Err(CallError::Api(SessionError::NotOpenable)),
    }
}

/// Opens the sound file at `path` on the gathering tape, or asks first whether the session spills.
fn open_sound<H: SoundHost>(
    process: &H,
    cx: &CallContext,
    path: &str,
    (at, spill): (Option<SessionTime>, Spill),
) -> Result<FileOpened, CallError<SessionError>> {
    let found = sound::find(process, cx, path)?;
    let session = process.session(cx)?;
    let asks = found.bytes >= locked(process.tape_settings()).import_spill_bytes;
    if spill == Spill::Ask && asks && session.can_spill() {
        return Ok(FileOpened::SpillAsked { bytes: found.bytes });
    }
    let start = match at {
        Some(at) => sound::Start::undated(at),
        None => sound::made_or_now(process, cx, &found)?,
    };
    let who = session.who(cx)?;
    sound::read(
        process,
        (&session, who),
        found,
        (start, sound::Placing::Gathering, spill),
        "session.tapes.open_file",
    )
    .map(FileOpened::Sound)
}

#[cfg(test)]
mod tests {
    use super::{ItemsFile, Kind, kind};

    #[test]
    fn an_extension_picks_what_opens_in_any_case() {
        assert_eq!(kind("/a/b.wwt"), Some(Kind::Project));
        assert_eq!(kind("take.WAV"), Some(Kind::Sound));
        assert_eq!(kind("take.Flac"), Some(Kind::Sound));
        assert_eq!(kind("take.M4A"), Some(Kind::Sound));
        for ogg in ["note.ogg", "note.oga", "note.Opus"] {
            assert_eq!(kind(ogg), Some(Kind::Sound), "{ogg}");
        }
        assert_eq!(kind("dump.PCAPNG"), Some(Kind::Items(ItemsFile::Packets)));
        assert_eq!(kind("candump-2026.log"), Some(Kind::Items(ItemsFile::CanLog)));
        assert_eq!(kind("run_0.mcap"), Some(Kind::Items(ItemsFile::Mcap)));
        assert_eq!(kind("adder.vcd"), Some(Kind::Items(ItemsFile::Vcd)));
        assert_eq!(kind("adder.FST"), Some(Kind::Items(ItemsFile::Fst)));
        assert_eq!(kind("adder.ghw"), Some(Kind::Items(ItemsFile::Ghw)));
        assert_eq!(kind("i2c.SR"), Some(Kind::Items(ItemsFile::Sigrok)));
        assert_eq!(kind("digital.csv"), None, "a table may end so too");
        assert_eq!(kind("notes.txt"), None);
        assert_eq!(kind("wav"), None);
    }
}

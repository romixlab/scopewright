//! Whether a file is a sound, by its first bytes, and why.

use eventfull_reader_module::api::{FileHeadOwned, Sure};
use eventfull_reader_module::tables::sentence;
use sw_sound_files::source::{facts_text, source};
use sw_sound_files::{Opening, Sign, SoundFile, SoundFileError, Told, told};
use ww_si::Bytes;

use crate::blocks::Blocks;

/// The kinds of MP4 that hold sound alone, as the box at the start names them.
const SOUND_BRANDS: [&[u8]; 2] = [b"M4A ", b"M4B "];

/// Whether `file` is a sound, with the reason as a sentence. None for one whose first bytes say nothing of a sound, whatever
/// its extension.
pub(crate) fn sound(file: &FileHeadOwned) -> Option<(Sure, String)> {
    let size = Bytes::new(file.file.size);
    let told = told(&file.head, size)?;
    let why = why(told);
    let is_behind = told.sign == Sign::Behind;
    Some(match opened(file, size) {
        Ok(sound) => {
            let sure = if is_behind { Sure::Perhaps } else { Sure::Sure };
            (sure, sentence(&format!("{why}: {}.", facts_text(&source(&sound)))))
        }
        Err(SoundFileError::Wanted { .. }) => (unopened(told, &file.head), format!("{why}.")),
        // what looked like a sound inside of something else is none
        Err(SoundFileError::Unknown) => return None,
        Err(_) if is_behind => return None,
        Err(error) => (Sure::No, sentence(&format!("{why}, but {error}."))),
    })
}

/// The sound of `file`, as far as its first bytes open it.
fn opened(file: &FileHeadOwned, size: Bytes<u64>) -> Result<SoundFile, SoundFileError> {
    let blocks = Blocks::of_head(&file.head, size);
    Opening::new(blocks.source(), extension(&file.file.name))?.step()
}

/// How sure it is that a file which begins with `head` holds a sound, where its first bytes do not open it.
fn unopened(told: Told, head: &[u8]) -> Sure {
    let is_film = told.format == "MP4" && !SOUND_BRANDS.iter().any(|brand| head.get(8..12) == Some(*brand));
    match told.sign {
        Sign::Mark | Sign::Frames if !is_film => Sure::Sure,
        _ => Sure::Perhaps,
    }
}

/// What says that a file is a sound, as the start of a sentence.
fn why(Told { format, sign }: Told) -> String {
    match sign {
        Sign::Mark => format!("The file begins as {format} files do"),
        Sign::Frames => format!("The file begins with frames of {format} sound"),
        Sign::Tags => format!("The file begins with tags, as {format} files do"),
        Sign::Behind => format!("The file holds {format} sound behind something else"),
    }
}

/// The extension of the file `name`.
pub(crate) fn extension(name: &str) -> Option<&str> {
    name.rsplit_once('.').map(|(_, extension)| extension)
}

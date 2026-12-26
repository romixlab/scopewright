//! Small made projects written to a folder, for the tests of what reads a project without the app (SCR-11). Every number
//! in them follows from its place, so a test knows what to expect.

mod runs;
mod tables;

pub use runs::{FIRST_SAMPLES, GAP_END, GAP_START, LATE, RATE, SAMPLES, SCALE_SHIFT, STARTED, frame_start, number};
pub use tables::{PICTURE, TABLE_ROWS, TEXT, level};

use std::path::Path;
use sw_can::carrying_frames;
use sw_capture::{Captures, SessionClock, Tick};
use sw_session::Tapes;

/// What a writer or the disk refused.
pub type Failed = Box<dyn core::error::Error + Send + Sync>;

/// The name of the project in the folder of each case.
pub const PROJECT: &str = "made.wwt";
/// The cases [write_all] makes, a folder each.
pub const CASES: [&str; 5] = ["whole", "alone", "flipped", "cut", "written"];

/// The record of the session that writes.
const SESSION: [u8; 16] = [7; 16];

/// Writes every case of [CASES] into `folder`.
///
/// # Errors
///
/// [Failed] when a file does not write.
pub fn write_all(folder: &Path) -> Result<(), Failed> {
    let [whole, alone, flipped, cut, written] = CASES.map(|case| folder.join(case));
    self::whole(&whole)?;
    copy(&whole, &alone, false)?;
    copy(&whole, &flipped, true)?;
    flip(&flipped)?;
    copy(&whole, &cut, true)?;
    let project = cut.join(PROJECT);
    let bytes = std::fs::read(&project)?;
    std::fs::write(&project, bytes.get(..bytes.len() * 2 / 3).unwrap_or_default())?;
    self::written(&folder.join("being_written"), &written)
}

/// Writes the whole project into `folder`: two tapes of three runs, a table, a grid and two files.
///
/// # Errors
///
/// As [write_all].
pub fn whole(folder: &Path) -> Result<(), Failed> {
    let captures = session(folder)?;
    let mut tapes = Tapes::new(captures.clone(), SESSION);
    runs::file_runs(&mut tapes)?;
    tapes.store()?;
    tables::entries(captures.store())?;
    captures.close()?;
    Ok(())
}

/// Copies the project a session still writes in `folder` to `copied`, as a synced folder holds it meanwhile.
///
/// # Errors
///
/// As [write_all].
pub fn written(folder: &Path, copied: &Path) -> Result<(), Failed> {
    let captures = session(folder)?;
    let going_on = runs::going_on(&captures)?;
    captures.seal()?;
    copy(folder, copied, true)?;
    drop(going_on);
    captures.close()?;
    Ok(())
}

/// A session that writes a new project into `folder`, its time 0 at [STARTED] less a second.
fn session(folder: &Path) -> Result<Captures, Failed> {
    std::fs::create_dir_all(folder)?;
    let clock = SessionClock::new(SESSION, Tick(STARTED - runs::SECOND));
    Ok(carrying_frames(Captures::open(&folder.join(PROJECT), 1, clock)?))
}

/// Copies the project of `from` into `to`, with its folder of files or without.
fn copy(from: &Path, to: &Path, with_files: bool) -> Result<(), Failed> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let into = to.join(entry.file_name());
        if !entry.file_type()?.is_dir() {
            std::fs::copy(entry.path(), into)?;
        } else if with_files {
            copy(&entry.path(), &into, true)?;
        }
    }
    Ok(())
}

/// Changes a byte in the middle of the largest file beside the project of `folder`: samples lie there.
fn flip(folder: &Path) -> Result<(), Failed> {
    let mut largest: Option<(u64, std::path::PathBuf)> = None;
    let mut folders = vec![folder.to_owned()];
    while let Some(next) = folders.pop() {
        for entry in std::fs::read_dir(next)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                folders.push(entry.path());
            } else if entry.file_name() != PROJECT {
                largest = largest.max(Some((entry.metadata()?.len(), entry.path())));
            }
        }
    }
    let (_, file) = largest.ok_or("the project has no file of samples")?;
    let mut bytes = std::fs::read(&file)?;
    let middle = bytes.len() / 2;
    *bytes.get_mut(middle).ok_or("the file of samples is empty")? ^= 0x55;
    std::fs::write(file, bytes)?;
    Ok(())
}

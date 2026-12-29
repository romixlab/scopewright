//! A sound file taken into a session (FILE-2): from the call to the end of the job that reads it, and the most memory
//! the app's own process took meanwhile.
//!
//! The session lies in a file from the start, as a large sound's does, so what the process holds is what the import
//! needs and no recording.

use crate::demo::millis;
use futures_lite::future::block_on;
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_commands::{Commands, Limits};
use sw_session_api::{FileOpened, FilePathOwned, JobStateOwned, Jobs as _, Session as _, Spill, Tapes as _};
use sw_session_host::{Clock as _, SystemClock, Threads};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// The imports of each file.
const ROUNDS: usize = 5;
/// How often the job is looked at.
const LOOK: Duration = Duration::from_millis(1);

/// How long the import of `file` into a session of its own took, and the most the process held then.
fn import(file: &Path) -> io::Result<(Duration, Option<Bytes<u64>>)> {
    let root = tempfile::tempdir()?;
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("bench", Settings::default(), clock.now()).map_err(io::Error::other)?;
    let folders = sw_paths::Folders::under(root.path().to_owned());
    let commands =
        Commands::on_files(Arc::new(actors), clock, Arc::new(Threads), folders, [7; 16], Limits::default()).map_err(io::Error::other)?;
    let served = commands.served();
    let (cx, session) = (CallContext::local(), served.session());
    let text = file.to_str().ok_or_else(|| io::Error::other("the path of a sound is text"))?;
    let path =
        FilePathOwned(MaxLen::new(text.to_owned()).map_err(|text| io::Error::other(format!("the path of a sound is too long: {text}")))?);
    most_held_anew();
    let from = Instant::now();
    let opened = block_on(session.tapes().open_file(&cx, path, None, Spill::First)).map_err(|error| io::Error::other(error.to_string()))?;
    let FileOpened::Sound(opened) = opened else {
        return Err(io::Error::other("not a sound"));
    };
    ended(file, || {
        let job = block_on(session.jobs().one(&cx, opened.job));
        job.map(|job| job.state).map_err(|error| io::Error::other(error.to_string()))
    })?;
    Ok((from.elapsed(), most_held()))
}

/// Waits until the job that takes `file` in is done, by its `state`.
fn ended(file: &Path, state: impl Fn() -> io::Result<JobStateOwned>) -> io::Result<()> {
    loop {
        match state()? {
            JobStateOwned::Running => std::thread::sleep(LOOK),
            JobStateOwned::Done => return Ok(()),
            ended => return Err(io::Error::other(format!("{}: {ended:?}", file.display()))),
        }
    }
}

/// Has the system count the most memory from now on; where it does not, the number is that since the start.
fn most_held_anew() {
    std::fs::write("/proc/self/clear_refs", "5").ok();
}

/// The most memory of this process, where the system tells it.
fn most_held() -> Option<Bytes<u64>> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|line| line.strip_prefix("VmHWM:"))?;
    line.trim().strip_suffix("kB")?.trim().parse().ok().map(|held: u64| Bytes::new(held * 1024))
}

/// The table: the shortest and the longest import of each file, and the most memory of all its imports.
///
/// # Errors
///
/// A file that is no sound, or cannot be read.
pub(crate) fn run(files: &[&str]) -> io::Result<String> {
    let mut table = "| Import of | Shortest | Longest | Most memory of the app |\n|---|---:|---:|---:|\n".to_owned();
    for file in files.iter().map(PathBuf::from) {
        let took = (0..ROUNDS).map(|_| import(&file)).collect::<io::Result<Vec<_>>>()?;
        let (shortest, longest) = (took.iter().map(|(took, _)| *took).min(), took.iter().map(|(took, _)| *took).max());
        let held = took.iter().filter_map(|(_, held)| *held).max();
        let held = held.map_or_else(|| "not told".to_owned(), |held| format!("{} MiB", held.get() >> 20));
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let (shortest, longest) = (shortest.unwrap_or_default(), longest.unwrap_or_default());
        writeln!(table, "| {name} | {} | {} | {held} |", millis(shortest), millis(longest)).expect("a string");
    }
    Ok(table)
}

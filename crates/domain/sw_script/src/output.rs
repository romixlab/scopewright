//! What a run printed: the newest lines in memory, all of them in a file once there are more.

use crate::limits::Limits;
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use sw_api_types::SessionTime;
use sw_script_api::{LINE_MAX, LINES_PAGE_MAX, OutputLineOwned, OutputPageOwned};
use ww_api::prelude::MaxLen;
use ww_si::units::{Byte, Line};
use ww_si::{Count, Index, Millis};

/// How the name of each file of output starts.
const FILE_PREFIX: &str = "script-output-";
/// A file no app wrote to for so long was left by one that crashed.
const FILE_AGE_MAX: Millis<u32> = Millis::new(7 * 24 * 60 * 60 * 1_000);
/// Most files looked at for old ones.
const FILES_LOOKED_MAX: usize = 1_024;

/// A line and when it was printed.
pub(crate) type Printed = (SessionTime, String);

/// The lines of a run: the newest are kept, all are counted.
#[derive(Debug)]
pub struct Output {
    lines: VecDeque<Printed>,
    printed: Count<Line, u32>,
    limits: Limits,
}

/// How many lines, as an index into them.
fn length(lines: impl ExactSizeIterator) -> u32 {
    u32::try_from(lines.len()).unwrap_or(u32::MAX)
}

/// `text` cut to `max` bytes, at a character.
pub(crate) fn clipped(text: &str, max: usize) -> &str {
    &text[..text.floor_char_boundary(max)]
}

impl Output {
    /// No lines yet, kept within `limits`.
    #[must_use]
    pub fn new(limits: Limits) -> Self {
        Self { lines: VecDeque::new(), printed: Count::new(0), limits }
    }

    /// Adds `text`, printed at `at`, each of its lines on its own and cut to the longest. Answers the lines that made
    /// room, the oldest first.
    pub fn print(&mut self, at: SessionTime, text: &str) -> Vec<(SessionTime, String)> {
        let line_max = usize::try_from(self.limits.line_max.get()).unwrap_or(LINE_MAX).min(LINE_MAX);
        let lines_max = usize::try_from(self.limits.lines_max.get()).unwrap_or(usize::MAX);
        let mut gone = Vec::new();
        for line in text.split('\n') {
            while self.lines.len() >= lines_max.max(1) {
                gone.extend(self.lines.pop_front());
            }
            self.lines.push_back((at, clipped(line.trim_end_matches('\r'), line_max).to_owned()));
            self.printed = Count::new(self.printed.get().saturating_add(1));
        }
        gone
    }

    /// The lines still kept, the oldest first.
    pub(crate) fn kept(&self) -> Vec<Printed> {
        self.lines.iter().cloned().collect()
    }

    /// The lines printed, also those no longer kept.
    #[must_use]
    pub fn printed(&self) -> Count<Line, u32> {
        self.printed
    }

    /// At most `limit` lines from `from` on, of those still kept.
    #[must_use]
    pub fn page(&self, from: Index<Line, u32>, limit: u16) -> OutputPageOwned {
        let first = self.printed.get().saturating_sub(length(self.lines.iter()));
        let start = from.get().max(first);
        let limit = usize::from(limit).clamp(1, LINES_PAGE_MAX);
        let skipped = usize::try_from(start - first).unwrap_or(usize::MAX);
        let lines: Vec<_> = (start..)
            .zip(self.lines.iter().skip(skipped))
            .take(limit)
            .map(|(line, kept)| owned(line, kept))
            .collect();
        let next = start.saturating_add(length(lines.iter()));
        OutputPageOwned {
            next: (next < self.printed.get()).then(|| Index::new(next)),
            lines: MaxLen::new(lines).expect("at most LINES_PAGE_MAX lines were taken"),
        }
    }
}

fn owned(line: u32, (at, text): &(SessionTime, String)) -> OutputLineOwned {
    OutputLineOwned {
        line: Index::new(line),
        at: *at,
        text: MaxLen::new(text.clone()).expect("a line is cut to LINE_MAX as it is printed"),
    }
}

/// The file of a run's lines; there is none before the first line had to make room. It goes with its run.
#[derive(Debug, Default)]
pub(crate) struct OutputFile {
    /// Where it may be; `None` keeps no file.
    folder: Option<PathBuf>,
    /// What tells the files of one app apart.
    name: String,
    /// What the lines that make room may still take.
    room: Count<Byte, u64>,
    /// Kept for the newest lines, which come last.
    end_room: Count<Byte, u64>,
    left_out: Count<Line, u32>,
    open: Option<(PathBuf, BufWriter<File>)>,
}

/// Most bytes of a line in the file beside its text: its time and what stands around it.
const LINE_EXTRA_MAX: u64 = 25;
/// Most bytes of the line that says how many were left out.
const NOTE_MAX: u64 = 40;

/// `line` as it stands in the file.
fn filed((at, text): &Printed) -> String {
    format!("{} ns\t{text}\n", at.raw())
}

impl OutputFile {
    /// A file in `folder` for the run `name`, made once a line goes there and never longer than `limits` say.
    pub(crate) fn new(folder: Option<PathBuf>, name: String, limits: &Limits) -> Self {
        let max = limits.output_file_max.get();
        let line_max = u64::from(limits.line_max.get()).saturating_add(LINE_EXTRA_MAX);
        let end = u64::from(limits.lines_max.get()).saturating_mul(line_max).saturating_add(NOTE_MAX).min(max / 2);
        Self {
            folder,
            name,
            room: Count::new(max - end),
            end_room: Count::new(end),
            left_out: Count::new(0),
            open: None,
        }
    }

    /// The lines that found no room in it.
    pub(crate) fn left_out(&self) -> Count<Line, u32> {
        self.left_out
    }

    /// Counts `lines` more that found no room.
    fn leave_out(&mut self, lines: &[Printed]) {
        self.left_out = Count::new(self.left_out.get().saturating_add(length(lines.iter())));
    }

    /// Where it is, once there is one.
    pub(crate) fn path(&self) -> Option<&Path> {
        self.open.as_ref().map(|(path, _)| path.as_path())
    }

    /// Adds `lines`. After an error it takes no more; where they find no room, it counts them for [Self::finish].
    pub(crate) fn add(&mut self, lines: &[Printed]) -> io::Result<()> {
        if lines.is_empty() || self.folder.is_none() {
            return Ok(());
        }
        let done = self.write(lines);
        if done.is_err() {
            self.folder = None;
        }
        done
    }

    fn write(&mut self, lines: &[Printed]) -> io::Result<()> {
        let Some(folder) = &self.folder else { return Ok(()) };
        let (_, file) = match &mut self.open {
            Some(open) => open,
            closed => closed.insert(create(folder, &self.name)?),
        };
        for (index, line) in lines.iter().enumerate() {
            let text = filed(line);
            let Some(room) = self.room.get().checked_sub(text.len() as u64) else {
                // a shorter line after this one would stand there as if nothing were missing
                self.room = Count::new(0);
                self.leave_out(&lines[index..]);
                break;
            };
            self.room = Count::new(room);
            file.write_all(text.as_bytes())?;
        }
        Ok(())
    }

    /// Adds the lines still kept, when there is a file: all of them, or the newest that find room, after a line that
    /// says how many are missing before them.
    pub(crate) fn finish(&mut self, kept: &[Printed]) -> io::Result<()> {
        if self.open.is_none() || self.folder.is_none() {
            return Ok(());
        }
        let mut room = (self.room.get() + self.end_room.get()).saturating_sub(NOTE_MAX);
        let fits = |line: &&Printed| {
            let left = room.checked_sub(filed(line).len() as u64);
            room = left.unwrap_or(room);
            left.is_some()
        };
        let first = kept.len() - kept.iter().rev().take_while(fits).count();
        self.leave_out(&kept[..first]);
        let left_out = self.left_out.get();
        let Some((_, file)) = &mut self.open else { return Ok(()) };
        if left_out > 0 {
            writeln!(file, "{left_out} lines are left out here")?;
        }
        for line in &kept[first..] {
            file.write_all(filed(line).as_bytes())?;
        }
        file.flush()
    }
}

impl Drop for OutputFile {
    fn drop(&mut self) {
        if let Some((path, file)) = self.open.take() {
            drop(file);
            // one that is gone already, or cannot go now, goes with the old ones of a later run
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Makes the file of the run `name` in `folder`. One that is there belongs to another app and is not touched.
fn create(folder: &Path, name: &str) -> io::Result<(PathBuf, BufWriter<File>)> {
    if cfg!(target_arch = "wasm32") {
        return Err(io::Error::new(io::ErrorKind::Unsupported, "a page keeps no files"));
    }
    std::fs::create_dir_all(folder)?;
    remove_old(folder);
    // the time too: a crashed app may have had this app's number
    let started = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    let path = folder.join(format!("{FILE_PREFIX}{}-{name}-{started}.txt", std::process::id()));
    let file = OpenOptions::new().write(true).create_new(true).open(&path)?;
    Ok((path, BufWriter::new(file)))
}

/// Removes the files that apps which crashed left in `folder`; one that cannot be looked at stays.
fn remove_old(folder: &Path) {
    let Ok(files) = std::fs::read_dir(folder) else { return };
    for file in files.take(FILES_LOOKED_MAX).flatten() {
        let is_ours = file.file_name().to_str().is_some_and(|name| name.starts_with(FILE_PREFIX));
        let changed = file.metadata().and_then(|about| about.modified()).ok();
        let age = changed.and_then(|changed| changed.elapsed().ok());
        if is_ours && age.is_some_and(|age| age > Duration::from(FILE_AGE_MAX)) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for the test `name`, which goes with it.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("sw_script-{}-{name}", std::process::id()));
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_file_holds_every_line_and_goes_with_its_run() {
        let folder = Folder::new("every_line");
        let limits = Limits { lines_max: Count::new(2), ..Limits::default() };
        let mut output = Output::new(limits);
        let mut file = OutputFile::new(Some(folder.0.clone()), "1".to_owned(), &limits);
        file.add(&output.print(at(), "a\nb")).expect("nothing to write");
        assert_eq!(file.path(), None, "no line had to make room");
        file.add(&output.print(at(), "c\nd")).expect("it is written");
        file.finish(&output.kept()).expect("it is written");
        let path = file.path().expect("there is a file").to_owned();
        let written = std::fs::read_to_string(&path).expect("it reads");
        assert_eq!(written, "0 ns\ta\n0 ns\tb\n0 ns\tc\n0 ns\td\n");
        drop(file);
        assert!(!path.exists(), "it goes with its run");
    }

    #[test]
    fn a_file_at_its_longest_keeps_the_start_and_the_end() {
        let folder = Folder::new("longest");
        let limits = Limits {
            lines_max: Count::new(2),
            output_file_max: Count::new(200),
            ..Limits::default()
        };
        let mut output = Output::new(limits);
        let mut file = OutputFile::new(Some(folder.0.clone()), "1".to_owned(), &limits);
        for line in 0..100 {
            file.add(&output.print(at(), &format!("line {line}"))).expect("it is written");
        }
        file.finish(&output.kept()).expect("it is written");
        let written = std::fs::read_to_string(file.path().expect("there is a file")).expect("it reads");
        assert!(written.len() <= 200, "{} bytes", written.len());
        assert!(written.starts_with("0 ns\tline 0\n0 ns\tline 1\n"), "{written}");
        assert!(written.ends_with(" lines are left out here\n0 ns\tline 98\n0 ns\tline 99\n"), "{written}");
        let lines = u32::try_from(written.lines().count() - 1).expect("few");
        assert_eq!(file.left_out().get(), 100 - lines, "it says how many are missing");
    }

    #[test]
    fn an_end_longer_than_its_room_keeps_its_newest_lines() {
        let folder = Folder::new("long_end");
        let limits = Limits { output_file_max: Count::new(100), ..Limits::default() };
        let mut file = OutputFile::new(Some(folder.0.clone()), "1".to_owned(), &limits);
        let lines: Vec<_> = (0..50).map(|line| (at(), format!("line {line}"))).collect();
        file.add(&lines[..1]).expect("it is written");
        file.finish(&lines[1..]).expect("it is written");
        let written = std::fs::read_to_string(file.path().expect("there is a file")).expect("it reads");
        assert!(written.len() <= 100 && written.ends_with("0 ns\tline 49\n"), "{written}");
    }

    use ww_si::Nanos;

    fn at() -> SessionTime {
        SessionTime::new(Nanos::new(0))
    }

    #[test]
    fn the_newest_lines_are_kept_and_all_are_counted() {
        let mut output = Output::new(Limits { lines_max: Count::new(3), ..Limits::default() });
        output.print(at(), "a\nb\r\nc\nd\ne");
        let page = output.page(Index::new(0), 2);
        let lines: Vec<_> = page.lines.iter().map(|line| (line.line.get(), line.text.as_str())).collect();
        assert_eq!(lines, [(2, "c"), (3, "d")], "the first two are no longer kept");
        assert_eq!((output.printed().get(), page.next.map(Index::get)), (5, Some(4)));
        assert_eq!(output.page(Index::new(5), 9).next, None, "nothing after the last");
    }

    #[test]
    fn a_long_line_is_cut_at_a_character() {
        let mut output = Output::new(Limits { line_max: Count::new(3), ..Limits::default() });
        output.print(at(), "aäää");
        assert_eq!(output.page(Index::new(0), 1).lines[0].text.as_str(), "aä");
    }
}

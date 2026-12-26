//! Where the export goes: a file, or the standard output.

use std::ffi::OsString;
use std::io::{BufWriter, Error, ErrorKind, IsTerminal as _, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use vc_ui::{Exit, ExitError};

/// The extension of a project's file, which no export writes over.
const PROJECT: &str = "wwt";
/// Bytes kept before the standard output takes them.
const BUFFER: usize = 256 * 1024;

/// Where the export goes.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Output {
    /// To this file; one that is there is replaced once the new one is whole.
    File(PathBuf),
    /// To the standard output.
    Standard,
}

impl Output {
    /// What `-o` says; without it the standard output, where that is no terminal.
    pub(super) fn of(given: Option<&Path>) -> Result<Self, ExitError> {
        let Some(path) = given else {
            if std::io::stdout().is_terminal() {
                let why = "the data would go to this terminal: give -o FILE, or -o - to have it here";
                return Err(Exit::BAD_ARGS.error(why));
            }
            return Ok(Self::Standard);
        };
        if path.as_os_str() == "-" {
            return Ok(Self::Standard);
        }
        writable(path)?;
        Ok(Self::File(path.to_owned()))
    }
}

/// Refuses a folder and a project's file.
pub(super) fn writable(path: &Path) -> Result<(), ExitError> {
    let why = if path.is_dir() {
        "is a folder"
    } else if path.extension().is_some_and(|found| found.eq_ignore_ascii_case(PROJECT)) {
        "is a project's file, which no export writes over"
    } else {
        return Ok(());
    };
    Err(Exit::BAD_ARGS.error(format!("{} {why}", path.display())))
}

/// A pipe given to a format as its file: it takes bytes at its end only.
pub(super) struct Forward<'a> {
    out: BufWriter<&'a mut dyn Write>,
    at: u64,
}

impl<'a> Forward<'a> {
    pub(super) fn new(out: &'a mut dyn Write) -> Self {
        Self { out: BufWriter::with_capacity(BUFFER, out), at: 0 }
    }
}

impl Write for Forward<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let taken = self.out.write(bytes)?;
        self.at = self.at.saturating_add(u64::try_from(taken).unwrap_or(u64::MAX));
        Ok(taken)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.out.flush()
    }
}

impl Seek for Forward<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        match to {
            SeekFrom::Current(0) | SeekFrom::End(0) => Ok(self.at),
            SeekFrom::Start(at) if at == self.at => Ok(at),
            _ => Err(Error::new(
                ErrorKind::Unsupported,
                "the format goes back in its file, which a pipe cannot: give -o FILE",
            )),
        }
    }
}

/// The file beside `out` for `tail`, how the name of a further file of the export ends after the common part; `first` is
/// how that of the first one ends.
pub(super) fn beside(out: &Path, first: &str, tail: &str) -> PathBuf {
    let name = out.file_name().unwrap_or_default();
    let stem = name.to_str().and_then(|name| name.strip_suffix(first)).filter(|stem| !stem.is_empty());
    let mut named = stem.map_or_else(|| name.to_owned(), OsString::from);
    named.push(tail);
    out.with_file_name(named)
}

#[cfg(test)]
mod tests {
    use super::{Forward, beside, writable};
    use std::io::{Seek as _, SeekFrom, Write as _};
    use std::path::Path;

    #[test]
    fn a_pipe_goes_forward_only() {
        let mut taken = Vec::new();
        let mut pipe = Forward::new(&mut taken);
        pipe.write_all(b"abc").expect("taken");
        assert_eq!(pipe.stream_position().expect("known"), 3);
        assert_eq!(pipe.seek(SeekFrom::Start(3)).expect("where it is"), 3);
        assert!(pipe.seek(SeekFrom::Start(0)).is_err());
        pipe.flush().expect("flushed");
        drop(pipe);
        assert_eq!(taken, b"abc");
    }

    #[test]
    fn a_further_file_lies_beside_the_first() {
        assert_eq!(beside(Path::new("a/b.csv"), ".csv", "-2.csv"), Path::new("a/b-2.csv"));
        assert_eq!(beside(Path::new("a/b"), ".csv", "-2.csv"), Path::new("a/b-2.csv"));
    }

    #[test]
    fn a_projects_file_is_never_written_over() {
        assert!(writable(Path::new("bench.WWT")).is_err());
        assert!(writable(Path::new("bench.arrow")).is_ok());
    }
}

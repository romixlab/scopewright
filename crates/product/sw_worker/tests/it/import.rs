//! The reader of an import in the worker's program, as the app runs it.

use crate::PROGRAM;
use core::ops::ControlFlow;
use eventfull_dataset::{Columns, Values};
use std::io::Cursor;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use sw_data::import::{ImportError, Importer, Report, SinkError, TableSink};
use ww_si::Bytes;

const TEXT: &str = "load (A),loss (W)\n0.5,0.21\n1,0.34\n";

/// Counts the rows; what it is known by is their number.
#[derive(Default)]
struct Rows(usize);

impl TableSink for Rows {
    type Kept = usize;

    fn begin(&mut self, columns: &Columns) -> Result<(), SinkError> {
        assert_eq!(columns.len(), 2);
        Ok(())
    }

    fn room(&mut self) -> Result<Option<Bytes<u64>>, SinkError> {
        Ok(None)
    }

    fn append(&mut self, cells: Vec<Values>) -> Result<(), SinkError> {
        self.0 += cells.first().map_or(0, Values::len);
        Ok(())
    }

    fn whole(&mut self, _report: &Report) -> Result<(), SinkError> {
        Ok(())
    }

    fn list(_tables: &mut [Self]) -> Result<(), SinkError> {
        Ok(())
    }

    fn kept(self) -> usize {
        self.0
    }
}

#[test]
fn a_text_is_previewed_and_taken_in_by_the_program() {
    let importer = Importer::new(PathBuf::from(PROGRAM));
    let preview = importer.preview(TEXT.as_bytes(), true, None).expect("a table");
    assert_eq!(preview.rows.len(), 2);
    let len = Bytes::new(TEXT.len() as u64);
    let import = importer.start(Cursor::new(TEXT), len, preview.choices, Rows::default()).expect("it starts");
    let imported = import.run(|_| ControlFlow::Continue(())).expect("a table");
    assert_eq!(imported.kept, 2);
    assert_eq!(imported.report.rows.get(), 2);
}

/// The rows of a guess take far more memory than their text, and the program may take no more than its limit.
#[test]
fn a_preview_of_very_short_lines_fits_into_the_memory_of_the_program() {
    let text = "1\n".repeat(1 << 19);
    let preview = Importer::new(PathBuf::from(PROGRAM)).preview(text.as_bytes(), true, None).expect("a table");
    assert_eq!(preview.choices.columns.len(), 1);
    assert_eq!(preview.rows[0].cells[0].text.as_str(), "1");
}

/// Without the number of the app's process it cannot give up its files and network, so it reads nothing. Where the
/// test itself was started with a file left open, as on GitHub's runners, the program refuses that first.
#[test]
fn a_program_that_is_not_confined_reads_nothing() {
    let ran = Command::new(PROGRAM)
        .arg(sw_data::import::IMPORT_ARG)
        .stdin(Stdio::null())
        .output()
        .expect("the program starts");
    assert!(!ran.status.success());
    assert!(ran.stdout.is_empty(), "it answers");
    let told = String::from_utf8_lossy(&ran.stderr);
    let refused = ["the app starts this program", "the process has files of the app"];
    assert!(refused.iter().any(|why| told.contains(why)), "{told}");
}

#[test]
fn a_program_that_is_not_there_does_not_start() {
    let missing = PathBuf::from(PROGRAM).with_file_name("no_such_worker");
    let error = Importer::new(missing).preview(TEXT.as_bytes(), true, None).expect_err("nothing runs");
    assert!(matches!(error, ImportError::Start(_)), "{error:?}");
}

#[cfg(target_os = "linux")]
pub(crate) mod killed {
    use super::*;
    use std::io::{self, Read};
    use std::path::Path;

    /// `1,2` in every line, without an end.
    struct Endless(usize);

    impl Read for Endless {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            for (byte, next) in into.iter_mut().zip(b"1,2\n".iter().cycle().skip(self.0 % 4)) {
                *byte = *next;
            }
            self.0 += into.len();
            Ok(into.len())
        }
    }

    /// The number of the process that was started as `program`.
    fn process_of(program: &Path) -> Option<u32> {
        let entries = std::fs::read_dir("/proc").expect("Linux tells the processes");
        let pids = entries.flatten().filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok());
        let is_it = |pid: &u32| {
            let line = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
            line.split(|byte| *byte == 0).next() == Some(program.as_os_str().as_encoded_bytes())
        };
        pids.into_iter().find(is_it)
    }

    /// A second name of a program, which finds its process among those of other tests. Dropped, the name goes.
    pub(crate) struct Named(pub(crate) PathBuf);

    impl Named {
        /// `program` with `name` in its second name; no other test of this process has it.
        pub(crate) fn new(program: &Path, name: &str) -> Self {
            let named = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}_{}", std::process::id()));
            std::os::unix::fs::symlink(program, &named).expect("a second name of the program");
            Self(named)
        }

        /// Whether a process of it runs.
        pub(crate) fn runs(&self) -> bool {
            process_of(&self.0).is_some()
        }

        /// What its process has open: each number, and what the system calls it.
        pub(crate) fn open(&self) -> Vec<(u32, String)> {
            let pid = process_of(&self.0).expect("the process runs");
            let entries = std::fs::read_dir(format!("/proc/{pid}/fd")).expect("the process is of this user");
            let mut open: Vec<_> = entries
                .map(|entry| {
                    let entry = entry.expect("an open file");
                    let number = entry.file_name().to_str().and_then(|name| name.parse().ok()).expect("a number");
                    (number, std::fs::read_link(entry.path()).expect("it stays open").to_string_lossy().into_owned())
                })
                .collect();
            open.sort_unstable();
            open
        }

        /// Sees that its process is confined, where the system can do that, and kills it.
        pub(crate) fn kill(&self) {
            let pid = process_of(&self.0).expect("the process runs");
            if sw_process::stays_open().is_empty() {
                let status = std::fs::read_to_string(format!("/proc/{pid}/status")).expect("its status");
                assert!(status.lines().any(|line| line == "Seccomp:\t2"), "it is not confined: {status}");
            }
            let killed = Command::new("kill").args(["-9", &pid.to_string()]).status().expect("kill runs");
            assert!(killed.success());
        }
    }

    impl Drop for Named {
        fn drop(&mut self) {
            std::fs::remove_file(&self.0).ok();
        }
    }

    #[test]
    fn a_confined_process_killed_in_the_middle_leaves_no_table() {
        let program = Named::new(Path::new(PROGRAM), "import");
        let preview = Importer::new(PathBuf::from(PROGRAM)).preview(b"a,b\n1,2\n1,2\n", true, None);
        let choices = preview.expect("a table").choices;
        let import = Importer::new(program.0.clone())
            .start(Endless(0), Bytes::new(1 << 40), choices, Rows::default())
            .expect("it starts");
        let mut is_killed = false;
        let ended = import.run(|progress| {
            if progress.rows.get() > 0 && !is_killed {
                program.kill();
                is_killed = true;
            }
            ControlFlow::Continue(())
        });
        let error = ended.expect_err("its reader is gone");
        assert!(is_killed, "it ended before: {error}");
        assert!(matches!(error, ImportError::Gone { .. }), "{error:?}");
    }
}

//! Files read by the app's own readers in the worker's program, as the app runs it, and by readers that misbehave in a
//! program confined as it is (DATA-15).

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

#[path = "../../../../domain/sw_readers/tests/it/labspec/made.rs"]
mod made;

use crate::{PROGRAM, misbehaving};
#[cfg(target_os = "linux")]
use core::cell::{Cell, RefCell};
use core::ops::ControlFlow;
use eventfull_dataset::{Columns, Values};
use eventfull_reader_api::{FileHeadOwned, FileInfoOwned, ReaderModuleDyn, Sure};
use eventfull_reader_module::module_api::GroupValueOwned;
use made::{Made, settings};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use sw_data::import::{FileBytes, ImportError, Importer, ModuleError, ModuleFault, ReadAs, ReaderId, Report, SinkError, TableSink};
use sw_modules::{InUse, Listed, ReaderModule};
use ww_si::{Bytes, Index, Millis};

/// A file in memory; `at_first` runs before its first bytes are given.
struct Memory<F> {
    name: &'static str,
    bytes: Vec<u8>,
    at_first: Option<F>,
}

fn memory(name: &'static str, bytes: Vec<u8>) -> Memory<fn()> {
    Memory { name, bytes, at_first: None }
}

impl<F: FnOnce()> FileBytes for Memory<F> {
    fn name(&self) -> &str {
        self.name
    }

    fn size(&self) -> Bytes<u64> {
        Bytes::new(self.bytes.len() as u64)
    }

    fn mark(&self) -> String {
        String::new()
    }

    fn bytes(&mut self, at: Bytes<u64>, len: Bytes<u32>) -> io::Result<Vec<u8>> {
        if let Some(first) = self.at_first.take() {
            first();
        }
        let from = usize::try_from(at.get()).expect("a small file");
        Ok(self.bytes[from..from + len.get() as usize].to_vec())
    }

    fn unchanged(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Keeps the cells of a table, and is known by them.
#[derive(Default)]
struct Cells(Vec<Values>);

impl TableSink for Cells {
    type Kept = Vec<Values>;

    fn begin(&mut self, columns: &Columns) -> Result<(), SinkError> {
        self.0 = columns.iter().map(|column| Values::of(&column.kind)).collect();
        Ok(())
    }

    fn room(&mut self) -> Result<Option<Bytes<u64>>, SinkError> {
        Ok(None)
    }

    fn append(&mut self, cells: Vec<Values>) -> Result<(), SinkError> {
        for (all, more) in self.0.iter_mut().zip(&cells) {
            assert!(all.extend_from(more, 0..more.len()), "a block of the column's kind");
        }
        Ok(())
    }

    fn whole(&mut self, _report: &Report) -> Result<(), SinkError> {
        Ok(())
    }

    fn list(_tables: &mut [Self]) -> Result<(), SinkError> {
        Ok(())
    }

    fn kept(self) -> Vec<Values> {
        self.0
    }
}

fn own() -> Vec<ReaderModule> {
    InUse::own().readers
}

fn with(module: &str, reader: &str, settings: Vec<GroupValueOwned>) -> ReadAs {
    ReadAs {
        reader: ReaderId { module: module.to_owned(), reader: reader.to_owned() },
        settings,
    }
}

fn labspec() -> ReadAs {
    with(sw_readers::MODULE, "labspec-ngs", settings(Some(false)))
}

/// The cells of the first part of `file`, a good one, read by the program at `program`.
fn taken<F: FnOnce()>(program: &Path, file: &mut Memory<F>, read_as: &ReadAs) -> Result<Vec<Values>, ImportError> {
    let looked = Importer::new(PathBuf::from(PROGRAM)).look(&own(), &mut memory(file.name, file.bytes.clone()), read_as);
    let seen = looked.expect("a good file").seen(read_as.clone());
    let sink = |_: &_| Ok(Cells::default());
    let importer = Importer::new(program.to_path_buf());
    let mut tables = importer.read(&own(), file, &seen, &[Index::new(0)], sink, &|_| ControlFlow::Continue(()))?;
    Ok(tables.remove(0).kept)
}

fn fault_of(error: ImportError) -> ModuleFault {
    match error {
        ImportError::Module(ModuleError { fault, .. }) => fault,
        other => panic!("no fault of a module: {other:?}"),
    }
}

#[test]
fn a_spectrum_is_offered_looked_at_and_taken_in_by_the_program() {
    let importer = Importer::new(PathBuf::from(PROGRAM));
    let bytes = Made::full().bytes();
    let head = FileHeadOwned {
        file: FileInfoOwned { name: "a.ngs".to_owned(), size: bytes.len() as u64 },
        head: bytes.clone(),
    };
    let offered = importer.offers(&own(), &head, &|| ControlFlow::Continue(())).expect("a head");
    assert_eq!(offered.best, Some(Index::new(0)));
    assert_eq!(offered.readers[0].id, labspec().reader);
    assert_eq!(offered.readers[0].sure, Sure::Sure);
    assert!(offered.readers[1..].iter().all(|offer| offer.sure == Sure::No), "another takes it too");

    let mut file = memory("a.ngs", bytes);
    let looked = importer.look(&own(), &mut file, &labspec()).expect("a good file");
    assert_eq!(looked.found.parts.len(), 1);
    assert_eq!(looked.found.parts[0].name, "demo");
    assert!(looked.first[0].is_some(), "its first rows are not there");

    let cells = taken(Path::new(PROGRAM), &mut file, &labspec()).expect("a good file");
    let values = cells[1].numbers().expect("numbers");
    // the third is no number
    assert_eq!([values[0], values[1], values[3], values[4]], [1.0, 2.5, 3.0, -0.5]);
    assert!(values[2].is_nan());
}

#[test]
fn a_text_is_taken_in_by_its_reader_in_the_program() {
    let module = &own()[0];
    let info = module.offers.iter().find(|info| info.id == "csv").expect("the app reads text");
    let groups = module.groups.iter().filter(|group| info.settings.contains(&group.id));
    // as a window sends them before the person changed any
    let settings = groups.map(|group| GroupValueOwned { group: group.id.clone(), value: group.initial.clone() });
    let read_as = with(&module.id, "csv", settings.collect());
    let mut file = memory("a.csv", b"load (A),loss (W)\n0.5,0.21\n1,0.34\n".to_vec());
    let cells = taken(Path::new(PROGRAM), &mut file, &read_as).expect("a table");
    let numbers: Vec<_> = cells.iter().map(|cells| cells.numbers().expect("numbers")).collect();
    assert_eq!(numbers, [[0.5, 1.0], [0.21, 0.34]]);
}

#[test]
fn a_damaged_spectrum_is_told_in_the_words_of_the_reader() {
    let mut bytes = Made::full().bytes();
    bytes.truncate(bytes.len() / 2);
    let looked = Importer::new(PathBuf::from(PROGRAM)).look(&own(), &mut memory("a.ngs", bytes), &labspec());
    let error = looked.expect_err("half a file");
    assert!(matches!(fault_of(error), ModuleFault::Refuses(_)));
}

/// The example `sw_bad_reader`, which cargo builds with the tests.
fn bad_reader() -> PathBuf {
    let examples = Path::new(PROGRAM).with_file_name("examples");
    examples.join(format!("sw_bad_reader{}", std::env::consts::EXE_SUFFIX))
}

/// The readers of [bad_reader].
fn bad() -> ReaderModule {
    let like = misbehaving::readers();
    let shape = like.shape().expect("it describes itself");
    Listed::own(shape, like.readers().readers, || -> Box<dyn ReaderModuleDyn> { Box::new(misbehaving::readers()) })
}

/// What becomes of a look with the faulty reader `reader` in the program at `program`.
fn fault_in(program: &Path, reader: &str, patience: Option<Millis<u32>>) -> ModuleFault {
    let module = bad();
    let read_as = with(&module.id, reader, Vec::new());
    let importer = Importer::new(program.to_path_buf());
    let importer = match patience {
        Some(patience) => importer.patience(patience),
        None => importer,
    };
    let looked = importer.look(&[module], &mut memory("a.bin", vec![0; 4_096]), &read_as);
    let error = looked.expect_err("it reads nothing");
    assert!(error.to_string().contains("Faulty readers"), "it does not name the module: {error}");
    fault_of(error)
}

#[test]
fn a_program_whose_readers_misbehave_ends_with_the_look() {
    let program = bad_reader();
    // it never answers, so no patience is long enough; a short one ends the test soon
    let hangs = fault_in(&program, "hangs", Some(Millis::new(200)));
    assert!(matches!(hangs, ModuleFault::Hangs { .. }), "{hangs:?}");
    let panics = fault_in(&program, "panics", None);
    assert!(matches!(panics, ModuleFault::Died(_)), "{panics:?}");
    for reader in ["waits", "idle", "greedy"] {
        let fault = fault_in(&program, reader, None);
        assert!(matches!(fault, ModuleFault::Refuses(_)), "{reader}: {fault:?}");
    }
}

#[test]
fn a_reader_reaches_no_file_and_no_network() {
    let ModuleFault::Refuses(told) = fault_in(&bad_reader(), "peeks", None) else {
        panic!("it says what it reached");
    };
    let told = told.to_string();
    assert!(told.contains("file ") && told.contains("tcp ") && told.contains("udp "), "it did not look: {told}");
    // where a system leaves something open, the app says so to the person
    if sw_process::stays_open().is_empty() {
        assert!(!told.contains("opened"), "{told}");
    }
}

/// As for a text: without the number of the app's process it cannot give up its files and network.
#[test]
fn a_program_that_is_not_confined_serves_no_readers() {
    let mut command = Command::new(PROGRAM);
    let ran = command.arg(sw_data::import::READERS_ARG).stdin(Stdio::null()).output().expect("the program starts");
    assert!(!ran.status.success());
    assert!(ran.stdout.is_empty(), "it answers");
    let told = String::from_utf8_lossy(&ran.stderr);
    let refused = ["the app starts this program", "the process has files of the app"];
    assert!(refused.iter().any(|why| told.contains(why)), "{told}");
}

#[cfg(target_os = "linux")]
mod killed {
    use super::*;
    use crate::import::killed::Named;
    use sw_data::import::Progress;

    /// A look at a file with the reader that is stuck once it got a byte; `then` decides when it is.
    fn look_stuck(program: &Named, then: &dyn Fn() -> ControlFlow<()>) -> ImportError {
        let module = bad();
        let read_as = with(&module.id, "stuck", Vec::new());
        let go = |progress: Progress| {
            if progress.read.get() > 0 {
                then()
            } else {
                ControlFlow::Continue(())
            }
        };
        let looked = Importer::new(program.0.clone()).look_until(&[module], &mut memory("a.bin", vec![0; 64]), &read_as, &go);
        looked.expect_err("it never answers")
    }

    #[test]
    fn a_reader_killed_in_the_middle_of_a_call_is_told_as_the_system_says_it() {
        let program = Named::new(&bad_reader(), "readers_call");
        let is_killed = Cell::new(false);
        let error = look_stuck(&program, &|| {
            if !is_killed.replace(true) {
                program.kill();
            }
            ControlFlow::Continue(())
        });
        let told = error.to_string();
        assert!(matches!(fault_of(error), ModuleFault::Died(_)), "{told}");
        assert!(told.contains("was ended from outside"), "{told}");
        assert!(!program.runs(), "it still runs");
    }

    #[test]
    fn a_look_that_is_stopped_in_a_call_leaves_no_process() {
        let program = Named::new(&bad_reader(), "readers_stopped");
        let error = look_stuck(&program, &|| {
            assert!(program.runs(), "it ended by itself");
            ControlFlow::Break(())
        });
        assert!(matches!(error, ImportError::Cancelled), "{error:?}");
        assert!(!program.runs(), "it still runs");
    }

    #[test]
    fn a_program_that_serves_has_nothing_open_but_its_three_pipes() {
        let program = Named::new(Path::new(PROGRAM), "readers_open");
        let open = RefCell::new(Vec::new());
        let mut file = Memory {
            name: "a.ngs",
            bytes: Made::full().bytes(),
            // it waits for these bytes, so its link is up
            at_first: Some(|| *open.borrow_mut() = program.open()),
        };
        taken(&program.0, &mut file, &labspec()).expect("a good file");
        let open = open.into_inner();
        let numbers: Vec<_> = open.iter().map(|(number, _)| *number).collect();
        assert_eq!(numbers, [0, 1, 2], "{open:?}");
        assert!(open.iter().all(|(_, what)| what.starts_with("pipe:")), "{open:?}");
    }

    #[test]
    fn a_confined_reader_killed_in_the_middle_ends_its_import() {
        let program = Named::new(Path::new(PROGRAM), "readers");
        let mut file = Memory {
            name: "a.ngs",
            bytes: Made::full().bytes(),
            // it waits for these bytes, so it runs
            at_first: Some(|| program.kill()),
        };
        let error = taken(&program.0, &mut file, &labspec()).expect_err("its reader is gone");
        assert!(matches!(fault_of(error), ModuleFault::Died(_)));
        assert!(!program.runs(), "it still runs");
    }

    #[test]
    fn no_process_stays_after_an_import_or_a_reader_that_hangs() {
        let program = Named::new(Path::new(PROGRAM), "readers_whole");
        taken(&program.0, &mut memory("a.ngs", Made::full().bytes()), &labspec()).expect("a good file");
        assert!(!program.runs(), "it still runs");
        let program = Named::new(&bad_reader(), "readers_hang");
        let hangs = fault_in(&program.0, "hangs", Some(Millis::new(200)));
        assert!(matches!(hangs, ModuleFault::Hangs { .. }), "{hangs:?}");
        assert!(!program.runs(), "it still runs");
    }
}

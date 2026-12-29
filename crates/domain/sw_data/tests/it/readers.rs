//! Files read by modules of readers, honest and hostile (DATA-15).
//!
//! The app's own run on a thread over real pipes, or in place; a program of the person's is a module started here. The
//! worker's program itself is tested in `sw_worker`.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

use crate::served::serve_module;
use core::cell::Cell;
use core::future::pending;
use core::ops::ControlFlow;
use eventfull_dataset::{Columns, Conditions, HeldTable, TableSource, Values};
use eventfull_feed_api::NoFeed;
use eventfull_reader_api::{
    ASK_BYTES_MAX, AxisOwned, AxisPlacesOwned, FileHeadOwned, FileInfoOwned, PartOwned, PartShapeOwned, QuantityOwned, ReaderInfoOwned,
    ReaderModule as Contract, ReaderModuleDyn, RecognisedOwned, RequestOwned as ReadRequest, RestOwned, SignatureOwned, StepOwned, Sure,
    WantedOwned,
};
use eventfull_reader_module::{Desk, Module, Reader, Work, only, value};
use eventfull_table_api::{
    CellsOwned, ColumnOwned, ConditionOwned, ConditionValueOwned, JobErrorOwned, JobId, KindOwned, Role, Stored, ValuesOwned,
};
use eventfull_table_trial::{CountsSettings, Lie, LyingReaders, counts_file, faulty_readers};
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use sw_data::import::{
    FIRST_ROWS_MAX, FileBytes, FileChange, ImportError, Imported, Importer, ModuleError, ModuleFault, Progress, ReadAs, ReaderId, Report,
    Seen, SinkError, TableSink,
};
use sw_modules::{Listed, ReaderModule};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use wire_weaver::shrink_wrap::tail_bytes::TailBytes;
use wire_weaver::shrink_wrap::{SerializeShrinkWrap, UVlq32};
use ww_client_server::{Event, EventKind};
use ww_si::units::Item;
use ww_si::{Bytes, Index, Millis, Ppm};

/// Short, so a test of a silent module is over soon. No honest module meets it.
const SHORT: Millis<u32> = Millis::new(40);
const TRIAL: &str = "tech.vhrd.trial-readers";
const FAULTY: &str = "tech.vhrd.faulty-readers";

type Boxed = Box<dyn ReaderModuleDyn>;

fn honest() -> Boxed {
    Box::new(eventfull_table_trial::readers())
}

/// The module `make` makes, which says of itself what `like` says, as one of the app's own.
fn own(like: &Module, make: fn() -> Boxed) -> ReaderModule {
    Listed::own(like.shape().expect("it describes itself"), like.readers().readers, make)
}

/// The same as a program of the person's.
fn program(like: &Module, make: impl Fn() -> Boxed + Send + Sync + 'static) -> ReaderModule {
    Listed::program(like.shape().expect("it describes itself"), like.readers().readers, move || Ok(make()))
}

/// The worker's side on a thread, with this module instead of the app's.
fn worker(make: fn() -> Boxed) -> Importer {
    Importer::played_by(move |hears, says| serve_module(Arc::from(make()), hears, says))
}

/// Each way a module of readers runs.
fn ways(like: &Module, make: fn() -> Boxed) -> [(&'static str, Importer, ReaderModule); 3] {
    [
        ("in the worker", worker(make), own(like, make)),
        ("in place", Importer::in_place(), own(like, make)),
        ("as a program", Importer::in_place(), program(like, make)),
    ]
}

/// A file in memory, which notes what it was asked for.
struct Memory {
    bytes: Vec<u8>,
    asked: Vec<(u64, u32)>,
    /// How many reads go well.
    reads: usize,
    then: Then,
    is_same: bool,
    mark: &'static str,
    name: &'static str,
}

/// What a read gives after the good ones.
#[derive(Clone, Copy, PartialEq)]
enum Then {
    Changed,
    Short,
}

impl Memory {
    fn new(bytes: Vec<u8>) -> Self {
        Self {
            bytes,
            asked: Vec::new(),
            reads: usize::MAX,
            then: Then::Changed,
            is_same: true,
            mark: "saved at noon",
            name: "a.cnt",
        }
    }

    /// The first curve has more counts than fit into one block, the second a few.
    fn two_curves() -> Self {
        let long: Vec<u16> = (0..2_500).collect();
        Self::new(counts_file(&[("long", &long), ("short", &[7, 8, 9])], b""))
    }

    fn head(&self) -> FileHeadOwned {
        FileHeadOwned {
            file: FileInfoOwned { name: "a.cnt".to_owned(), size: self.bytes.len() as u64 },
            head: self.bytes.clone(),
        }
    }
}

impl FileBytes for Memory {
    fn name(&self) -> &'static str {
        self.name
    }

    fn size(&self) -> Bytes<u64> {
        Bytes::new(self.bytes.len() as u64)
    }

    fn mark(&self) -> String {
        self.mark.to_owned()
    }

    fn bytes(&mut self, at: Bytes<u64>, len: Bytes<u32>) -> io::Result<Vec<u8>> {
        self.asked.push((at.get(), len.get()));
        let from = usize::try_from(at.get()).expect("a small file");
        let mut bytes = self.bytes[from..from + len.get() as usize].to_vec();
        if self.asked.len() > self.reads {
            match self.then {
                Then::Changed => return Err(io::Error::other("the file is newer")),
                Then::Short => bytes.truncate(bytes.len() - 1),
            }
        }
        Ok(bytes)
    }

    fn unchanged(&mut self) -> io::Result<()> {
        if self.is_same {
            Ok(())
        } else {
            Err(io::Error::other("the file is newer"))
        }
    }
}

/// The tables that are listed, with their names, and what may go wrong with them.
#[derive(Clone, Default)]
struct Shelf {
    listed: Arc<Mutex<Vec<String>>>,
    /// The bytes there is room for, of each table.
    room: Option<u64>,
    /// The table that fails, and when.
    fails: Option<(&'static str, When)>,
}

/// When a table fails.
#[derive(Debug, Clone, Copy, PartialEq)]
enum When {
    Rest,
    Whole,
    Listed,
}

struct Keeps {
    shelf: Shelf,
    name: String,
    columns: Columns,
    cells: Vec<Values>,
    /// It, once it is whole.
    table: Option<HeldTable>,
}

impl Keeps {
    fn may(&self, when: When) -> Result<(), SinkError> {
        assert!(self.shelf.listed().is_empty(), "a table is listed before all have their end");
        if self.shelf.fails == Some((self.name.as_str(), when)) {
            return Err(SinkError::Failed("the disk is gone".into()));
        }
        Ok(())
    }
}

impl Shelf {
    fn sink(&self, name: &str) -> Keeps {
        Keeps {
            shelf: self.clone(),
            name: name.to_owned(),
            columns: Columns::default(),
            cells: Vec::new(),
            table: None,
        }
    }

    fn listed(&self) -> Vec<String> {
        self.listed.lock().unwrap().clone()
    }
}

impl TableSink for Keeps {
    type Kept = HeldTable;

    fn begin(&mut self, columns: &Columns) -> Result<(), SinkError> {
        self.columns = columns.clone();
        self.cells = columns.iter().map(|column| Values::of(&column.kind)).collect();
        Ok(())
    }

    fn room(&mut self) -> Result<Option<Bytes<u64>>, SinkError> {
        let written = 8 * self.cells.iter().map(Values::len).sum::<usize>() as u64;
        Ok(self.shelf.room.map(|room| Bytes::new(room.saturating_sub(written))))
    }

    fn append(&mut self, cells: Vec<Values>) -> Result<(), SinkError> {
        for (all, more) in self.cells.iter_mut().zip(&cells) {
            assert!(all.extend_from(more, 0..more.len()), "a block of the column's kind");
        }
        Ok(())
    }

    fn rest(&mut self, _rest: &RestOwned) -> Result<(), SinkError> {
        self.may(When::Rest)
    }

    fn whole(&mut self, _report: &Report) -> Result<(), SinkError> {
        self.may(When::Whole)?;
        let cells = std::mem::take(&mut self.cells);
        self.table = Some(HeldTable::new(self.columns.clone(), Conditions::default(), cells)?);
        Ok(())
    }

    fn list(tables: &mut [Self]) -> Result<(), SinkError> {
        tables.iter().try_for_each(|table| table.may(When::Listed))?;
        for table in tables {
            table.shelf.listed.lock().unwrap().push(table.name.clone());
        }
        Ok(())
    }

    fn kept(self) -> HeldTable {
        self.table.expect("it is whole")
    }
}

fn numbers(table: &HeldTable) -> Vec<f64> {
    let place = table.columns().places()[0];
    table.cells(place).expect("a column").numbers().expect("numbers").to_vec()
}

fn counts() -> ReadAs {
    ReadAs {
        reader: ReaderId { module: TRIAL.to_owned(), reader: "counts".to_owned() },
        settings: vec![value(&CountsSettings::default()).expect("settings as bytes")],
    }
}

fn faulty(reader: &str) -> ReadAs {
    ReadAs {
        reader: ReaderId { module: FAULTY.to_owned(), reader: reader.to_owned() },
        settings: Vec::new(),
    }
}

fn parts(places: &[u32]) -> Vec<Index<Item, u32>> {
    places.iter().copied().map(Index::new).collect()
}

fn go_on(_: Progress) -> ControlFlow<()> {
    ControlFlow::Continue(())
}

/// Never stops the question whose a file is.
fn unhurried() -> ControlFlow<()> {
    ControlFlow::Continue(())
}

/// What an honest look sees of a file of these bytes.
fn seen(bytes: &[u8]) -> Seen {
    let module = program(&eventfull_table_trial::readers(), honest);
    let looked = Importer::in_place().look(&[module], &mut Memory::new(bytes.to_vec()), &counts());
    looked.expect("a good file").seen(counts())
}

/// Takes `places` of `file` in with the reader of counts, as an honest look saw it.
fn take(
    (importer, module): (&Importer, &ReaderModule),
    file: &mut Memory,
    places: &[u32],
    shelf: &Shelf,
    go: &dyn Fn(Progress) -> ControlFlow<()>,
) -> Result<Vec<Imported<HeldTable>>, ImportError> {
    let sink = |part: &PartOwned| Ok(shelf.sink(&part.name));
    let seen = seen(&file.bytes);
    importer.read(core::slice::from_ref(module), file, &seen, &parts(places), sink, go)
}

/// What is wrong with the module, once the sentence for the person names it as `label`.
fn fault_of(error: ImportError, label: &str) -> ModuleFault {
    let told = error.to_string();
    let ImportError::Module(ModuleError { module, fault }) = error else {
        panic!("no fault of a module: {told}")
    };
    assert_eq!(module, label);
    assert!(told.contains(label), "it does not name the module: {told}");
    fault
}

#[test]
fn a_file_is_offered_looked_at_and_taken_in_whichever_way_its_reader_runs() {
    for (way, importer, module) in ways(&eventfull_table_trial::readers(), honest) {
        let mut file = Memory::two_curves();
        let in_use = [module];
        let offered = importer.offers(&in_use, &file.head(), &unhurried).expect("a head");
        assert_eq!(offered.best, Some(Index::new(0)), "{way}");
        assert_eq!(offered.readers[0].id, counts().reader, "{way}");
        assert_eq!(offered.readers[0].sure, Sure::Sure, "{way}");
        assert_eq!(offered.readers[0].groups.len(), 1, "{way}");
        assert_eq!(offered.readers[0].reason, "The file starts with CNTS.", "{way}");

        let looked = importer.look(&in_use, &mut file, &counts()).expect("a good file");
        let names: Vec<_> = looked.found.parts.iter().map(|part| part.name.as_str()).collect();
        assert_eq!(names, ["long", "short"], "{way}");
        let first: Vec<_> = looked.first.iter().map(|table| numbers(table.as_ref().expect("a table"))).collect();
        let long: Vec<_> = (0..FIRST_ROWS_MAX.get()).map(f64::from).collect();
        assert_eq!(first, [long, vec![7.0, 8.0, 9.0]], "{way}");

        let shelf = Shelf::default();
        // the order is that of the person, not of the file
        let taken = take((&importer, &in_use[0]), &mut file, &[1, 0], &shelf, &go_on).expect("a good file");
        assert_eq!(numbers(&taken[0].kept), [7.0, 8.0, 9.0], "{way}");
        assert_eq!(taken[0].report.rows.get(), 3, "{way}");
        assert_eq!(numbers(&taken[1].kept), (0..2_500).map(f64::from).collect::<Vec<_>>(), "{way}");
        assert_eq!(taken[1].report.missing.get(), 0, "{way}");
        assert_eq!(shelf.listed(), ["short", "long"], "{way}");
        let size = file.bytes.len() as u64;
        let is_in = |(at, len): &(u64, u32)| at + u64::from(*len) <= size && *len <= ASK_BYTES_MAX;
        assert!(file.asked.iter().all(is_in), "{way}: {:?}", file.asked);
    }
}

#[test]
fn one_part_is_taken_in_alone_and_the_progress_rises_to_its_rows() {
    let module = program(&eventfull_table_trial::readers(), honest);
    let mut file = Memory::two_curves();
    let size = file.size();
    let last = Cell::new(Progress { read: Bytes::new(0), of: size, rows: ww_si::Count::new(0) });
    let go = |progress: Progress| {
        assert_eq!(progress.of, size);
        assert!(progress.read <= size, "more than the file is read");
        assert!(progress.rows >= last.get().rows, "the rows fall");
        last.set(progress);
        ControlFlow::Continue(())
    };
    let taken = take((&Importer::in_place(), &module), &mut file, &[0], &Shelf::default(), &go).expect("a good file");
    assert_eq!(taken.len(), 1);
    assert_eq!(last.get().rows.get(), 2_500);
}

/// A pasted text has no name, and a reader takes no empty one.
#[test]
fn what_has_no_name_is_read_as_a_file_is() {
    let module = program(&eventfull_table_trial::readers(), honest);
    let mut pasted = Memory { name: "", ..Memory::two_curves() };
    let looked = Importer::in_place().look(&[module], &mut pasted, &counts());
    looked.expect("it is read");
}

#[test]
fn a_look_tells_how_much_of_the_file_it_read() {
    let module = program(&eventfull_table_trial::readers(), honest);
    let mut file = Memory::two_curves();
    let (size, last) = (file.size(), Cell::new(Bytes::new(0)));
    let go = |progress: Progress| {
        assert_eq!((progress.of, progress.rows.get()), (size, 0));
        assert!(last.get() <= progress.read && progress.read <= size, "{progress:?} after {:?}", last.get());
        last.set(progress.read);
        ControlFlow::Continue(())
    };
    let looked = Importer::in_place().look_until(&[module], &mut file, &counts(), &go).expect("a good file");
    assert_eq!(looked.found.parts.len(), 2);
    assert!(last.get().get() > 0, "it was not told");
}

#[test]
fn a_look_leaves_a_long_table_after_its_first_rows() {
    let long: Vec<u16> = (0..60_000).collect();
    let mut file = Memory::new(counts_file(&[("a", &long), ("b", &long)], b""));
    let module = program(&eventfull_table_trial::readers(), honest);
    let looked = Importer::in_place().look(&[module], &mut file, &counts()).expect("a good file");
    let rows: Vec<_> = looked.first.iter().map(|table| table.as_ref().expect("a table").row_count().get()).collect();
    assert_eq!(rows, [20, 20]);
    let asked: u64 = file.asked.iter().map(|(_, len)| u64::from(*len)).sum();
    assert!(asked < file.bytes.len() as u64 / 2, "{asked} bytes for a look");
}

#[test]
fn a_reader_that_lies_ends_its_import_alone_and_lists_nothing() {
    let lying: [(Lie, fn() -> Boxed); 4] = [
        (Lie::OtherTable, || Box::new(LyingReaders::new(Lie::OtherTable))),
        (Lie::DoneEarly, || Box::new(LyingReaders::new(Lie::DoneEarly))),
        (Lie::NeverDone, || Box::new(LyingReaders::new(Lie::NeverDone))),
        (Lie::NotThere, || Box::new(LyingReaders::new(Lie::NotThere))),
    ];
    for (lie, make) in lying {
        for (way, importer, module) in ways(&eventfull_table_trial::readers(), make) {
            let shelf = Shelf::default();
            let mut file = Memory::two_curves();
            let error = take((&importer, &module), &mut file, &[0, 1], &shelf, &go_on).expect_err("it lies");
            let fault = fault_of(error, "Trial readers");
            assert!(matches!(fault, ModuleFault::Broke(_)), "{lie:?} {way}: {fault:?}");
            assert!(shelf.listed().is_empty(), "{lie:?} {way}");
            let error = importer.look(&[module], &mut file, &counts()).expect_err("it lies");
            let fault = fault_of(error, "Trial readers");
            assert!(matches!(fault, ModuleFault::Broke(_)), "{lie:?} {way}: {fault:?}");
        }
    }
}

#[test]
fn a_faulty_reader_in_the_worker_is_named_whatever_it_does() {
    let module = own(&faulty_readers(), || Box::new(faulty_readers()));
    let importer = worker(|| Box::new(faulty_readers()));
    let look = |importer: &Importer, reader: &str| {
        let mut file = Memory::two_curves();
        let error = importer.look(std::slice::from_ref(&module), &mut file, &faulty(reader)).expect_err("no reader");
        fault_of(error, "Faulty readers")
    };
    let hangs = look(&importer.clone().patience(SHORT), "hangs");
    assert!(matches!(hangs, ModuleFault::Hangs { after } if after == SHORT), "{hangs:?}");
    let panics = look(&importer, "panics");
    assert!(matches!(panics, ModuleFault::Died(_)), "{panics:?}");
    for reader in ["waits", "idle", "greedy"] {
        // the author's kit sees these before the app does
        let fault = look(&importer, reader);
        assert!(matches!(fault, ModuleFault::Refuses(_)), "{reader}: {fault:?}");
    }
}

/// A call of the contract.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Call {
    Recognise,
    Begin,
    Take,
    Give,
    Read,
}

/// The honest readers, but one call never answers.
struct Stalls {
    honest: Module,
    at: Call,
    is_there: Arc<AtomicBool>,
    /// The modules that run.
    alive: Arc<AtomicUsize>,
}

impl Stalls {
    async fn stall(&self, call: Call) {
        if self.at == call {
            self.is_there.store(true, Ordering::Relaxed);
            pending::<()>().await;
        }
    }
}

impl Drop for Stalls {
    fn drop(&mut self) {
        self.alive.fetch_sub(1, Ordering::Relaxed);
    }
}

type Called<T> = Result<T, CallError<JobErrorOwned>>;

impl Contract for Stalls {
    type Module<'a> = <Module as Contract>::Module<'a>;
    type Feed<'a> = NoFeed;

    fn module(&self) -> Self::Module<'_> {
        Contract::module(&self.honest)
    }

    fn feed(&self) -> NoFeed {
        NoFeed::default()
    }

    async fn recognise(&self, cx: &CallContext, head: FileHeadOwned) -> Called<RecognisedOwned> {
        self.stall(Call::Recognise).await;
        Contract::recognise(&self.honest, cx, head).await
    }

    async fn begin(&self, cx: &CallContext, request: ReadRequest) -> Called<JobId> {
        self.stall(Call::Begin).await;
        Contract::begin(&self.honest, cx, request).await
    }

    async fn take(&self, cx: &CallContext, job: JobId) -> Called<StepOwned> {
        self.stall(Call::Take).await;
        Contract::take(&self.honest, cx, job).await
    }

    async fn give(&self, cx: &CallContext, job: JobId, bytes: Vec<u8>) -> Called<StepOwned> {
        self.stall(Call::Give).await;
        Contract::give(&self.honest, cx, job, bytes).await
    }

    async fn read(&self, cx: &CallContext, job: JobId, wanted: WantedOwned) -> Called<StepOwned> {
        self.stall(Call::Read).await;
        Contract::read(&self.honest, cx, job, wanted).await
    }

    async fn cancel(&self, cx: &CallContext, job: JobId) -> Result<(), Error> {
        Contract::cancel(&self.honest, cx, job).await
    }
}

/// A program that never answers one call.
struct Stalling {
    module: ReaderModule,
    /// Whether one was called so.
    is_there: Arc<AtomicBool>,
    /// How many run, and how many were started.
    alive: Arc<AtomicUsize>,
    started: Arc<AtomicUsize>,
}

fn stalling(at: Call) -> Stalling {
    let (is_there, alive, started) = (Arc::<AtomicBool>::default(), Arc::<AtomicUsize>::default(), Arc::<AtomicUsize>::default());
    let (stalled, count, starts) = (Arc::clone(&is_there), Arc::clone(&alive), Arc::clone(&started));
    let module = program(&eventfull_table_trial::readers(), move || {
        count.fetch_add(1, Ordering::Relaxed);
        starts.fetch_add(1, Ordering::Relaxed);
        Box::new(Stalls {
            honest: eventfull_table_trial::readers(),
            at,
            is_there: Arc::clone(&stalled),
            alive: Arc::clone(&count),
        })
    });
    Stalling { module, is_there, alive, started }
}

#[test]
fn silent_programs_have_one_time_together_to_say_whether_a_file_is_theirs() {
    let silent = stalling(Call::Recognise);
    // more than are asked at once: each by itself could be silent for half a minute
    let in_use: Vec<_> = (0..9).map(|_| silent.module.clone()).collect();
    let (start, started) = (Instant::now(), Arc::clone(&silent.started));
    // the time stands still until as many run as are asked at once, then it is over
    let now = move || {
        if started.load(Ordering::Relaxed) < 4 {
            start
        } else {
            start + Duration::from(SHORT)
        }
    };
    let importer = Importer::in_place().offers_within(SHORT).clock(now);
    let offered = importer.offers(&in_use, &Memory::two_curves().head(), &unhurried).expect("a head");
    assert_eq!(offered.readers.len(), 9);
    assert!(offered.readers.iter().all(|offer| offer.sure == Sure::No));
    let say = |what: &str| offered.readers.iter().filter(|offer| offer.reason.contains(what)).count();
    assert_eq!((say("gave no answer"), say("was not asked")), (4, 5));
    assert_eq!(silent.started.load(Ordering::Relaxed), 4, "one was asked after the other");
    assert_eq!(silent.alive.load(Ordering::Relaxed), 0, "one still runs");
}

#[test]
fn a_look_that_gets_no_further_ends_though_no_answer_is_late() {
    for at in [Call::Begin, Call::Take, Call::Give, Call::Read] {
        let Stalling { module, alive, .. } = stalling(at);
        // each answer may take half a minute
        let importer = Importer::in_place().still_within(SHORT);
        let error = importer.look(&[module], &mut Memory::two_curves(), &counts()).expect_err("it goes on");
        let fault = fault_of(error, "Trial readers");
        assert!(matches!(fault, ModuleFault::Slow { max } if max == SHORT), "{at:?}: {fault:?}");
        assert_eq!(alive.load(Ordering::Relaxed), 0, "{at:?}: it still runs");
    }
}

/// How a slow reader gets further.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Further {
    /// It says that more is done.
    Told,
    /// It asks for bytes.
    Given,
    /// It says nothing.
    Not,
    /// It says the same again and again.
    Same,
}

/// Takes 18 s to find its table and as long to read it, by a clock of its own.
struct Slowly {
    further: Further,
    millis: Arc<AtomicU64>,
}

impl Slowly {
    async fn work(further: Further, millis: &AtomicU64, desk: &mut Desk) -> eventfull_reader_module::Result<()> {
        for n in 1..=20 {
            millis.fetch_add(900, Ordering::Relaxed);
            match further {
                Further::Told => desk.rest(Some(Ppm::new(n * 40_000))).await,
                Further::Given => drop(desk.bytes(0, 1).await?),
                Further::Not => desk.rest(None).await,
                Further::Same => desk.rest(Some(Ppm::new(40_000))).await,
            }
        }
        Ok(())
    }
}

impl Reader for Slowly {
    fn info(&self) -> ReaderInfoOwned {
        Takes { id: "slowly", ..BY_NAME }.info()
    }

    fn recognise(&self, _file: &FileHeadOwned) -> Option<(Sure, String)> {
        None
    }

    fn read(&self, _request: ReadRequest, mut desk: Desk) -> Work<eventfull_reader_module::Result<RestOwned>> {
        let (further, millis) = (self.further, Arc::clone(&self.millis));
        Box::pin(async move {
            Self::work(further, &millis, &mut desk).await?;
            let counts = ColumnOwned {
                name: "counts".to_owned(),
                unit: String::new(),
                role: Role::Measured,
                kind: KindOwned::Number { stored: Stored::U16 },
            };
            let part = PartOwned {
                name: "slow".to_owned(),
                conditions: Vec::new(),
                shape: PartShapeOwned::Table { columns: vec![counts], rows: Some(1) },
            };
            desk.choose(only(part)).await;
            Self::work(further, &millis, &mut desk).await?;
            let values = ValuesOwned::U16(vec![7]);
            desk.give(0, vec![CellsOwned { missing: Vec::new(), values }]).await;
            Ok(RestOwned::default())
        })
    }
}

#[test]
fn a_look_takes_as_long_as_it_gets_further() {
    let most = Millis::new(2_000);
    for further in [Further::Told, Further::Given, Further::Not, Further::Same] {
        let (start, millis) = (Instant::now(), Arc::<AtomicU64>::default());
        let passed = Arc::clone(&millis);
        let now = move || start + Duration::from_millis(passed.load(Ordering::Relaxed));
        let made = move || {
            let slowly = Slowly { further, millis: Arc::clone(&millis) };
            Module::new("tech.vhrd.slowly", "Slowly", "1.0.0", "MIT").reader(slowly)
        };
        let in_use = [program(&made(), move || Box::new(made()))];
        let read_as = ReadAs {
            reader: ReaderId { module: in_use[0].id.clone(), reader: "slowly".to_owned() },
            settings: Vec::new(),
        };
        let importer = Importer::in_place().still_within(most).clock(now);
        let looked = importer.look(&in_use, &mut Memory::two_curves(), &read_as);
        if matches!(further, Further::Told | Further::Given) {
            let looked = looked.unwrap_or_else(|error| panic!("{further:?}: {error}"));
            assert!(looked.first[0].is_some(), "{further:?}");
        } else {
            let fault = fault_of(looked.expect_err("it gets no further"), "Slowly");
            assert!(matches!(fault, ModuleFault::Slow { max } if max == most), "{further:?}: {fault:?}");
        }
    }
}

#[test]
fn the_question_whose_a_file_is_can_be_stopped() {
    let Stalling { module, is_there, alive, .. } = stalling(Call::Recognise);
    let go = || {
        if is_there.load(Ordering::Relaxed) {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let offered = Importer::in_place().offers(&[module], &Memory::two_curves().head(), &go);
    assert!(matches!(offered, Err(ImportError::Cancelled)), "{offered:?}");
    assert_eq!(alive.load(Ordering::Relaxed), 0, "it still runs");
}

#[test]
fn a_program_that_does_not_answer_is_stopped_or_given_up_in_every_call() {
    for at in [Call::Begin, Call::Take, Call::Give, Call::Read] {
        let Stalling { module, is_there, alive, .. } = stalling(at);
        let shelf = Shelf::default();
        let stop = |_| {
            if is_there.load(Ordering::Relaxed) {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        let importer = Importer::in_place();
        let error = take((&importer, &module), &mut Memory::two_curves(), &[0], &shelf, &stop).expect_err("it was stopped");
        assert!(matches!(error, ImportError::Cancelled), "{at:?}: {error:?}");
        assert_eq!(alive.load(Ordering::Relaxed), 0, "{at:?}: it still runs");
        is_there.store(false, Ordering::Relaxed);
        let looked = importer.look_until(std::slice::from_ref(&module), &mut Memory::two_curves(), &counts(), &stop);
        assert!(matches!(looked, Err(ImportError::Cancelled)), "{at:?}: {looked:?}");
        assert_eq!(alive.load(Ordering::Relaxed), 0, "{at:?}: it still runs");

        let short = importer.patience(SHORT);
        let error = take((&short, &module), &mut Memory::two_curves(), &[0], &shelf, &go_on).expect_err("it is silent");
        let fault = fault_of(error, "Trial readers");
        assert!(matches!(fault, ModuleFault::Hangs { .. }), "{at:?}: {fault:?}");
        assert_eq!(alive.load(Ordering::Relaxed), 0, "{at:?}: it still runs");
        assert!(shelf.listed().is_empty(), "{at:?}");
    }
}

#[test]
fn an_import_stopped_at_any_step_lists_nothing() {
    let module = program(&eventfull_table_trial::readers(), honest);
    for steps in 0.. {
        let (shelf, asked) = (Shelf::default(), Cell::new(0));
        let go = |_| {
            asked.set(asked.get() + 1);
            if asked.get() > steps {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        let taken = take((&Importer::in_place(), &module), &mut Memory::two_curves(), &[0, 1], &shelf, &go);
        match taken {
            Ok(tables) => {
                assert_eq!(tables.len(), 2);
                assert!(steps > 5, "it was asked only {steps} times");
                return;
            }
            Err(error) => {
                assert!(matches!(error, ImportError::Cancelled), "{error:?}");
                assert!(shelf.listed().is_empty(), "stopped after {steps}");
            }
        }
    }
}

#[test]
fn a_start_and_a_silent_worker_can_be_stopped() {
    let like = eventfull_table_trial::readers();
    let waits = Listed::program_for(like.shape().unwrap(), like.readers().readers, |_, stopping| {
        while !stopping() {
            std::thread::yield_now();
        }
        Err("it was stopped".into())
    });
    let silent = Importer::played_by(|mut hears, says| {
        // it takes everything in and says nothing, until the app ends it
        io::copy(&mut hears, &mut io::sink()).ok();
        drop(says);
    });
    for (importer, module) in [(Importer::in_place(), waits), (silent, own(&like, honest))] {
        let (shelf, asked) = (Shelf::default(), Cell::new(0));
        let go = |_| {
            asked.set(asked.get() + 1);
            if asked.get() > 3 {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        let error = take((&importer, &module), &mut Memory::two_curves(), &[0], &shelf, &go).expect_err("it was stopped");
        assert!(matches!(error, ImportError::Cancelled), "{error:?}");
    }
}

#[test]
fn a_full_disk_and_a_table_that_cannot_end_list_no_table_of_the_file() {
    let module = program(&eventfull_table_trial::readers(), honest);
    // the first block of 1,000 counts fits, the second does not
    let full = Shelf { room: Some(12_000), ..Shelf::default() };
    // the other table is complete by then
    let failing = |when| Shelf { fails: Some(("short", when)), ..Shelf::default() };
    for shelf in [full, failing(When::Rest), failing(When::Whole), failing(When::Listed)] {
        let taken = take((&Importer::in_place(), &module), &mut Memory::two_curves(), &[0, 1], &shelf, &go_on);
        let error = taken.expect_err("a table fails");
        let is_right = match &error {
            ImportError::Sink(SinkError::Full { needs, room }) => shelf.room.is_some() && needs > room,
            ImportError::Sink(SinkError::Failed(_)) => shelf.fails.is_some(),
            _ => false,
        };
        assert!(is_right, "{error:?}");
        assert!(shelf.listed().is_empty(), "half of the file is listed");
    }
}

#[test]
fn a_file_that_changes_while_it_is_read_lists_nothing() {
    // long enough for several reads, however far a reader reads ahead
    let long: Vec<u16> = (0..60_000).collect();
    let file = || Memory::new(counts_file(&[("long", &long), ("short", &[7, 8, 9])], b""));
    for (way, importer, module) in ways(&eventfull_table_trial::readers(), honest) {
        let refused = |file: &mut Memory| {
            let shelf = Shelf::default();
            let error = take((&importer, &module), file, &[0, 1], &shelf, &go_on).expect_err("the file changed");
            assert!(shelf.listed().is_empty(), "{way}");
            error
        };
        let mut whole = file();
        take((&importer, &module), &mut whole, &[0, 1], &Shelf::default(), &go_on).expect("it is whole");
        let all = whole.asked.len();
        assert!(all > 2, "{way}: {all} reads");
        for reads in [0, all / 2, all - 1] {
            let newer = refused(&mut Memory { reads, ..file() });
            assert!(matches!(newer, ImportError::Source(_)), "{way}: {newer:?}");
            let short = refused(&mut Memory { reads, then: Then::Short, ..file() });
            assert!(matches!(short, ImportError::Changed(FileChange::Short { .. })), "{way}: {short:?}");
        }
        let at_the_end = refused(&mut Memory { is_same: false, ..file() });
        assert!(matches!(at_the_end, ImportError::Source(_)), "{way}: {at_the_end:?}");
        let looked = importer.look(std::slice::from_ref(&module), &mut Memory { is_same: false, ..file() }, &counts());
        assert!(matches!(looked, Err(ImportError::Source(_))), "{way}: {looked:?}");
    }
}

#[test]
fn a_file_changed_since_the_look_is_refused_before_it_is_read() {
    let module = program(&eventfull_table_trial::readers(), honest);
    let seen = seen(&Memory::two_curves().bytes);
    let mut longer = Memory::two_curves();
    longer.bytes.push(0);
    // the same size: only the mark tells it
    let newer = Memory { mark: "saved at one", ..Memory::two_curves() };
    for mut file in [longer, newer] {
        let shelf = Shelf::default();
        let sink = |part: &PartOwned| Ok(shelf.sink(&part.name));
        let read = Importer::in_place().read(core::slice::from_ref(&module), &mut file, &seen, &parts(&[0]), sink, &go_on);
        let error = read.expect_err("another version");
        assert!(matches!(error, ImportError::Changed(FileChange::SinceLook)), "{error:?}");
        assert!(file.asked.is_empty(), "it was read");
        assert!(shelf.listed().is_empty());
    }
}

#[test]
fn a_reader_that_finds_other_parts_than_were_seen_takes_nothing_in() {
    let module = program(&eventfull_table_trial::readers(), honest);
    let file = |name: &str| Memory::new(counts_file(&[(name, &[1, 2])], b""));
    // the version is the same, so the places alone would take in what the person did not choose
    let (seen, mut other) = (seen(&file("a").bytes), file("b"));
    let sink = |_: &PartOwned| -> Result<Keeps, SinkError> { panic!("a table is made") };
    let read = Importer::in_place().read(&[module], &mut other, &seen, &parts(&[0]), sink, &go_on);
    let fault = fault_of(read.expect_err("another part"), "Trial readers");
    assert!(matches!(fault, ModuleFault::OtherParts), "{fault:?}");
}

#[test]
fn a_damaged_file_is_told_in_the_words_of_the_reader() {
    for (way, importer, module) in ways(&eventfull_table_trial::readers(), honest) {
        let mut file = Memory::two_curves();
        file.bytes.pop();
        let error = importer.look(&[module], &mut file, &counts()).expect_err("it is cut short");
        assert!(error.to_string().contains("The file is cut short"), "{way}: {error}");
        assert!(matches!(fault_of(error, "Trial readers"), ModuleFault::Refuses(_)), "{way}");
    }
}

#[test]
fn a_reader_or_a_part_that_is_not_there_is_refused() {
    let module = program(&eventfull_table_trial::readers(), honest);
    for (id, reader) in [(TRIAL, "other"), ("tech.vhrd.none", "counts")] {
        let read_as = ReadAs {
            reader: ReaderId { module: id.to_owned(), reader: reader.to_owned() },
            settings: Vec::new(),
        };
        let error = Importer::in_place()
            .look(std::slice::from_ref(&module), &mut Memory::two_curves(), &read_as)
            .expect_err("none");
        assert!(matches!(fault_of(error, id), ModuleFault::Missing), "{id} {reader}");
    }
    for places in [&[][..], &[2], &[0, 0], &[1 << 16]] {
        let shelf = Shelf::default();
        let taken = take((&Importer::in_place(), &module), &mut Memory::two_curves(), places, &shelf, &go_on);
        let fault = fault_of(taken.expect_err("no such parts"), "Trial readers");
        assert!(matches!(fault, ModuleFault::Asked(_)), "{places:?}: {fault:?}");
        assert!(shelf.listed().is_empty(), "{places:?}");
    }
}

/// A reader known by what a test gives it, which says of every file what it is told.
struct Takes {
    id: &'static str,
    extension: &'static str,
    signature: &'static [u8],
    says: Option<Sure>,
}

impl Reader for Takes {
    fn info(&self) -> ReaderInfoOwned {
        let texts = |text: &str| if text.is_empty() { Vec::new() } else { vec![text.to_owned()] };
        let signature = SignatureOwned { at: 0, bytes: self.signature.to_vec() };
        ReaderInfoOwned {
            id: self.id.to_owned(),
            label: self.id.to_owned(),
            about: "Takes files in tests.".to_owned(),
            extensions: texts(self.extension),
            signatures: if self.signature.is_empty() { Vec::new() } else { vec![signature] },
            settings: Vec::new(),
        }
    }

    fn recognise(&self, _file: &FileHeadOwned) -> Option<(Sure, String)> {
        self.says.map(|sure| (sure, format!("It says {sure:?}.")))
    }

    fn read(&self, _request: ReadRequest, _desk: Desk) -> Work<eventfull_reader_module::Result<RestOwned>> {
        Box::pin(async { Ok(RestOwned::default()) })
    }
}

const BY_NAME: Takes = Takes { id: "by-name", extension: "cnt", signature: b"", says: None };
const BY_BYTES: Takes = Takes {
    id: "by-bytes",
    extension: "",
    signature: b"CNTS",
    says: Some(Sure::Perhaps),
};
const NOT_ITS: Takes = Takes {
    id: "not-its",
    extension: "cnt",
    signature: b"CNTS",
    says: Some(Sure::No),
};
const SURE: Takes = Takes {
    id: "sure",
    extension: "",
    signature: b"",
    says: Some(Sure::Sure),
};
const STRANGE: Takes = Takes { id: "strange", extension: "txt", signature: b"NO", says: None };

/// Knows a file only while another one is asked too.
struct Meets(Arc<(Mutex<usize>, Condvar)>);

impl Reader for Meets {
    fn info(&self) -> ReaderInfoOwned {
        Takes { id: "meets", ..BY_NAME }.info()
    }

    fn recognise(&self, _file: &FileHeadOwned) -> Option<(Sure, String)> {
        let (here, comes) = &*self.0;
        let mut here = here.lock().unwrap();
        *here += 1;
        comes.notify_all();
        // the time only ends a test that fails
        let (_here, waited) = comes.wait_timeout_while(here, Duration::from_secs(10), |here| *here < 2).unwrap();
        Some((if waited.timed_out() { Sure::No } else { Sure::Sure }, "It was asked.".to_owned()))
    }

    fn read(&self, _request: ReadRequest, _desk: Desk) -> Work<eventfull_reader_module::Result<RestOwned>> {
        Box::pin(async { Ok(RestOwned::default()) })
    }
}

#[test]
fn modules_are_asked_whose_a_file_is_at_the_same_time() {
    let here = Arc::default();
    let made = |here: &Arc<_>| Module::new("tech.vhrd.meets", "Meets", "1.0.0", "MIT").reader(Meets(Arc::clone(here)));
    let like = made(&here);
    let module = program(&like, move || Box::new(made(&here)));
    let offered = Importer::in_place()
        .offers(&[module.clone(), module], &Memory::two_curves().head(), &unhurried)
        .expect("a head");
    let sure: Vec<_> = offered.readers.iter().map(|offer| offer.sure).collect();
    assert_eq!(sure, [Sure::Sure, Sure::Sure]);
}

/// A part with more conditions than a table of a project may have: whoever makes the tables says what becomes of them.
struct Described;

/// The conditions of its part.
const DESCRIBED: u16 = 65;

impl Reader for Described {
    fn info(&self) -> ReaderInfoOwned {
        Takes { id: "described", ..BY_NAME }.info()
    }

    fn recognise(&self, _file: &FileHeadOwned) -> Option<(Sure, String)> {
        None
    }

    fn read(&self, _request: ReadRequest, mut desk: Desk) -> Work<eventfull_reader_module::Result<RestOwned>> {
        Box::pin(async move {
            let condition = |n: u16| ConditionOwned {
                name: format!("condition {n}"),
                value: ConditionValueOwned::Text("as set".to_owned()),
            };
            let counts = ColumnOwned {
                name: "counts".to_owned(),
                unit: String::new(),
                role: Role::Measured,
                kind: KindOwned::Number { stored: Stored::U16 },
            };
            let part = PartOwned {
                name: "described".to_owned(),
                conditions: (0..DESCRIBED).map(condition).collect(),
                shape: PartShapeOwned::Table { columns: vec![counts], rows: Some(1) },
            };
            desk.choose(only(part)).await;
            let values = ValuesOwned::U16(vec![7]);
            desk.give(0, vec![CellsOwned { missing: Vec::new(), values }]).await;
            Ok(RestOwned::default())
        })
    }
}

#[test]
fn every_condition_of_a_part_reaches_whoever_makes_its_table() {
    let made = || Module::new("tech.vhrd.described", "Described", "1.0.0", "MIT").reader(Described);
    let module = program(&made(), move || Box::new(made()));
    let read_as = ReadAs {
        reader: ReaderId { module: module.id.clone(), reader: "described".to_owned() },
        settings: Vec::new(),
    };
    let (shelf, given) = (Shelf::default(), Cell::new(0));
    let sink = |part: &PartOwned| {
        given.set(part.conditions.len());
        Ok(shelf.sink(&part.name))
    };
    let (mut file, in_use) = (Memory::two_curves(), [module]);
    let seen = Importer::in_place().look(&in_use, &mut file, &read_as).expect("a good file").seen(read_as);
    let taken = Importer::in_place().read(&in_use, &mut file, &seen, &parts(&[0]), sink, &go_on);
    assert_eq!(taken.expect("a good file").len(), 1);
    assert_eq!(given.get(), usize::from(DESCRIBED));
}

/// A map of two by three counts.
struct Maps;

impl Reader for Maps {
    fn info(&self) -> ReaderInfoOwned {
        Takes { id: "maps", ..BY_NAME }.info()
    }

    fn recognise(&self, _file: &FileHeadOwned) -> Option<(Sure, String)> {
        None
    }

    fn read(&self, _request: ReadRequest, mut desk: Desk) -> Work<eventfull_reader_module::Result<RestOwned>> {
        Box::pin(async move {
            let axis = |name: &str, count| AxisOwned {
                name: name.to_owned(),
                unit: String::new(),
                places: AxisPlacesOwned::Regular { first: 0.0, step: 1.0, count },
            };
            let cells = QuantityOwned {
                name: "counts".to_owned(),
                unit: String::new(),
                stored: Stored::U16,
                complex: false,
            };
            let map = PartOwned {
                name: "map".to_owned(),
                conditions: Vec::new(),
                shape: PartShapeOwned::Grid { axes: vec![axis("x", 2), axis("y", 3)], cells },
            };
            desk.choose(only(map)).await;
            let values = ValuesOwned::U16(vec![1, 2, 3, 4, 5, 6]);
            desk.give(0, vec![CellsOwned { missing: Vec::new(), values }]).await;
            Ok(RestOwned::default())
        })
    }
}

#[test]
fn a_grid_is_looked_at_and_never_taken_in_as_a_column() {
    let made = || Module::new("tech.vhrd.maps", "Maps", "1.0.0", "MIT").reader(Maps);
    let in_use = [program(&made(), move || Box::new(made()))];
    let read_as = ReadAs {
        reader: ReaderId { module: in_use[0].id.clone(), reader: "maps".to_owned() },
        settings: Vec::new(),
    };
    let mut file = Memory::two_curves();
    let looked = Importer::in_place().look(&in_use, &mut file, &read_as).expect("a good file");
    assert!(looked.first[0].is_none());
    let sink = |_: &PartOwned| -> Result<Keeps, SinkError> { panic!("a table is made") };
    let taken = Importer::in_place().read(&in_use, &mut file, &looked.seen(read_as), &parts(&[0]), sink, &go_on);
    let fault = fault_of(taken.expect_err("a grid"), "Maps");
    assert!(matches!(&fault, ModuleFault::Grid { part } if part == "map"), "{fault:?}");
}

/// The ids of what is offered for a file of counts, and the place of the best.
fn offered(takes: Vec<Takes>) -> (Vec<String>, Option<u32>) {
    let made = || Module::new("tech.vhrd.takes", "Takes", "1.0.0", "MIT");
    let takes = Arc::new(Mutex::new(Some(takes.into_iter().fold(made(), |module, takes| module.reader(takes)))));
    let (shape, readers) = {
        let module = takes.lock().unwrap();
        let module = module.as_ref().expect("it is not started yet");
        (module.shape().expect("it describes itself"), module.readers().readers)
    };
    let start = move || Box::new(takes.lock().unwrap().take().expect("one start")) as Boxed;
    let module = Listed::own(shape, readers, start);
    let offered = Importer::in_place().offers(&[module], &Memory::two_curves().head(), &unhurried).expect("a head");
    let ids = offered.readers.iter().map(|offer| offer.id.reader.clone()).collect();
    (ids, offered.best.map(Index::get))
}

#[test]
fn first_bytes_stand_before_the_extension_and_two_that_fit_leave_the_choice() {
    let is = |takes, ids: &[&str], best| {
        let (offered, at) = offered(takes);
        assert_eq!(offered, ids);
        assert_eq!(at, best, "{ids:?}");
    };
    is(vec![NOT_ITS, STRANGE, BY_NAME, BY_BYTES], &["by-bytes", "by-name", "not-its"], Some(0));
    is(vec![BY_NAME], &["by-name"], Some(0));
    is(vec![BY_NAME, Takes { id: "other-name", ..BY_NAME }], &["by-name", "other-name"], None);
    is(vec![BY_BYTES, Takes { id: "other-bytes", ..BY_BYTES }], &["by-bytes", "other-bytes"], None);
    is(vec![SURE, BY_NAME, BY_BYTES], &["by-bytes", "sure", "by-name"], None);
    is(vec![NOT_ITS], &["not-its"], None);
    is(vec![STRANGE], &[], None);
}

#[test]
fn a_module_that_fails_keeps_no_other_from_being_offered() {
    let like = eventfull_table_trial::readers();
    let mut gone = Listed::program(like.shape().unwrap(), like.readers().readers, || Err("the program was\u{202e}\n changed".into()));
    gone.id = "tech.vhrd.gone".to_owned();
    let mut lying = program(&like, || Box::new(LyingReaders::new(Lie::NotThere)));
    lying.id = "tech.vhrd.lying".to_owned();
    let in_use = [gone, lying, program(&like, honest)];
    let offered = Importer::in_place().offers(&in_use, &Memory::two_curves().head(), &unhurried).expect("a head");
    let ids: Vec<_> = offered.readers.iter().map(|offer| offer.id.module.as_str()).collect();
    assert_eq!(ids, [TRIAL, "tech.vhrd.gone", "tech.vhrd.lying"]);
    assert_eq!(offered.best, Some(Index::new(0)));
    let why = &offered.readers[1].reason;
    assert_eq!(offered.readers[1].sure, Sure::No);
    assert!(why.contains("changed"), "{why}");
    assert!(!why.contains(['\u{202e}', '\n']), "{why:?}");
}

#[test]
fn a_program_with_the_network_sees_no_file_before_the_person_chose_it() {
    let started = Arc::new(AtomicBool::new(false));
    let starts = Arc::clone(&started);
    let module = program(&eventfull_table_trial::readers(), move || {
        starts.store(true, Ordering::Relaxed);
        honest()
    });
    let without = Importer::in_place()
        .offers(core::slice::from_ref(&module), &Memory::two_curves().head(), &unhurried)
        .expect("a head");
    assert!(!without.readers[0].has_network);
    started.store(false, Ordering::Relaxed);
    let in_use = [module.with_network(true)];
    let offered = Importer::in_place().offers(&in_use, &Memory::two_curves().head(), &unhurried).expect("a head");
    // a window looks with the best by itself, which would give it the file
    assert_eq!(offered.best, None);
    assert_eq!(offered.readers.len(), 1);
    assert_eq!(offered.readers[0].sure, Sure::Perhaps);
    assert!(offered.readers[0].has_network, "the window cannot warn");
    assert!(!started.load(Ordering::Relaxed), "it was asked");
}

#[test]
fn a_head_that_is_none_is_refused() {
    let head = Memory::two_curves().head();
    let folder = FileInfoOwned { name: "a/b.cnt".to_owned(), ..head.file.clone() };
    let short = FileHeadOwned { head: b"CNTS".to_vec(), ..head.clone() };
    for head in [FileHeadOwned { file: folder, ..head.clone() }, short] {
        let error = Importer::in_place().offers(&[], &head, &unhurried).expect_err("no head");
        assert!(matches!(error, ImportError::Source(_)), "{error:?}");
    }
}

/// The honest readers, whose process writes `bytes` past its link in the first call of a look.
struct Spits {
    honest: Module,
    says: Mutex<io::PipeWriter>,
    bytes: Vec<u8>,
    /// It answers that call after it.
    answers: bool,
}

impl Contract for Spits {
    type Module<'a> = <Module as Contract>::Module<'a>;
    type Feed<'a> = NoFeed;

    fn module(&self) -> Self::Module<'_> {
        Contract::module(&self.honest)
    }

    fn feed(&self) -> NoFeed {
        NoFeed::default()
    }

    async fn recognise(&self, cx: &CallContext, head: FileHeadOwned) -> Called<RecognisedOwned> {
        Contract::recognise(&self.honest, cx, head).await
    }

    async fn begin(&self, cx: &CallContext, request: ReadRequest) -> Called<JobId> {
        // the link has answered all before, so nothing of it is mixed into this
        self.says.lock().unwrap().write_all(&self.bytes).expect("the app reads");
        if self.answers {
            return Contract::begin(&self.honest, cx, request).await;
        }
        pending().await
    }

    async fn take(&self, cx: &CallContext, job: JobId) -> Called<StepOwned> {
        Contract::take(&self.honest, cx, job).await
    }

    async fn give(&self, cx: &CallContext, job: JobId, bytes: Vec<u8>) -> Called<StepOwned> {
        Contract::give(&self.honest, cx, job, bytes).await
    }

    async fn read(&self, cx: &CallContext, job: JobId, wanted: WantedOwned) -> Called<StepOwned> {
        Contract::read(&self.honest, cx, job, wanted).await
    }

    async fn cancel(&self, cx: &CallContext, job: JobId) -> Result<(), Error> {
        Contract::cancel(&self.honest, cx, job).await
    }
}

/// What is wrong with a worker of the trial readers that `player` plays, in a look.
fn fault_played(player: impl Fn(io::PipeReader, io::PipeWriter) + Send + Sync + 'static) -> ModuleFault {
    let module = own(&eventfull_table_trial::readers(), honest);
    let looked = Importer::played_by(player).look(&[module], &mut Memory::two_curves(), &counts());
    fault_of(looked.expect_err("it says nonsense"), "Trial readers")
}

/// A worker of the trial readers that writes `bytes` past its link in the first call of a look, and then `answers` it or not.
fn spitting(bytes: Vec<u8>, answers: bool) -> impl Fn(io::PipeReader, io::PipeWriter) + Send + Sync + 'static {
    move |hears, says| {
        let raw = Mutex::new(says.try_clone().expect("a second end"));
        let spits = Spits {
            honest: eventfull_table_trial::readers(),
            says: raw,
            bytes: bytes.clone(),
            answers,
        };
        serve_module(Arc::new(spits), hears, says);
    }
}

/// An answer without a byte in it to each call that may wait, of which the link takes the one that does.
fn empty_answers() -> Vec<u8> {
    let answer = |call| {
        let event = Event {
            seq: UVlq32(call),
            result: Ok(EventKind::Value { data: TailBytes(&[]) }),
        };
        framed_message(event.to_ww_bytes(&mut [0; 16]).expect("an answer to send"))
    };
    (1..=127).flat_map(answer).collect()
}

/// `message` of a server as the link carries it.
fn framed_message(message: &[u8]) -> Vec<u8> {
    // the kind of what a server says, `Data2`
    let mut frame = vec![2];
    frame.extend(message);
    framed(frame.len(), &frame)
}

/// A frame of the link that says it is of `len` bytes, with `bytes` in it.
fn framed(len: usize, bytes: &[u8]) -> Vec<u8> {
    let mut frame = u32::try_from(len).expect("a length").to_le_bytes().to_vec();
    frame.extend(bytes);
    frame
}

#[test]
fn a_worker_that_says_nonsense_to_a_reader_is_ended() {
    let too_long = framed((4 << 20) + 2, &[0; 64]);
    let wrong = [
        ("no message", framed(3, &[0xff; 3])),
        ("bytes of anything", vec![0xff; 64]),
        ("too much", too_long.clone()),
    ];
    for (what, bytes) in wrong {
        let fault = fault_played(move |mut hears, mut says| {
            hears.read_exact(&mut [0]).expect("the app speaks first");
            says.write_all(&bytes).ok();
            // it stays until the app ends it
            io::copy(&mut hears, &mut io::sink()).ok();
        });
        assert!(matches!(fault, ModuleFault::Broke(_)), "{what} before the link: {fault:?}");
    }
    let wrong = [
        ("bytes of anything", vec![0xff; 64]),
        ("too much", too_long),
        ("an answer that says nothing", empty_answers()),
    ];
    for (what, bytes) in wrong {
        let fault = fault_played(spitting(bytes, false));
        assert!(matches!(fault, ModuleFault::Broke(_)), "{what} in a call: {fault:?}");
    }
    let fault = fault_played(|mut hears, mut says| {
        hears.read_exact(&mut [0]).expect("the app speaks first");
        // an answer that breaks off
        says.write_all(b"WW").ok();
    });
    assert!(matches!(fault, ModuleFault::Died(_)), "{fault:?}");
    // one that ends before it is asked anything
    let fault = fault_played(|hears, says| drop((hears, says)));
    assert!(matches!(fault, ModuleFault::Died(_)), "{fault:?}");
}

#[test]
fn a_message_the_link_does_not_know_is_passed_over() {
    // a later link may have more kinds of messages
    let unknown = framed(3, &[0xff; 3]);
    let in_use = [own(&eventfull_table_trial::readers(), honest)];
    let answers = Importer::played_by(spitting(unknown.clone(), true));
    answers.look(&in_use, &mut Memory::two_curves(), &counts()).expect("the call is answered");
    // one that says nothing else is told as one that says nothing
    let silent = Importer::played_by(spitting(unknown, false)).patience(SHORT);
    let error = silent.look(&in_use, &mut Memory::two_curves(), &counts()).expect_err("no answer comes");
    let fault = fault_of(error, "Trial readers");
    assert!(matches!(fault, ModuleFault::Hangs { after } if after == SHORT), "{fault:?}");
}

#[test]
fn a_worker_with_other_readers_gets_no_file() {
    // a worker of another version of the app has readers that say something else of themselves
    let module = own(&faulty_readers(), || Box::new(faulty_readers()));
    let mut file = Memory::two_curves();
    let error = worker(honest).look(&[module], &mut file, &faulty("idle")).expect_err("other readers");
    assert!(error.to_string().contains("another version"), "{error}");
    assert!(matches!(fault_of(error, "Faulty readers"), ModuleFault::Died(_)));
    assert!(file.asked.is_empty(), "it got bytes of the file");
}

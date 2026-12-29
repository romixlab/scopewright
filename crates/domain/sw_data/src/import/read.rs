//! A file read by any module of readers: a look at it, and its parts taken in (DATA-15).

use super::error::{FileChange, ImportError};
use super::file::{Asked, FileBytes, file_info, version};
use super::first::{Firsts, Goes};
use super::importer::Importer;
use super::job::{Imported, Progress};
use super::message::rows;
use super::module_error::{ModuleError, ModuleFault, ended, module_error, run_error};
use super::opened::{Looked, ReadAs, ReaderId, Seen};
use super::sink::{SinkError, TableSink, put};
use super::wait::{Go, NO_LIMIT, Whole, wait_for};
use core::cell::Cell;
use core::fmt;
use core::future::Future;
use core::ops::ControlFlow;
use eventfull_dataset::{Columns, Values};
use eventfull_dataset_blocks::{columns, values};
use eventfull_reader_api::{FoundOwned, PartOwned, PartShapeOwned, ReaderInfoOwned, ReaderModuleDyn, RequestOwned, RestOwned, WantedOwned};
use eventfull_table_api::{BlockOwned, name, sentence};
use eventfull_table_host::{Event, Opening, Reading, RunError};
use sw_import_csv::{CellCount, Report, RowCount};
use sw_modules::ReaderModule;
use wire_weaver::CallContext;
use ww_si::units::Item;
use ww_si::{Bytes, Index, Millis, Ppm};

/// The jobs one look may begin. A part with many rows is left after its first, and the next job begins at the next part.
const LOOKS_MAX: usize = 64;

/// The module at work on one file, and how it is waited for.
pub(crate) struct Work<'a> {
    pub(crate) listed: &'a ReaderModule,
    pub(crate) info: &'a ReaderInfoOwned,
    pub(crate) module: &'a dyn ReaderModuleDyn,
    pub(crate) cx: &'a CallContext,
    pub(crate) patience: Millis<u32>,
    pub(crate) go: Go<'a>,
    /// The most the module said is done, of what it does now: finding the parts, or reading them.
    pub(crate) done: &'a Cell<Option<Ppm<u32>>>,
}

impl<'a> Work<'a> {
    /// Waits for a call. A call that is given up is dropped, and the module with it.
    fn wait<T>(&self, call: impl Future<Output = Result<T, RunError>>) -> Result<T, ImportError> {
        wait_for(call, self.patience, self.go)
            .map_err(|error| ended(self.listed, error))?
            .map_err(|error| run_error(self.listed, error))
    }

    /// Begins to read the file, until the module knows what it holds.
    pub(crate) fn begin(&self, asked: &mut Asked<'_>, read_as: &ReadAs) -> Result<(Opening<'a>, FoundOwned), ImportError> {
        let request = RequestOwned {
            reader: read_as.reader.reader.clone(),
            file: file_info(&*asked.file),
            settings: read_as.settings.clone(),
        };
        self.done.set(None);
        let mut opening = self.wait(Opening::new(self.module, self.cx, self.info, request))?;
        loop {
            let known = self.wait(opening.step(asked))?.cloned();
            if let Some(found) = known {
                // reading the parts is work of its own
                self.done.set(None);
                return Ok((opening, found));
            }
            self.told(opening.done());
        }
    }

    /// The module says that so much is `done`. Less than before is no news.
    fn told(&self, done: Option<Ppm<u32>>) {
        self.done.set(self.done.get().max(done));
    }

    /// The module answered against its contract.
    fn broke(&self, how: impl fmt::Display) -> ImportError {
        module_error(self.listed, ModuleFault::Broke(sentence(&how.to_string())))
    }
}

/// The reader `id` of the modules `in_use`.
pub(crate) fn find<'a>(in_use: &'a [ReaderModule], id: &ReaderId) -> Result<(&'a ReaderModule, &'a ReaderInfoOwned), ImportError> {
    let listed = in_use.iter().find(|module| module.id == id.module);
    let reader = listed.and_then(|module| Some((module, module.offers.iter().find(|info| info.id == id.reader)?)));
    reader.ok_or_else(|| ImportError::Module(ModuleError { module: name(&id.module), fault: ModuleFault::Missing }))
}

impl Importer {
    /// What `file` holds, read as `read_as` says: its parts, and the first rows of each table. Nothing is taken in.
    ///
    /// A part of a file with very many large tables may have fewer first rows than [FIRST_ROWS_MAX](super::FIRST_ROWS_MAX)
    /// though it has more; [Looked::found] says how many there are.
    ///
    /// It may take as long as it gets further: as bytes are given, or the module says that more is done. After five minutes
    /// without either it is ended with [ModuleFault::Slow], however often it answers.
    ///
    /// It waits for a process: never call it in a frame of the native app. Where a person waits, [look_until](Self::look_until)
    /// can be stopped.
    ///
    /// # Errors
    ///
    /// [ImportError::Module] names the module and what is wrong with it or with the file, [ImportError::Source] is of the
    /// file.
    pub fn look(&self, in_use: &[ReaderModule], file: &mut dyn FileBytes, read_as: &ReadAs) -> Result<Looked, ImportError> {
        self.look_with(in_use, file, read_as, (self.patience, &|_| ControlFlow::Continue(())))
    }

    /// As [look](Self::look), but `go` is told the progress many times a second, also while the module is silent;
    /// [ControlFlow::Break] stops it, which ends the module. The progress has no rows: none is taken in.
    ///
    /// # Errors
    ///
    /// Those of [look](Self::look), and [ImportError::Cancelled] of `go`.
    pub fn look_until(
        &self,
        in_use: &[ReaderModule],
        file: &mut dyn FileBytes,
        read_as: &ReadAs,
        go: &dyn Fn(Progress) -> ControlFlow<()>,
    ) -> Result<Looked, ImportError> {
        self.look_with(in_use, file, read_as, (NO_LIMIT, go))
    }

    /// Looks at `file`; the module may take `start_max` to start.
    fn look_with(
        &self,
        in_use: &[ReaderModule],
        file: &mut dyn FileBytes,
        read_as: &ReadAs,
        (start_max, go): (Millis<u32>, &dyn Fn(Progress) -> ControlFlow<()>),
    ) -> Result<Looked, ImportError> {
        let (listed, info) = find(in_use, &read_as.reader)?;
        let (given, of) = (Cell::new(Bytes::new(0)), file.size());
        // a look may read a byte several times
        let told = || {
            let read = given.get().min(of);
            go(Progress { read, of, rows: RowCount::new(0) })
        };
        let started = self.open(listed, start_max, &told)?;
        // a start may wait until other programs end, which is not the time of the look
        let (still, is_over) = (Whole::new(self.still_max, &self.clock), Cell::new(false));
        let done = Cell::new(None);
        let last = Cell::new((given.get(), done.get()));
        let goes = || {
            let now = (given.get(), done.get());
            let before = last.replace(now);
            if now.0 > before.0 || now.1 > before.1 {
                still.again();
            }
            if still.is_over() {
                is_over.set(true);
                return ControlFlow::Break(());
            }
            told()
        };
        let cx = CallContext::local();
        let work = Work {
            listed,
            info,
            module: &*started,
            cx: &cx,
            patience: self.patience,
            go: &goes,
            done: &done,
        };
        match look_at(&work, &mut Asked { file, given: &given }, read_as) {
            Err(ImportError::Cancelled) if is_over.get() => Err(module_error(listed, ModuleFault::Slow { max: self.still_max })),
            looked => looked,
        }
    }

    /// Takes `parts` of `file` in, each a table of its own. They are places in the parts [seen](Looked::seen) in a
    /// [look](Self::look), each once; what comes back is in their order.
    ///
    /// Only what was seen is taken in: a file of another version is refused before anything is read, and so is a grid; a module
    /// that finds other parts now is ended before a row is taken.
    ///
    /// `sink` makes the place each table goes to. It gets all that is known of the part, also more conditions than a table of
    /// a project may have: nothing is dropped here, so it refuses the part or says what it leaves out. The tables are
    /// [listed](TableSink::list) in one commit, once all have all their rows and the file is seen unchanged. `go` is told the
    /// progress many times a second, also while the module is silent; [ControlFlow::Break] stops it. After an error the module
    /// is ended and every sink is dropped without being listed.
    ///
    /// It waits for the file, the module and the sinks: call it on a thread of its own.
    ///
    /// # Errors
    ///
    /// [ImportError::Module] names the module and what is wrong with it or with the file; [ImportError::Source] and
    /// [ImportError::Changed] are of the file, [ImportError::Sink] of a table, [ImportError::Cancelled] of `go`.
    pub fn read<S: TableSink>(
        &self,
        in_use: &[ReaderModule],
        file: &mut dyn FileBytes,
        seen: &Seen,
        parts: &[Index<Item, u32>],
        sink: impl FnMut(&PartOwned) -> Result<S, SinkError>,
        go: &dyn Fn(Progress) -> ControlFlow<()>,
    ) -> Result<Vec<Imported<S::Kept>>, ImportError> {
        let (listed, info) = find(in_use, &seen.read_as.reader)?;
        let chosen = chosen(listed, &seen.parts, parts)?;
        if version(file) != seen.version {
            return Err(ImportError::Changed(FileChange::SinceLook));
        }
        let (given, of) = (Cell::new(Bytes::new(0)), file.size());
        let taken_rows = Cell::new(RowCount::new(0));
        let told = || {
            // a reader may read a byte twice
            let read = given.get().min(of);
            go(Progress { read, of, rows: taken_rows.get() })
        };
        let started = self.open(listed, NO_LIMIT, &told)?;
        let cx = CallContext::local();
        let work = Work {
            listed,
            info,
            module: &*started,
            cx: &cx,
            patience: self.patience,
            go: &told,
            done: &Cell::new(None),
        };
        take_in(&work, &mut Asked { file, given: &given }, (seen, &chosen), sink, &taken_rows)
    }
}

/// Takes in the parts `chosen` of those `seen`, and counts their rows in `taken_rows` as they come.
fn take_in<S: TableSink>(
    work: &Work<'_>,
    asked: &mut Asked<'_>,
    (seen, chosen): (&Seen, &[(u16, &PartOwned)]),
    sink: impl FnMut(&PartOwned) -> Result<S, SinkError>,
    taken_rows: &Cell<RowCount>,
) -> Result<Vec<Imported<S::Kept>>, ImportError> {
    let (opening, found) = work.begin(asked, &seen.read_as)?;
    if found.parts != seen.parts {
        return Err(module_error(work.listed, ModuleFault::OtherParts));
    }
    let mut taken = Taken::begin(work, chosen, sink)?;
    let reading = work.wait(opening.read(parts_alone(taken.rising())))?;
    let rest = taken.fill(work, reading, asked, taken_rows)?;
    asked.file.unchanged().map_err(ImportError::Source)?;
    if (work.go)().is_break() {
        return Err(ImportError::Cancelled);
    }
    taken.whole(&rest)
}

/// What the file holds, and the first rows of each table.
fn look_at(work: &Work<'_>, asked: &mut Asked<'_>, read_as: &ReadAs) -> Result<Looked, ImportError> {
    let (opening, found) = work.begin(asked, read_as)?;
    let mut firsts = Firsts::of(&found).map_err(|error| work.broke(error))?;
    all_first_rows(work, (opening, &found), asked, read_as, &mut firsts)?;
    asked.file.unchanged().map_err(ImportError::Source)?;
    let first = firsts.tables().map_err(|error| work.broke(error))?;
    Ok(Looked { found, first, version: version(&*asked.file) })
}

/// Takes the first rows of every table of what was `found`, in as many jobs as that needs; the first is `opening`.
fn all_first_rows<'a>(
    work: &Work<'a>,
    (mut opening, found): (Opening<'a>, &FoundOwned),
    asked: &mut Asked<'_>,
    read_as: &ReadAs,
    firsts: &mut Firsts,
) -> Result<(), ImportError> {
    for _ in 0..LOOKS_MAX {
        let parts = firsts.missing();
        if parts.is_empty() {
            break;
        }
        let reading = work.wait(opening.read(parts_alone(parts)))?;
        first_rows(work, reading, asked, firsts)?;
        if firsts.missing().is_empty() {
            break;
        }
        let (next, again) = work.begin(asked, read_as)?;
        if again != *found {
            return Err(work.broke("it finds something else in the same file"));
        }
        opening = next;
    }
    Ok(())
}

/// These parts of a file, and no recording of it.
fn parts_alone(parts: Vec<u16>) -> WantedOwned {
    WantedOwned { parts, ..WantedOwned::default() }
}

/// Takes the first rows of parts until all have them, or one has far more.
fn first_rows(work: &Work<'_>, mut reading: Reading<'_>, asked: &mut Asked<'_>, firsts: &mut Firsts) -> Result<(), ImportError> {
    loop {
        let event = work.wait(reading.step(asked))?;
        work.told(reading.progress().done);
        let goes = match event {
            Event::Rows(block) => firsts.take(&block).map_err(|error| work.broke(error))?,
            Event::Working => Goes::On,
            Event::Done(_) => {
                firsts.end();
                return Ok(());
            }
        };
        if goes == Goes::Enough {
            return work.wait(async {
                reading.stop().await;
                Ok(())
            });
        }
    }
}

/// The parts at `places` in those `seen`, each with its place, in the order they were asked for.
fn chosen<'a>(listed: &ReaderModule, seen: &'a [PartOwned], places: &[Index<Item, u32>]) -> Result<Vec<(u16, &'a PartOwned)>, ImportError> {
    let asked = |why: &str| module_error(listed, ModuleFault::Asked(why.to_owned()));
    if places.is_empty() {
        return Err(asked("no part of the file is chosen"));
    }
    let mut chosen: Vec<(u16, &PartOwned)> = Vec::new();
    for place in places {
        let at = u16::try_from(place.get()).ok();
        let part = at.and_then(|at| Some((at, seen.get(usize::from(at))?)));
        let (at, part) = part.ok_or_else(|| asked("the file does not have such a part"))?;
        if chosen.iter().any(|(other, _)| *other == at) {
            return Err(asked("a part of the file is chosen twice"));
        }
        if !matches!(part.shape, PartShapeOwned::Table { .. }) {
            // its cells alone would be a column that lost its axes
            return Err(module_error(listed, ModuleFault::Grid { part: name(&part.name) }));
        }
        chosen.push((at, part));
    }
    Ok(chosen)
}

/// A part on its way into a table.
struct Table<S> {
    /// Its place in what was found.
    at: u16,
    columns: Columns,
    sink: S,
    rows: RowCount,
    missing: CellCount,
}

/// The parts taken in, in the order they were asked for.
struct Taken<S>(Vec<Table<S>>);

impl<S: TableSink> Taken<S> {
    /// Makes the tables of the parts `chosen`, without rows.
    fn begin(
        work: &Work<'_>,
        chosen: &[(u16, &PartOwned)],
        mut sink: impl FnMut(&PartOwned) -> Result<S, SinkError>,
    ) -> Result<Self, ImportError> {
        let mut tables: Vec<Table<S>> = Vec::new();
        for (at, part) in chosen.iter().copied() {
            let columns = columns(&part.columns()).map_err(|error| work.broke(error))?;
            let mut sink = sink(part)?;
            sink.begin(&columns)?;
            tables.push(Table {
                at,
                columns,
                sink,
                rows: RowCount::new(0),
                missing: CellCount::new(0),
            });
        }
        Ok(Self(tables))
    }

    /// The places of the parts as the module is asked for them.
    fn rising(&self) -> Vec<u16> {
        let mut places: Vec<_> = self.0.iter().map(|table| table.at).collect();
        places.sort_unstable();
        places
    }

    /// Hands the rows of `block` to their table, and gives how many they are.
    fn put(&mut self, work: &Work<'_>, block: &BlockOwned) -> Result<RowCount, ImportError> {
        let table = self.0.iter_mut().find(|table| table.at == block.table);
        let table = table.ok_or_else(|| work.broke("it gives rows of a part that was not asked for"))?;
        let cells = table.columns.iter().zip(&block.columns).map(|(column, cells)| values(cells, column));
        let cells = cells.collect::<Result<Vec<_>, _>>().map_err(|error| work.broke(error))?;
        let more = rows(cells.first().map_or(0, Values::len));
        let missing = cells.iter().map(missing_in).fold(CellCount::new(0), |all, more| all.saturating_add(more));
        put(&mut table.sink, cells)?;
        table.rows = table.rows.saturating_add(more);
        table.missing = table.missing.saturating_add(missing);
        Ok(more)
    }

    /// Takes every row that `reading` gives, and counts them in `taken_rows` as they come. What only the rows could show comes
    /// back.
    fn fill(
        &mut self,
        work: &Work<'_>,
        mut reading: Reading<'_>,
        asked: &mut Asked<'_>,
        taken_rows: &Cell<RowCount>,
    ) -> Result<RestOwned, ImportError> {
        loop {
            match work.wait(reading.step(asked))? {
                Event::Rows(block) => taken_rows.set(taken_rows.get().saturating_add(self.put(work, &block)?)),
                Event::Working => {}
                Event::Done(rest) => return Ok(rest),
            }
        }
    }

    /// Completes every table, then lists them all at once.
    fn whole(self, rest: &RestOwned) -> Result<Vec<Imported<S::Kept>>, ImportError> {
        let (mut sinks, mut reports) = (Vec::new(), Vec::new());
        for Table { mut sink, rows, missing, .. } in self.0 {
            let report = Report { rows, missing, ..Report::default() };
            sink.rest(rest)?;
            sink.whole(&report)?;
            sinks.push(sink);
            reports.push(report);
        }
        S::list(&mut sinks)?;
        let imported = |(sink, report): (S, Report)| Imported { kept: sink.kept(), report };
        Ok(sinks.into_iter().zip(reports).map(imported).collect())
    }
}

/// How many of `cells` have no value.
fn missing_in(cells: &Values) -> CellCount {
    let missing = match cells {
        Values::Numbers(cells) => cells.iter().filter(|cell| cell.is_nan()).count(),
        Values::Dates(cells) => cells.iter().filter(|cell| cell.is_none()).count(),
        Values::Times(cells) => cells.iter().filter(|cell| cell.is_none()).count(),
        Values::Texts(cells) => cells.iter().filter(|cell| cell.is_none()).count(),
    };
    CellCount::new(u64::try_from(missing).unwrap_or(u64::MAX))
}

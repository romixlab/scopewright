//! A file read by any module of readers: a look at it, and its parts taken in (DATA-15).

use super::error::ImportError;
use super::file::{Asked, FileBytes, info};
use super::first::{Firsts, Goes};
use super::importer::Importer;
use super::job::{Imported, Progress};
use super::message::rows;
use super::module_error::{ModuleError, ModuleFault, ended, module_error, run_error};
use super::opened::{Looked, ReadAs, ReaderId};
use super::sink::{SinkError, TableSink, put};
use super::wait::{Go, NO_LIMIT, Whole, wait_for};
use core::cell::Cell;
use core::fmt;
use core::future::Future;
use core::ops::ControlFlow;
use eventfull_dataset::{Columns, Values};
use eventfull_dataset_blocks::{columns, values};
use eventfull_reader_api::{FoundOwned, PartOwned, ReaderInfoOwned, ReaderModuleDyn, RequestOwned, RestOwned};
use eventfull_table_api::{BlockOwned, name, sentence};
use eventfull_table_host::{Event, Opening, Reading, RunError};
use sw_import_csv::{CellCount, Report, RowCount};
use sw_modules::ReaderModule;
use wire_weaver::CallContext;
use ww_si::units::Item;
use ww_si::{Bytes, Index, Millis};

/// The jobs one look may begin. A part with many rows is left after its first, and the next job begins at the next part.
const LOOKS_MAX: usize = 64;

/// The module at work on one file, and how it is waited for.
struct Work<'a> {
    listed: &'a ReaderModule,
    info: &'a ReaderInfoOwned,
    module: &'a dyn ReaderModuleDyn,
    cx: &'a CallContext,
    patience: Millis<u32>,
    go: Go<'a>,
}

impl<'a> Work<'a> {
    /// Waits for a call. A call that is given up is dropped, and the module with it.
    fn wait<T>(&self, call: impl Future<Output = Result<T, RunError>>) -> Result<T, ImportError> {
        wait_for(call, self.patience, self.go)
            .map_err(|error| ended(self.listed, error))?
            .map_err(|error| run_error(self.listed, error))
    }

    /// Begins to read the file, until the module knows what it holds.
    fn begin(&self, asked: &mut Asked<'_>, read_as: &ReadAs) -> Result<(Opening<'a>, FoundOwned), ImportError> {
        let request = RequestOwned {
            reader: read_as.reader.reader.clone(),
            file: info(&*asked.file),
            settings: read_as.settings.clone(),
        };
        let mut opening = self.wait(Opening::new(self.module, self.cx, self.info, request))?;
        loop {
            let known = self.wait(opening.step(asked))?.cloned();
            if let Some(found) = known {
                return Ok((opening, found));
            }
        }
    }

    /// The module answered against its contract.
    fn broke(&self, how: impl fmt::Display) -> ImportError {
        module_error(self.listed, ModuleFault::Broke(sentence(&how.to_string())))
    }
}

/// The reader `id` of the modules `in_use`.
fn find<'a>(in_use: &'a [ReaderModule], id: &ReaderId) -> Result<(&'a ReaderModule, &'a ReaderInfoOwned), ImportError> {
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
    /// The module has five minutes in all, however often it answers: [ModuleFault::Slow] after that.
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
        let (whole, is_over) = (Whole::new(self.look_max), Cell::new(false));
        let goes = || {
            if whole.is_over() {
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
        };
        match look_at(&work, &mut Asked { file, given: &given }, read_as) {
            Err(ImportError::Cancelled) if is_over.get() => Err(module_error(listed, ModuleFault::Slow { max: self.look_max })),
            looked => looked,
        }
    }

    /// Takes the `parts` of `file` in, each a table of its own, read as `read_as` says. They are places in what
    /// [look](Self::look) found, each once; what comes back is in their order.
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
    /// [ImportError::Resized] are of the file, [ImportError::Sink] of a table, [ImportError::Cancelled] of `go`.
    pub fn read<S: TableSink>(
        &self,
        in_use: &[ReaderModule],
        file: &mut dyn FileBytes,
        read_as: &ReadAs,
        parts: &[Index<Item, u32>],
        sink: impl FnMut(&PartOwned) -> Result<S, SinkError>,
        go: &dyn Fn(Progress) -> ControlFlow<()>,
    ) -> Result<Vec<Imported<S::Kept>>, ImportError> {
        let (listed, info) = find(in_use, &read_as.reader)?;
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
        };
        let mut asked = Asked { file, given: &given };
        let (opening, found) = work.begin(&mut asked, read_as)?;
        let mut taken = Taken::begin(&work, &found, parts, sink)?;
        let mut reading = work.wait(opening.read(&taken.rising()))?;
        let rest = loop {
            match work.wait(reading.step(&mut asked))? {
                Event::Rows(block) => taken_rows.set(taken_rows.get().saturating_add(taken.put(&work, &block)?)),
                Event::Working => {}
                Event::Done(rest) => break rest,
            }
        };
        asked.file.unchanged().map_err(ImportError::Source)?;
        if told().is_break() {
            return Err(ImportError::Cancelled);
        }
        taken.whole(&rest)
    }
}

/// What the file holds, and the first rows of each table.
fn look_at(work: &Work<'_>, asked: &mut Asked<'_>, read_as: &ReadAs) -> Result<Looked, ImportError> {
    let (mut opening, found) = work.begin(asked, read_as)?;
    let mut firsts = Firsts::of(&found).map_err(|error| work.broke(error))?;
    for _ in 0..LOOKS_MAX {
        let parts = firsts.missing();
        if parts.is_empty() {
            break;
        }
        let reading = work.wait(opening.read(&parts))?;
        first_rows(work, reading, asked, &mut firsts)?;
        if firsts.missing().is_empty() {
            break;
        }
        let (next, again) = work.begin(asked, read_as)?;
        if again != found {
            return Err(work.broke("it finds something else in the same file"));
        }
        opening = next;
    }
    asked.file.unchanged().map_err(ImportError::Source)?;
    let first = firsts.tables().map_err(|error| work.broke(error))?;
    Ok(Looked { found, first })
}

/// Takes the first rows of parts until all have them, or one has far more.
fn first_rows(work: &Work<'_>, mut reading: Reading<'_>, asked: &mut Asked<'_>, firsts: &mut Firsts) -> Result<(), ImportError> {
    loop {
        let goes = match work.wait(reading.step(asked))? {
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
    /// Makes the tables of `parts`, without rows.
    fn begin(
        work: &Work<'_>,
        found: &FoundOwned,
        parts: &[Index<Item, u32>],
        mut sink: impl FnMut(&PartOwned) -> Result<S, SinkError>,
    ) -> Result<Self, ImportError> {
        let asked = |why: &str| module_error(work.listed, ModuleFault::Asked(why.to_owned()));
        if parts.is_empty() {
            return Err(asked("no part of the file is chosen"));
        }
        let mut tables: Vec<Table<S>> = Vec::new();
        for part in parts {
            let at = u16::try_from(part.get()).ok();
            let found = at.and_then(|at| Some((at, found.parts.get(usize::from(at))?)));
            let (at, part) = found.ok_or_else(|| asked("the file does not have such a part"))?;
            if tables.iter().any(|table| table.at == at) {
                return Err(asked("a part of the file is chosen twice"));
            }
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

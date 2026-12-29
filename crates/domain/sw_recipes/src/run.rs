//! The steps of a recipe run one after the other on a table in memory.

use crate::found::{self, BandUnits, Names, cut, put_pairs};
use crate::hand::{Hand, Sent};
use crate::ready::{Ready, ReadyStep};
use crate::{data, saved};
use core::ops::ControlFlow;
use eventfull_core::RunId;
use eventfull_dataset::{ColumnIndex, Columns, DatasetError, HeldTable, OpenDataset, RowCount, TableSource, Values, scan};
use eventfull_store::Store;
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_data::tables::data_error;
use sw_data_api::{
    DataError, RecipeColumnMadeOwned, RecipeTableMadeOwned, RecipeTriedOwned, RecipesErrorOwned, StepsErrorOwned, TRY_ROWS_SHOWN_MAX,
    TRY_TABLES_MAX, TableError,
};
use sw_items::recipe::{RecipeInputOwned, RecipeOwned, RecipeReadOwned, RecipeStepDoneOwned, RecipeTableOwned};
use sw_modules::{StartedBy, Stopping};
use sw_step_run::{GoesIn, proposed};
use sw_step_tries::{AnswerRoom, Caller, Done, ITEMS_BYTES_MAX, Memory, Over, Room, Tell, first_rows, kind_of, said, suits};
use ww_api::prelude::MaxLen;
use ww_si::units::{Item, Row};
use ww_si::{Bytes, Count, Index};

/// On what a recipe runs, and for whom.
pub struct Runs<'a> {
    /// The project.
    pub store: &'a Store,
    /// The path of the table it runs on.
    pub table: &'a str,
    /// Who a program is started for.
    pub by: StartedBy,
    /// The memory that the tables take.
    pub room: &'a Room,
}

/// What a recipe came to. Nothing of it is kept yet.
#[derive(Debug)]
pub struct Ran {
    pub(crate) recipe: RecipeOwned,
    pub(crate) at: Option<String>,
    pub(crate) reads: Vec<RecipeReadOwned>,
    pub(crate) done: Vec<RecipeStepDoneOwned>,
    /// The units of the bands of each step that is done.
    pub(crate) units: Vec<Vec<BandUnits>>,
    /// How many marks each step that is done made, also those there is no room for.
    pub(crate) marks: Vec<Count<Item, u32>>,
    pub(crate) table: HeldTable,
    pub(crate) beside: Vec<(String, HeldTable)>,
}

/// A table that a step refers to by its path.
struct Reference {
    path: String,
    table: HeldTable,
}

/// Where a table that goes in is.
#[derive(Clone, Copy)]
enum Source {
    OnHand,
    Reference(usize),
}

/// A table on its way into a step.
struct Going {
    /// Its place among the inputs the recipe names.
    place: u16,
    input: u16,
    source: Source,
    columns: Vec<(ColumnIndex, u16)>,
}

impl Ready {
    /// Runs the steps on the table `runs` names, until `stopping` says to stop; `tell` hears how far it is.
    ///
    /// It takes as long as the steps do: call it on a thread of its own.
    ///
    /// # Errors
    ///
    /// The table cannot be read, or the first step that made nothing.
    pub fn run(&self, runs: &Runs<'_>, stopping: &Stopping, tell: Tell<'_>) -> Result<Ran, RecipesErrorOwned> {
        let (chain, done) = self.chained(runs, stopping, tell)?;
        let Chain { hand, reads, units, marks, .. } = chain;
        let Hand { table, is_changed, mut beside } = hand;
        // where no step changed the table, its result is what they made, not a copy of it
        let table = if is_changed || beside.is_empty() {
            table
        } else {
            beside.remove(0).1
        };
        Ok(Ran {
            recipe: self.recipe.clone(),
            at: self.at.clone(),
            reads,
            done,
            units,
            marks,
            table,
            beside,
        })
    }

    /// The table on hand after the steps ran on the table at `table` of `store`: what a step after them gets. Nothing is
    /// kept. The steps run for the person at the window, until `stopping` says to stop.
    ///
    /// It takes as long as the steps do: call it on a thread of its own.
    ///
    /// # Errors
    ///
    /// The table cannot be read, or the first step that made nothing.
    pub fn on_hand(&self, store: &Store, table: &str, stopping: &Stopping) -> Result<HeldTable, RecipesErrorOwned> {
        let person = ActorId(0);
        let caller = Caller { id: person, counts_to: person, is_person: true };
        // nobody else counts to this memory, so the limit is that of one try
        let room = Room::new(&Arc::new(Memory::default()), caller);
        let runs = Runs { store, table, by: StartedBy::Person, room: &room };
        let (chain, _) = self.chained(&runs, stopping, &|_, _| {})?;
        Ok(chain.hand.table)
    }

    /// The steps after they ran, and what each found.
    fn chained<'a>(
        &self,
        runs: &'a Runs<'a>,
        stopping: &Stopping,
        tell: Tell<'_>,
    ) -> Result<(Chain<'a>, Vec<RecipeStepDoneOwned>), RecipesErrorOwned> {
        let (table, read) = self::read(runs, runs.table, stopping)?;
        let mut chain = Chain {
            runs,
            hand: Hand::new(table),
            references: Vec::new(),
            reads: vec![read],
            units: Vec::new(),
            marks: Vec::new(),
        };
        let count = count_of(self.steps.len());
        let mut done = Vec::with_capacity(self.steps.len());
        for (at, step) in (0..).map(Index::new).zip(&self.steps) {
            let tell_all = |own: Done, phase: &'static str| tell(share(at, count, own), phase);
            done.push(chain.step(step, stopping, &tell_all)?);
        }
        Ok((chain, done))
    }
}

/// How much of `count` steps or tables is done where the one at `at` is so far.
pub(crate) fn share(at: Index<Item, u32>, count: Count<Item, u32>, own: Done) -> Done {
    let all = at.get().saturating_mul(1_000).saturating_add(u32::from(own.get())) / count.get().max(1);
    Done::try_new(u16::try_from(all).unwrap_or(1_000)).unwrap_or(Done::bounded(1_000))
}

/// The steps under way.
struct Chain<'a> {
    runs: &'a Runs<'a>,
    hand: Hand,
    references: Vec<Reference>,
    reads: Vec<RecipeReadOwned>,
    units: Vec<Vec<BandUnits>>,
    marks: Vec<Count<Item, u32>>,
}

impl Chain<'_> {
    /// Runs `step` on the table on hand, which is what it made after that.
    fn step(&mut self, step: &ReadyStep, stopping: &Stopping, tell: Tell<'_>) -> Result<RecipeStepDoneOwned, RecipesErrorOwned> {
        let going = self.going(step, stopping)?;
        let goes_in: Vec<GoesIn<'_>> = going.iter().map(|going| self.goes_in(going)).collect();
        suits(step.chosen.info(), &goes_in).map_err(|unsuited| {
            let after = u16::try_from(going.len()).unwrap_or(u16::MAX);
            let place = going.get(usize::from(unsuited.table)).map_or(after, |going| going.place);
            step.failed(StepsErrorOwned::Table { table: Index::new(place), why: said(&unsuited.why) })
        })?;
        let made = step.chosen.run(&goes_in, self.runs.by, self.runs.room, stopping, tell);
        let made = made.map_err(|error| match error {
            StepsErrorOwned::Stopped => RecipesErrorOwned::Stopped,
            StepsErrorOwned::Busy => RecipesErrorOwned::Busy,
            why => step.failed(why),
        })?;
        let tables: Vec<Columns> = goes_in.iter().map(|goes_in| goes_in.table.columns().clone()).collect();
        let sent: Vec<Sent> = going
            .iter()
            .map(|going| Sent {
                is_on_hand: matches!(going.source, Source::OnHand),
                columns: going.columns.iter().map(|(column, _)| *column).collect(),
            })
            .collect();
        let came: Vec<Columns> = made.tables.iter().map(|made| made.table.columns().clone()).collect();
        let more = self.hand.take(&sent, made.tables);
        let more = more.map_err(|error| step.failed(StepsErrorOwned::Step { says_reason: said(&error.to_string()) }))?;
        self.runs.room.holds(self.held());
        let names = Names { sent: &sent, tables: &tables, made: &came };
        self.units.push(found::band_units(&names, &made.findings));
        self.marks.push(count_of(made.findings.marks.len()));
        Ok(found::done((step.place, &step.chosen), &names, &made.findings, more))
    }

    /// The tables that go into `step`, each input after those before it, its columns need by need.
    fn going(&mut self, step: &ReadyStep, stopping: &Stopping) -> Result<Vec<Going>, RecipesErrorOwned> {
        let first = [RecipeInputOwned {
            input: Index::new(0),
            table: RecipeTableOwned::OnHand,
            columns: MaxLen::default(),
        }];
        let inputs = if step.inputs.is_empty() { first.as_slice() } else { &step.inputs };
        let mut all = Vec::with_capacity(inputs.len());
        for (place, input) in (0_u16..).zip(inputs) {
            let source = match &input.table {
                RecipeTableOwned::OnHand => Source::OnHand,
                RecipeTableOwned::At(path) => self.reference(path, stopping)?,
                RecipeTableOwned::Unknown(_) => {
                    let why = said("this version does not know where it lies");
                    return Err(step.failed(StepsErrorOwned::Table { table: Index::new(place), why }));
                }
            };
            let columns = self.columns(step, input, source).map_err(|error| {
                let why = said(&error.to_string());
                step.failed(StepsErrorOwned::Table { table: Index::new(place), why })
            })?;
            all.push(Going { place, input: input.input.get(), source, columns });
        }
        all.sort_by_key(|going| going.input);
        Ok(all)
    }

    /// The columns that `input` names, or those that suit best where it names none.
    fn columns(&self, step: &ReadyStep, input: &RecipeInputOwned, source: Source) -> Result<Vec<(ColumnIndex, u16)>, DatasetError> {
        let columns = self.table(source).columns();
        if !input.columns.is_empty() {
            let named = input.columns.iter().map(|column| Ok((columns.find(&column.name)?, column.need.get())));
            let mut named = named.collect::<Result<Vec<_>, DatasetError>>()?;
            named.sort_by_key(|(_, need)| *need);
            return Ok(named);
        }
        // an input that the step does not have is refused after this
        let needs = step.chosen.info().inputs.get(usize::from(input.input.get())).map_or(&[][..], |input| &input.needs);
        let picks = (0_u16..).zip(proposed(needs, columns));
        Ok(picks.flat_map(|(need, picks)| picks.into_iter().map(move |column| (column, need))).collect())
    }

    /// The table at `path`, read once.
    fn reference(&mut self, path: &str, stopping: &Stopping) -> Result<Source, RecipesErrorOwned> {
        if let Some(at) = self.references.iter().position(|reference| reference.path == path) {
            return Ok(Source::Reference(at));
        }
        let (table, read) = read(self.runs, path, stopping)?;
        self.references.push(Reference { path: path.to_owned(), table });
        if !self.reads.contains(&read) {
            self.reads.push(read);
        }
        Ok(Source::Reference(self.references.len() - 1))
    }

    fn table(&self, source: Source) -> &HeldTable {
        match source {
            Source::OnHand => &self.hand.table,
            Source::Reference(at) => &self.references[at].table,
        }
    }

    fn goes_in(&self, going: &Going) -> GoesIn<'_> {
        let path = match going.source {
            Source::OnHand => self.runs.table,
            Source::Reference(at) => &self.references[at].path,
        };
        GoesIn {
            input: going.input,
            name: path.rsplit('/').next().unwrap_or(path).to_owned(),
            table: self.table(going.source),
            columns: going.columns.clone(),
        }
    }

    /// The memory that all tables take which are still needed.
    fn held(&self) -> Bytes<u64> {
        let beside = self.hand.beside.iter().map(|(_, table)| table);
        let references = self.references.iter().map(|reference| &reference.table);
        let all = core::iter::once(&self.hand.table).chain(beside).chain(references);
        all.map(table_bytes).fold(Bytes::new(0), Bytes::saturating_add)
    }
}

fn table_bytes(table: &HeldTable) -> Bytes<u64> {
    let columns = table.columns().places().into_iter().filter_map(|at| table.cells(at).ok());
    columns.map(bytes).fold(Bytes::new(0), Bytes::saturating_add)
}

/// What `values` take in memory.
fn bytes(values: &Values) -> Bytes<u64> {
    let (one, texts) = match values {
        Values::Numbers(_) => (size_of::<f64>(), 0),
        Values::Dates(_) | Values::Times(_) => (size_of::<Option<i64>>(), 0),
        // a shared text has two counts before its bytes
        Values::Texts(texts) => {
            let one = size_of::<Option<Arc<str>>>() + 2 * size_of::<usize>();
            (one, texts.iter().flatten().map(|text| text.len()).sum())
        }
    };
    Bytes::new(u64::try_from(one.saturating_mul(values.len()).saturating_add(texts)).unwrap_or(u64::MAX))
}

/// The rows there are now of the table at `path`, all of them in memory.
fn read(runs: &Runs<'_>, path: &str, stopping: &Stopping) -> Result<(HeldTable, RecipeReadOwned), RecipesErrorOwned> {
    let failed = |error: DatasetError| data(data_error(&error));
    let value = saved::at(runs.store, path)?;
    if saved::recipe_of(&value).is_some() {
        return Err(data(DataError::Table { why: TableError::OtherKind }));
    }
    // by its value: the run that is noted is the one whose cells are read
    let OpenDataset::Table(table) = eventfull_dataset::open_version(runs.store, &value).map_err(failed)? else {
        return Err(data(DataError::Table { why: TableError::OtherKind }));
    };
    let run: RunId = saved::run_of(&value).ok_or(data(DataError::Damaged))?;
    let rows = Count::new(table.all_rows().end.get());
    let cells = cells_of(&*table, runs.room, stopping)?;
    let held = HeldTable::new(table.columns().clone(), table.conditions().clone(), cells).map_err(failed)?;
    let path = MaxLen::new(path.to_owned()).map_err(|_too_long| data(DataError::Damaged))?;
    Ok((held, RecipeReadOwned { path, run, rows }))
}

/// The cells of all rows of `table`, by column, as far as `room` takes them.
fn cells_of(table: &dyn TableSource, room: &Room, stopping: &Stopping) -> Result<Vec<Values>, RecipesErrorOwned> {
    let mut cells: Vec<Values> = table.columns().iter().map(|column| Values::of(&column.kind)).collect();
    let mut has_room = true;
    scan(table, &table.columns().places(), table.all_rows(), |page| {
        let more = page.columns().iter().map(|(_, values)| bytes(values)).fold(Bytes::new(0), Bytes::saturating_add);
        has_room = room.takes(more);
        if !has_room || stopping() {
            return ControlFlow::Break(());
        }
        for (own, (_, values)) in cells.iter_mut().zip(page.columns()) {
            let is_same = own.extend_from(values, 0..values.len());
            debug_assert!(is_same, "a page has cells of the kinds of its columns");
        }
        ControlFlow::Continue(())
    })
    .map_err(|error| data(data_error(&error)))?;
    if stopping() {
        return Err(RecipesErrorOwned::Stopped);
    }
    if !has_room {
        return Err(match room.over() {
            Some(Over::All) => RecipesErrorOwned::Busy,
            Some(Over::One) | None => RecipesErrorOwned::TooLarge,
        });
    }
    Ok(cells)
}

impl Ran {
    /// What it came to, with the first `rows` rows of each table, for an answer. Nothing is kept.
    ///
    /// # Errors
    ///
    /// A table that cannot be read.
    pub fn tried(self, rows: usize) -> Result<RecipeTriedOwned, RecipesErrorOwned> {
        let mut room = AnswerRoom::new(ITEMS_BYTES_MAX);
        let mut own = room.part(2);
        let count = self.done.len();
        let mut done = Vec::with_capacity(count);
        let mut pairs = Vec::with_capacity(count);
        for (at, mut step) in self.done.into_iter().enumerate() {
            pairs.push(core::mem::take(&mut step.band_pairs).into_inner());
            let mut one = own.part(count - at);
            done.push(cut(step, &mut one));
            one.give_back(&mut own);
        }
        own.give_back(&mut room);
        let main = core::iter::once((String::new(), self.table));
        let all: Vec<_> = main.chain(self.beside).collect();
        let shown = all.len().min(TRY_TABLES_MAX);
        let mut tables = Vec::with_capacity(shown);
        for (at, (name, table)) in all.iter().take(shown).enumerate() {
            let mut one = room.part(shown - at);
            tables.push(self::shown(name, table, rows, &mut one).map_err(|error| data(data_error(&error)))?);
            one.give_back(&mut room);
        }
        for (step, pairs) in done.iter_mut().zip(pairs) {
            put_pairs(step, pairs, &mut room);
        }
        Ok(RecipeTriedOwned {
            done: MaxLen::new(done).expect("a recipe has no more steps"),
            tables: MaxLen::new(tables).expect("at most as many were taken"),
            tables_left_out: count_of(all.len() - shown),
        })
    }
}

/// How many items a list of the length `len` has.
pub(crate) fn count_of(len: usize) -> Count<Item, u32> {
    Count::new(u32::try_from(len).unwrap_or(u32::MAX))
}

fn shown(name: &str, table: &HeldTable, rows: usize, room: &mut AnswerRoom) -> Result<RecipeTableMadeOwned, DatasetError> {
    // the rows need room too
    let mut head = room.part(2);
    let columns = table.columns().iter().map(|column| RecipeColumnMadeOwned {
        says_name: said(&column.name),
        says_unit: said(column.unit.symbol()),
        kind: kind_of(&column.kind),
    });
    let (columns, columns_left_out) = head.first(columns);
    head.give_back(room);
    let (rows, rows_left_out) = first_rows(table, columns.len(), rows.min(TRY_ROWS_SHOWN_MAX), room)?;
    Ok(RecipeTableMadeOwned {
        says_name: said(name),
        columns,
        columns_left_out,
        rows,
        rows_left_out,
    })
}

/// How many rows `table` has.
pub(crate) fn rows_of(rows: RowCount) -> Count<Row, u64> {
    Count::new(rows.get())
}

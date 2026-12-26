//! One step run on tables.

use core::fmt;
use core::ops::ControlFlow;
use eventfull_dataset::{ColumnIndex, DatasetError, HeldTable, TableSource};
use eventfull_dataset_blocks::{SentRows, TableBuilder, columns, conditions, sent_conditions, sent_input_columns};
use eventfull_module_api::GroupValueOwned;
use eventfull_step_api::{
    FindingsOwned, InputColumnOwned, InputOwned, OutputColumnOwned, OutputOwned, PlanOwned, Relation, RequestOwned, Rows, StepInfoOwned,
    StepModuleDyn,
};
use eventfull_table_api::{BlockOwned, CellsOwned, KindOwned, ValuesOwned};
use eventfull_table_host::{OwnError, Progress, RowSource, RunError, Stepper};
use futures_lite::future::block_on;
use std::sync::Arc;
use wire_weaver::CallContext;
use ww_si::Bytes;

/// A table that goes into a step.
#[derive(Clone)]
pub struct GoesIn<'a> {
    /// Which input of the step it is, 0 the first.
    pub input: u16,
    /// What the person calls it.
    pub name: String,
    /// Its rows.
    pub table: &'a dyn TableSource,
    /// The columns that go in, each with the need of the input it is for, 0 the first.
    pub columns: Vec<(ColumnIndex, u16)>,
}

/// What a step made.
#[derive(Debug)]
pub struct Made {
    /// The tables, in the order of the plan.
    pub tables: Vec<MadeTable>,
    /// Bands, marks, figures and notes: whether it converged is among the notes.
    pub findings: FindingsOwned,
}

/// A table that came out of a step.
#[derive(Debug)]
pub struct MadeTable {
    /// What the step calls it.
    pub name: String,
    /// Its rows, beside those of the input or on their own.
    pub rows: Rows,
    /// The table.
    pub table: HeldTable,
    /// What each column is to those that went in: in its place, taken from it, or over it.
    pub relations: Vec<Relation>,
}

/// Why a step made nothing.
#[derive(Debug)]
pub enum StepError {
    /// The step, or the app beside it.
    Run(RunError),
    /// A table cannot go in, or what came out is none.
    Table(DatasetError),
}

impl fmt::Display for StepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Run(error) => write!(f, "{error}"),
            Self::Table(error) => write!(f, "{error}"),
        }
    }
}

impl core::error::Error for StepError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Run(error) => Some(error),
            Self::Table(error) => Some(error),
        }
    }
}

impl From<RunError> for StepError {
    fn from(error: RunError) -> Self {
        Self::Run(error)
    }
}

impl From<DatasetError> for StepError {
    fn from(error: DatasetError) -> Self {
        Self::Table(error)
    }
}

/// What the step `info` of `module` would make of `tables`. No row is read.
///
/// It waits for a module that is a program: never call it in a frame of the native app.
///
/// # Errors
///
/// [RunError::Module] with why the step cannot work on them; else what failed.
pub fn plan(
    module: &dyn StepModuleDyn,
    info: &StepInfoOwned,
    tables: &[GoesIn<'_>],
    settings: Vec<GroupValueOwned>,
) -> Result<PlanOwned, StepError> {
    let request = request(info, tables, &sent(tables), settings)?;
    Ok(block_on(Stepper::new(module, &CallContext::local(), info).check(&request))?)
}

/// Runs the step `info` of `module` on `tables`. `pace` is told the progress many times a second; [ControlFlow::Break]
/// stops the run.
///
/// It takes as long as the step does: call it on a thread of its own. On the web it holds the frame.
///
/// # Errors
///
/// Those of [run_within].
pub fn run(
    module: &dyn StepModuleDyn,
    info: &StepInfoOwned,
    tables: &[GoesIn<'_>],
    settings: Vec<GroupValueOwned>,
    pace: &dyn Fn(Progress) -> ControlFlow<()>,
) -> Result<Made, StepError> {
    run_within(module, info, tables, settings, &|_| true, pace)
}

/// [run], within the memory that `takes` gives: before the rows of each block are kept it is told how many bytes they take in
/// memory, and `false` ends the run.
///
/// It takes as long as the step does: call it on a thread of its own. On the web it holds the frame.
///
/// # Errors
///
/// [RunError::Stopped] when `pace` stopped it, [RunError::Module] with why the step cannot work on them, [RunError::Sink] when
/// `takes` gave no more; else what failed.
pub fn run_within(
    module: &dyn StepModuleDyn,
    info: &StepInfoOwned,
    tables: &[GoesIn<'_>],
    settings: Vec<GroupValueOwned>,
    takes: &dyn Fn(Bytes<u64>) -> bool,
    pace: &dyn Fn(Progress) -> ControlFlow<()>,
) -> Result<Made, StepError> {
    // one look at the length of each table: one that grows sends the rows the request names
    let sent = sent(tables);
    let request = request(info, tables, &sent, settings)?;
    let cx = CallContext::local();
    let stepper = Stepper::new(module, &cx, info);
    let plan = block_on(stepper.check(&request))?;
    let mut builders = plan.tables.iter().map(builder).collect::<Result<Vec<_>, _>>()?;
    let mut sources: Vec<Box<dyn RowSource + '_>> = sent.into_iter().map(source).collect();
    let mut sink = |block: BlockOwned| -> Result<(), OwnError> {
        let builder = builders.get_mut(usize::from(block.table)).ok_or("a block of no table")?;
        let output = plan.tables.get(usize::from(block.table)).ok_or("a block of no table")?;
        if !takes(held(&block, output)) {
            return Err("it takes more memory than there is for it".into());
        }
        Ok(builder.add(&block)?)
    };
    let findings = block_on(stepper.run(&request, &plan, &mut sources, &mut sink, pace))?;
    let made = plan.tables.into_iter().zip(builders).map(|(output, builder)| finished(output, builder));
    Ok(Made { tables: made.collect::<Result<_, _>>()?, findings })
}

/// The table that `output` describes, with the rows that came for it.
fn finished(output: OutputOwned, builder: TableBuilder) -> Result<MadeTable, DatasetError> {
    Ok(MadeTable {
        name: output.name,
        rows: output.rows,
        table: builder.finish()?,
        relations: output.columns.iter().map(|column| column.relation).collect(),
    })
}

/// The columns of `goes_in` in the order they are sent.
fn picked(goes_in: &GoesIn<'_>) -> Vec<ColumnIndex> {
    goes_in.columns.iter().map(|(column, _)| *column).collect()
}

/// The rows of each table, as many as it has now.
fn sent<'a>(tables: &[GoesIn<'a>]) -> Vec<SentRows<'a>> {
    tables.iter().map(|goes_in| SentRows::new(goes_in.table, picked(goes_in))).collect()
}

fn source(mut rows: SentRows<'_>) -> Box<dyn RowSource + '_> {
    Box::new(move || rows.next_rows().map_err(OwnError::from))
}

/// The bytes the rows of `block` take in memory as rows of `output`, whose choices are kept as texts.
fn held(block: &BlockOwned, output: &OutputOwned) -> Bytes<u64> {
    const NUMBER: usize = size_of::<f64>();
    const DATE: usize = size_of::<Option<i64>>();
    // a shared text has two counts before its bytes
    const TEXT: usize = size_of::<Option<Arc<str>>>() + 2 * size_of::<usize>();
    let bytes = |(cells, column): (&CellsOwned, &OutputColumnOwned)| {
        let (one, texts) = match (&cells.values, &column.column.kind) {
            (ValuesOwned::Texts { bytes, .. }, _) => (TEXT, bytes.len()),
            (ValuesOwned::Choices(places), KindOwned::Choice { choices }) => {
                let len = |place: &u16| choices.get(usize::from(*place)).map_or(0, |choice| choice.len());
                (TEXT, places.iter().map(len).sum())
            }
            (ValuesOwned::Dates(_), _) => (DATE, 0),
            _ => (NUMBER, 0),
        };
        one.saturating_mul(cells.values.len()).saturating_add(texts)
    };
    let all = block.columns.iter().zip(&output.columns).map(bytes).fold(0, usize::saturating_add);
    Bytes::new(u64::try_from(all).unwrap_or(u64::MAX))
}

fn builder(output: &OutputOwned) -> Result<TableBuilder, DatasetError> {
    let described: Vec<_> = output.columns.iter().map(|column| column.column.clone()).collect();
    Ok(TableBuilder::new(columns(&described)?, conditions(&output.conditions)?))
}

fn request(
    info: &StepInfoOwned,
    tables: &[GoesIn<'_>],
    sent: &[SentRows<'_>],
    settings: Vec<GroupValueOwned>,
) -> Result<RequestOwned, DatasetError> {
    let tables = tables.iter().zip(sent).map(|(goes_in, rows)| {
        let columns = sent_input_columns(goes_in.table.columns(), &picked(goes_in))?;
        let needs = goes_in.columns.iter().map(|(_, need)| *need);
        Ok(InputOwned {
            input: goes_in.input,
            name: goes_in.name.clone(),
            columns: columns.into_iter().zip(needs).map(|(column, need)| InputColumnOwned { need, column }).collect(),
            conditions: sent_conditions(goes_in.table.conditions()),
            rows: rows.rows(),
        })
    });
    Ok(RequestOwned {
        step: info.id.clone(),
        tables: tables.collect::<Result<_, DatasetError>>()?,
        settings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_table_api::{ColumnOwned, Role, Stored};

    fn column(kind: KindOwned) -> OutputColumnOwned {
        let column = ColumnOwned {
            name: "Made".into(),
            unit: String::new(),
            role: Role::Label,
            kind,
        };
        OutputColumnOwned { column, relation: Relation::New }
    }

    /// Few bytes of a block may take many in memory, and those count.
    #[test]
    fn a_block_costs_what_its_cells_take_in_memory() {
        let output = OutputOwned {
            name: "Made".into(),
            rows: Rows::Own { rows: None },
            columns: vec![
                column(KindOwned::Number { stored: Stored::U8 }),
                column(KindOwned::Choice { choices: vec!["a".into(), "b".repeat(200)] }),
                column(KindOwned::Text),
            ],
            conditions: vec![],
        };
        let some = |values| CellsOwned { missing: Vec::new(), values };
        let texts = CellsOwned::texts(["x".repeat(1000).as_str(), ""].map(Some)).expect("few texts");
        let columns = vec![some(ValuesOwned::U8(vec![1, 2])), some(ValuesOwned::Choices(vec![0, 1])), texts];
        let block = BlockOwned { table: 0, columns };
        assert!(block.size() < 1100, "{} bytes come", block.size());
        let bytes = held(&block, &output).get();
        assert!((2 * 8 + 201 + 1000..1400).contains(&bytes), "{bytes}");
    }
}

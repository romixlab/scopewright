//! What a family reads of its tables: whether each can be drawn, and how far each is from one of them. All of it may
//! wait for a disk, so it runs through a [Reading](crate::reading::Reading).

use eventfull_dataset::{HeldTable, RowCount, TableSource};
use eventfull_dataset_view::{Across, Difference, Method, PlotData, PlotSpec, Table};
use std::sync::Arc;

/// How the reference is read between its rows.
pub(super) const METHOD: Method = Method::Linear;
/// Most rows that are compared at once, those of the reference and of every other table together: a difference is held
/// in memory, 16 bytes to a row.
const COMPARED_MAX: RowCount = RowCount::new(8_000_000);
/// How wide a plot is taken for, in points, to find out whether a table can be drawn: its rows are read all the same.
const TRIED_WIDTH: u32 = 64;
/// The most characters shown of why a read failed.
const REASON_CHARS_MAX: usize = 240;

/// A reason that may hold the names of a stranger, bounded and fit to show.
pub(super) fn reason(why: &str) -> String {
    let mut chars = why.chars();
    let mut shown = sw_panels::shown(&chars.by_ref().take(REASON_CHARS_MAX).collect::<String>());
    if chars.next().is_some() {
        shown.push('…');
    }
    shown
}

/// The columns that a plot of `spec` reads, by name.
pub(super) fn columns_of(spec: &PlotSpec) -> Vec<String> {
    let across = match &spec.across {
        Across::Rows => None,
        Across::Column(name) => Some(name.clone()),
    };
    across.into_iter().chain(spec.curves.iter().map(|curve| curve.column.clone())).collect()
}

/// Which tables can be drawn.
pub(super) struct Tried {
    /// The columns that were read, as [columns_of] gives them.
    pub(super) columns: Vec<String>,
    /// Why a table can't be drawn, or `None`; one for each table in the order given.
    pub(super) failed: Vec<Option<String>>,
}

/// Reads what a plot of `spec` needs of each of `sources`, one by one: read together, one that fails would take the
/// others with it.
pub(super) fn try_each(sources: &[Arc<dyn TableSource>], spec: &PlotSpec) -> Tried {
    let failed = sources.iter().map(|source| {
        let table = Table { name: "", source: &**source };
        PlotData::read(&[table], spec, TRIED_WIDTH).err().map(|error| reason(&error.to_string()))
    });
    Tried { columns: columns_of(spec), failed: failed.collect() }
}

/// What is compared, and to which.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Question {
    /// The member that the others are compared to.
    pub(super) reference: usize,
    /// The name of the column.
    pub(super) column: String,
}

/// How far one table is from the reference.
pub(super) struct Apart {
    /// A row for each row of the table, in its order.
    pub(super) table: Arc<HeldTable>,
    /// Its rows beyond the reference's ends, which have no difference.
    pub(super) beyond: RowCount,
}

/// The differences of some members to the reference.
pub(super) struct Aparts {
    /// How many rows the reference had.
    pub(super) reference_rows: RowCount,
    /// Each member compared: its difference, or why there is none.
    pub(super) each: Vec<(usize, Result<Apart, String>)>,
}

impl Aparts {
    /// What came of the member `at`; `None` where it was not compared.
    pub(super) fn of(&self, at: usize) -> Option<&Result<Apart, String>> {
        self.each.iter().find(|(member, _)| *member == at).map(|(_, apart)| apart)
    }
}

/// The answer to a [Question].
pub(super) struct Compared {
    pub(super) question: Question,
    /// The differences, or why the reference can't be read.
    pub(super) outcome: Result<Aparts, String>,
}

/// Works out the difference of each of `others` to `reference`.
pub(super) fn compare(question: Question, reference: &dyn TableSource, others: &[(usize, Arc<dyn TableSource>)]) -> Compared {
    let column = question.column.as_str();
    let reference_rows = reference.row_count();
    let mut taken = reference_rows;
    let mut each = Vec::with_capacity(others.len());
    for (at, table) in others {
        let with_it = RowCount::new(taken.get().saturating_add(table.row_count().get()));
        if with_it > COMPARED_MAX {
            let max = COMPARED_MAX.get();
            let why = format!("the ticked tables have more than {max} rows together. Untick some and read again");
            each.push((*at, Err(why)));
            continue;
        }
        let apart = Difference::of(&**table, reference, column, METHOD);
        if apart.is_ok() {
            taken = with_it;
        }
        let apart = apart.map(|made| Apart { table: Arc::new(made.table), beyond: made.beyond });
        each.push((*at, apart.map_err(|error| reason(&error.to_string()))));
    }
    // Where all failed it may be the reference that can't be read: then that is said once.
    let is_read = each.iter().any(|(_, apart)| apart.is_ok()) || reference_rows > COMPARED_MAX;
    let failed = if is_read {
        None
    } else {
        Difference::of(reference, reference, column, METHOD).err()
    };
    let outcome = match failed {
        Some(error) => Err(reason(&error.to_string())),
        None => Ok(Aparts { reference_rows, each }),
    };
    Compared { question, outcome }
}

//! The reader of an import as the app asks it, in a process or in place, and what of its answers can be true.

use super::convert::{choices_in, failure_in};
#[cfg(any(target_arch = "wasm32", feature = "test-support"))]
use super::desk::{Desk, Work};
use super::error::{ImportError, nonsense};
#[cfg(not(target_arch = "wasm32"))]
use super::lane::Lane;
use super::message::{AnswerOwned, CellsOwned, RequestOwned, rows};
use eventfull_dataset::Values;
use std::sync::Arc;
use sw_data_api::{CsvChoicesOwned, GuessOf, ImportPreviewOwned, PREVIEW_COLUMNS_MAX};
use sw_import_csv::{BLOCK_CELLS_MAX, Kind, RowCount};
use ww_si::Bytes;
use ww_si::units::Item;

/// The reader of one import.
pub(crate) enum Talk {
    /// In a process of its own.
    #[cfg(not(target_arch = "wasm32"))]
    Process(Lane),
    /// In this one, a bounded piece of work at a time.
    #[cfg(any(target_arch = "wasm32", feature = "test-support"))]
    Here(Desk),
}

impl Talk {
    /// Sends `request`, without waiting. Every answer to the last one must have come.
    pub(crate) fn ask(&mut self, request: RequestOwned) -> Result<(), ImportError> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Process(lane) => lane.ask(&request),
            #[cfg(any(target_arch = "wasm32", feature = "test-support"))]
            Self::Here(desk) => {
                desk.ask(request);
                Ok(())
            }
        }
    }

    /// The next answer; `None` when none came for a moment. A reader that refuses or fails is the error it says.
    pub(crate) fn hear(&mut self) -> Result<Option<AnswerOwned>, ImportError> {
        let heard = match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Process(lane) => lane.hear()?,
            #[cfg(any(target_arch = "wasm32", feature = "test-support"))]
            Self::Here(desk) => match desk.work() {
                Work::Said(answer) => Some(answer),
                Work::Goes => None,
                Work::Waits => return Err(nonsense("it has nothing to answer")),
            },
        };
        match heard {
            Some(AnswerOwned::Refused { reason }) => Err(ImportError::Refused(reason.into_inner())),
            Some(AnswerOwned::Failed { why }) => Err(ImportError::Csv(failure_in(why)?)),
            Some(AnswerOwned::Unknown(_)) => Err(nonsense("its answer is of a later version")),
            heard => Ok(heard),
        }
    }
}

/// The cells of each column of `kinds`, once the block follows `had` rows and `sent` bytes can hold its rows.
///
/// # Errors
///
/// [ImportError::Nonsense].
pub(crate) fn values_of(cells: CellsOwned, kinds: &[Kind], had: RowCount, sent: Bytes<u64>) -> Result<Vec<Values>, ImportError> {
    if cells.first.get() != had.get() {
        return Err(nonsense(format_args!("its rows go on at {} instead of {}", cells.first.get(), had.get())));
    }
    let len = usize::try_from(cells.rows.get()).unwrap_or(usize::MAX);
    let count = |is: fn(Kind) -> bool| kinds.iter().filter(|kind| is(**kind)).count().checked_mul(len);
    let is_right = count(|_| true).is_some_and(|all| (1..=BLOCK_CELLS_MAX).contains(&all))
        && count(|kind| kind == Kind::Number) == Some(cells.numbers.len())
        && count(|kind| matches!(kind, Kind::Date(_))) == Some(cells.dates.len())
        && count(|kind| kind == Kind::Text) == Some(cells.texts.len());
    if !is_right {
        return Err(nonsense("the cells of its rows are not those of the columns"));
    }
    // each row has a character and a line end, the last may have none
    if had.get().saturating_add(rows(len).get()) > sent.get().div_ceil(2) {
        return Err(nonsense("it gives more rows than the file can hold"));
    }
    let mut numbers = cells.numbers.into_inner().into_iter();
    let mut dates = cells.dates.into_inner().into_iter();
    let mut texts = cells
        .texts
        .into_inner()
        .into_iter()
        .map(|text| Some(text.into_inner()).filter(|text| !text.is_empty()));
    let values = kinds.iter().map(|kind| match kind {
        Kind::Number => Values::Numbers(numbers.by_ref().take(len).collect()),
        Kind::Date(_) => Values::Dates(dates.by_ref().take(len).collect()),
        Kind::Text => Values::Texts(texts.by_ref().take(len).map(|text| text.map(Arc::from)).collect()),
    });
    Ok(values.collect())
}

/// Whether `preview` answers the question of `given`, and points at nothing that is not in it.
///
/// # Errors
///
/// [ImportError::Nonsense].
pub(crate) fn check_preview(preview: &ImportPreviewOwned, given: Option<&CsvChoicesOwned>) -> Result<(), ImportError> {
    let choices = &preview.choices;
    if given.is_some_and(|given| !is_as_given(choices, given)) {
        return Err(nonsense("it reads the file with other choices"));
    }
    if let Err(error) = choices_in(choices) {
        return Err(nonsense(format_args!("its choices are none: {error}")));
    }
    if is_consistent(preview) {
        Ok(())
    } else {
        Err(nonsense("its preview contradicts itself"))
    }
}

/// Whether `choices` are those `given`; where these have no columns, any columns were asked for.
fn is_as_given(choices: &CsvChoicesOwned, given: &CsvChoicesOwned) -> bool {
    let columns = if given.columns.is_empty() {
        &given.columns
    } else {
        &choices.columns
    };
    CsvChoicesOwned { columns: columns.clone(), ..choices.clone() } == *given
}

/// Whether the rows, the reasons and the column of times of `preview` fit the columns of its choices.
fn is_consistent(preview: &ImportPreviewOwned) -> bool {
    let choices = &preview.choices;
    let columns = choices.columns.len();
    let shown = columns.min(PREVIEW_COLUMNS_MAX);
    let is_column = |at: ww_si::Index<Item, u32>| u64::from(at.get()) < columns as u64;
    let is_known = |of: GuessOf| match of {
        GuessOf::Kind(at) | GuessOf::Role(at) => is_column(at),
        GuessOf::Unknown(_) => false,
        _ => true,
    };
    preview.rows.iter().all(|row| row.cells.len() == shown && row.line >= choices.first)
        && u64::from(preview.left_out.get()) == (columns - shown) as u64
        && preview.guesses.iter().all(|guess| is_known(guess.of))
        && preview.times.as_ref().is_none_or(|times| is_column(times.column))
}

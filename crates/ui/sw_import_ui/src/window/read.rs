//! How the text is read: the guess, what the person corrected of it, and its first rows.

use super::Due;
use super::columns::{self, Column, Problem, Role};
use std::collections::{BTreeMap, BTreeSet};
use sw_data_api::{
    CsvChoicesOwned, CsvDecimal, CsvEncoding, CsvKind, CsvQuote, CsvSeparator, GuessOf, GuessSure, ImportPreviewOwned, PreviewRowOwned,
    TimesColumnOwned,
};
use ww_api::prelude::MaxLen;
use ww_si::units::{Item, Line};
use ww_si::{Bytes, Count, Index, Minutes};

/// A line of the text, 0 the first.
type LineIndex = Index<Line, u64>;

/// The bytes a number or a date takes in a table.
const NUMBER_BYTES: usize = 8;

/// A part of the choices that is guessed or corrected. Those of a column carry its place, 0 the first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Part {
    Encoding,
    Separator,
    Quote,
    Decimal,
    Comment,
    Head,
    Units,
    First,
    Clock,
    Name(usize),
    Unit(usize),
    Kind(usize),
    Role(usize),
    Kept(usize),
}

impl Part {
    const fn is_of_column(self) -> bool {
        matches!(self, Self::Name(_) | Self::Unit(_) | Self::Kind(_) | Self::Role(_) | Self::Kept(_))
    }

    fn of(guess: GuessOf) -> Option<Self> {
        Some(match guess {
            GuessOf::Encoding => Self::Encoding,
            GuessOf::Separator => Self::Separator,
            GuessOf::Quote => Self::Quote,
            GuessOf::Decimal => Self::Decimal,
            GuessOf::Head => Self::Head,
            GuessOf::Units => Self::Units,
            GuessOf::Kind(_) | GuessOf::Role(_) | GuessOf::Unknown(_) => return Self::of_column(guess),
        })
    }

    /// The part of a column `guess` is about; `None` for a choice this version does not have.
    fn of_column(guess: GuessOf) -> Option<Self> {
        let place = |column: Index<Item, u32>| usize::try_from(column.get()).ok();
        match guess {
            GuessOf::Kind(column) => place(column).map(Self::Kind),
            GuessOf::Role(column) => place(column).map(Self::Role),
            _ => None,
        }
    }
}

/// Why a part was guessed as it was, ready to show.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Guess {
    why: String,
    sure: GuessSure,
    other: Option<String>,
}

/// A correction of a column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Correction {
    Name(String),
    Unit(String),
    Kind(CsvKind),
    Role(Role),
    Kept(bool),
}

/// The lines a person or the guess meant. A head further down moves the first row and leaves out the units, and one
/// further up again gives both back.
#[derive(Debug, Clone, Copy)]
struct Meant {
    first: LineIndex,
    units: Option<LineIndex>,
}

/// How the text is read.
pub(super) struct Read {
    /// The choices of the whole text; their columns are always none, [Self::columns] has them.
    pub(super) text: CsvChoicesOwned,
    meant: Meant,
    columns: Vec<Column>,
    problems: Vec<Option<Problem>>,
    /// Why the columns make no table, the first of the reasons.
    problem: Option<(Option<usize>, String)>,
    guesses: BTreeMap<Part, Guess>,
    corrected: BTreeSet<Part>,
    rows: Vec<PreviewRowOwned>,
    left_out: Count<Item, u32>,
    times: Option<TimesColumnOwned>,
    /// The cells of the rows that do not fit a column kept.
    refused: usize,
    /// What was typed last and not taken, and why. Nothing is taken in until the person chose something else or saw it.
    pub(super) not_taken: Option<String>,
    /// The column the list scrolls to in the next frame.
    pub(super) go_to: Option<usize>,
}

impl Read {
    /// What the first preview guessed.
    pub fn new(preview: ImportPreviewOwned) -> Self {
        let guesses = guesses(&preview);
        let mut text = preview.choices;
        let columns = columns::read(&core::mem::take(&mut *text.columns));
        let mut read = Self {
            meant: Meant { first: text.first, units: text.units },
            text,
            columns,
            problems: Vec::new(),
            problem: None,
            guesses,
            corrected: BTreeSet::new(),
            rows: preview.rows.into_inner(),
            left_out: preview.left_out,
            times: preview.times,
            refused: 0,
            not_taken: None,
            go_to: None,
        };
        read.check();
        read
    }

    /// Where a person starts whose text could not be guessed: what most texts are, no column and no row.
    pub fn blank() -> Self {
        Self::new(ImportPreviewOwned {
            choices: CsvChoicesOwned {
                encoding: CsvEncoding::Utf8,
                separator: CsvSeparator::Comma,
                quote: CsvQuote::Double,
                decimal: CsvDecimal::Point,
                grouping: None,
                comment: None,
                head: Some(Index::new(0)),
                units: None,
                first: Index::new(1),
                columns: MaxLen::default(),
                utc_offset: Minutes::new(0),
            },
            rows: MaxLen::default(),
            left_out: Count::new(0),
            guesses: MaxLen::default(),
            times: None,
        })
    }

    /// Takes the rows of a later preview, and its columns where they were `guessed` again. What was corrected stays, but
    /// for the columns of a text that has another number of them now. Answers whether the rows were read with other
    /// kinds than the columns have now.
    pub fn take(&mut self, preview: ImportPreviewOwned, guessed: bool) -> bool {
        let mut is_older = false;
        if guessed {
            let mut columns = columns::read(&preview.choices.columns);
            if columns.len() == self.columns.len() {
                is_older = self.correct_again(&mut columns);
            } else {
                self.corrected.retain(|part| !part.is_of_column());
            }
            self.columns = columns;
            self.guesses.retain(|part, _| !part.is_of_column());
            self.guesses.extend(guesses(&preview).into_iter().filter(|(part, _)| part.is_of_column()));
        }
        self.rows = preview.rows.into_inner();
        self.left_out = preview.left_out;
        self.times = preview.times;
        self.check();
        is_older
    }

    /// Puts what was corrected into `columns`, guessed again. Answers whether a kind changed.
    fn correct_again(&self, columns: &mut [Column]) -> bool {
        let mut is_older = false;
        for part in &self.corrected {
            let (Part::Name(at) | Part::Unit(at) | Part::Kind(at) | Part::Role(at) | Part::Kept(at)) = *part else {
                continue;
            };
            let (Some(new), Some(old)) = (columns.get_mut(at), self.columns.get(at)) else {
                continue;
            };
            match part {
                Part::Name(_) => new.name.clone_from(&old.name),
                Part::Unit(_) => new.unit.clone_from(&old.unit),
                Part::Role(_) => new.role = old.role,
                Part::Kept(_) => new.is_kept = old.is_kept,
                _ => {
                    is_older |= new.kind != old.kind;
                    new.kind = old.kind;
                }
            }
        }
        is_older
    }

    /// Finds again what depends on the columns and the rows. It reads each column and at most the rows of a preview.
    fn check(&mut self) {
        self.problems = columns::problems(&self.columns);
        let first = self.problems.iter().enumerate().find_map(|(at, problem)| Some((at, (*problem)?)));
        self.problem = if let Some((at, problem)) = first {
            Some((Some(at), format!("Column {}: {}", at.saturating_add(1), problem.text())))
        } else if self.columns.is_empty() {
            Some((None, "No column was found".to_owned()))
        } else if !self.columns.iter().any(|column| column.is_kept) {
            Some((None, "No column is kept. Keep at least one".to_owned()))
        } else {
            None
        };
        let refused = |row: &PreviewRowOwned| {
            let cells = row.cells.iter().zip(&self.columns);
            cells.filter(|(cell, column)| cell.is_refused && column.is_kept).count()
        };
        self.refused = self.rows.iter().map(refused).sum();
    }

    /// Corrects column `at`. Answers the preview that needs.
    pub fn correct(&mut self, at: usize, correction: Correction) -> Option<Due> {
        let column = self.columns.get_mut(at)?;
        let (part, due) = match correction {
            Correction::Name(name) => {
                column.name = name;
                (Part::Name(at), None)
            }
            Correction::Unit(unit) => {
                column.unit = unit;
                (Part::Unit(at), None)
            }
            Correction::Kind(kind) => {
                let due = (column.kind != kind).then_some(Due::Rows);
                column.kind = kind;
                (Part::Kind(at), due)
            }
            Correction::Role(role) => {
                column.role = role;
                (Part::Role(at), None)
            }
            Correction::Kept(is_kept) => {
                column.is_kept = is_kept;
                (Part::Kept(at), None)
            }
        };
        self.corrected.insert(part);
        self.check();
        due
    }

    /// Keeps every column, or none.
    pub fn keep_all(&mut self, is_kept: bool) {
        for (at, column) in self.columns.iter_mut().enumerate() {
            column.is_kept = is_kept;
            self.corrected.insert(Part::Kept(at));
        }
        self.check();
    }

    /// Puts the names on `head`, or on no line. The rows begin below it, and a line of units stands between the two or
    /// nowhere.
    pub fn set_head(&mut self, head: Option<LineIndex>) {
        let Meant { first, units } = self.meant;
        self.text.head = head;
        self.text.first = head.map_or(first, |head| first.max(Index::new(head.get().saturating_add(1))));
        self.text.units = units.filter(|units| head.is_none_or(|head| *units > head));
        self.chosen(Part::Head);
    }

    /// Begins the rows at `first`.
    pub fn set_first(&mut self, first: LineIndex) {
        self.meant.first = first;
        self.text.first = first;
        self.chosen(Part::First);
    }

    /// Reads the units from the line `units`, or from none.
    pub fn set_units(&mut self, units: Option<LineIndex>) {
        self.meant.units = units;
        self.text.units = units;
        self.chosen(Part::Units);
    }

    /// Notes that the person chose `part` themself.
    pub fn chosen(&mut self, part: Part) {
        self.corrected.insert(part);
    }

    pub fn is_corrected(&self) -> bool {
        !self.corrected.is_empty()
    }

    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// What is wrong with column `at`.
    pub fn problem_of(&self, at: usize) -> Option<Problem> {
        self.problems.get(at).copied().flatten()
    }

    /// Why the columns make no table.
    pub fn problem(&self) -> Option<String> {
        self.problem.as_ref().map(|(_, why)| why.clone())
    }

    /// The first column something is wrong with.
    pub fn problem_at(&self) -> Option<usize> {
        self.problem.as_ref().and_then(|(at, _)| *at)
    }

    /// Why the text can't be read under the choices of the whole of it.
    pub fn layout_problem(&self) -> Option<&'static str> {
        self.unknown().or_else(|| self.lines_problem())
    }

    /// The choice that is one of a later version.
    const fn unknown(&self) -> Option<&'static str> {
        if matches!(self.text.encoding, CsvEncoding::Unknown(_)) {
            Some("This version does not know the encoding. Pick one")
        } else if matches!(self.text.separator, CsvSeparator::Unknown(_)) {
            Some("This version does not know the separator. Pick one")
        } else if matches!(self.text.decimal, CsvDecimal::Unknown(_)) {
            Some("This version does not know the decimal sign. Pick one")
        } else if matches!(self.text.quote, CsvQuote::Unknown(_)) {
            Some("This version does not know the quotes. Pick them below \"Quotes, comments\"")
        } else {
            None
        }
    }

    /// Why the lines chosen can't be.
    fn lines_problem(&self) -> Option<&'static str> {
        let is_below = |line: Option<LineIndex>| line.is_some_and(|line| line >= self.text.first);
        if is_below(self.text.head) {
            Some("The line with the names has to stand above the first row")
        } else if is_below(self.text.units) {
            Some("The line with the units has to stand above the first row")
        } else {
            None
        }
    }

    pub fn rows(&self) -> &[PreviewRowOwned] {
        &self.rows
    }

    /// The columns right of the cells shown.
    pub const fn left_out(&self) -> Count<Item, u32> {
        self.left_out
    }

    /// How many cells of the rows do not fit their column.
    pub const fn refused(&self) -> usize {
        self.refused
    }

    pub const fn times(&self) -> Option<&TimesColumnOwned> {
        self.times.as_ref()
    }

    /// Whether the column that says when is kept.
    pub fn keeps_times(&self) -> bool {
        let at = self.times.as_ref().and_then(|times| usize::try_from(times.column.get()).ok());
        at.and_then(|at| self.columns.get(at)).is_some_and(|column| column.is_kept)
    }

    /// Whether column `at` came without its cells and without a reason, and nobody chose its kind.
    pub fn is_unseen(&self, at: usize) -> bool {
        let left_out = usize::try_from(self.left_out.get()).unwrap_or(usize::MAX);
        let is_left_out = at >= self.columns.len().saturating_sub(left_out);
        is_left_out && !self.guesses.contains_key(&Part::Kind(at)) && !self.corrected.contains(&Part::Kind(at))
    }

    /// Which column says when each row was taken, and why.
    pub fn times_text(&self) -> Option<String> {
        let times = self.times.as_ref()?;
        Some(format!(
            "Column {} says when: {}.",
            u64::from(times.column.get()).saturating_add(1),
            sw_panels::shown(times.why.as_str())
        ))
    }

    /// The choices of the whole text, without a column.
    pub fn without_columns(&self) -> CsvChoicesOwned {
        self.text.clone()
    }

    /// All choices; the error is a sentence.
    pub fn choices(&self) -> Result<CsvChoicesOwned, String> {
        Ok(CsvChoicesOwned { columns: columns::written(&self.columns)?, ..self.text.clone() })
    }

    /// `about` with why `part` is as it is.
    pub fn about(&self, part: Part, about: &str) -> String {
        let Some(guess) = self.guesses.get(&part) else {
            return about.to_owned();
        };
        let why = &guess.why;
        if self.corrected.contains(&part) {
            return format!("{about} You chose this. The guess went by this: {why}.");
        }
        let sure = match guess.sure {
            GuessSure::Sure => "It is sure",
            GuessSure::Likely => "It is likely",
            GuessSure::Open => "It is open, so look at it",
            GuessSure::Unknown(_) => "This version does not know how sure it is, so look at it",
        };
        let other = guess.other.as_ref().map(|other| format!(" Or: {other}.")).unwrap_or_default();
        format!("{about} Guessed: {why}. {sure}.{other}")
    }

    /// What else `part` may be, while its guess is open and nobody chose.
    pub fn open(&self, part: Part) -> Option<String> {
        let guess = self
            .guesses
            .get(&part)
            .filter(|guess| matches!(guess.sure, GuessSure::Open | GuessSure::Unknown(_)) && !self.corrected.contains(&part))?;
        let why = &guess.why;
        Some(guess.other.as_ref().map_or_else(|| format!("{why}."), |other| format!("{why}. Or: {other}.")))
    }

    /// About how many bytes a text of `size` takes as a table, going by the rows here; `None` without a row.
    pub fn stored(&self, size: Bytes<u64>) -> Option<Bytes<u64>> {
        let in_file = |text: &str| len_in_file(self.text.encoding, text);
        let (mut read, mut stored) = (0_usize, 0_usize);
        for (cell, column) in self.rows.iter().flat_map(|row| row.cells.iter().zip(&self.columns)) {
            // each cell has a separator or a line end behind it
            read = read.saturating_add(in_file(&cell.text)).saturating_add(in_file(","));
            stored = stored.saturating_add(match column.kind {
                _ if !column.is_kept => 0,
                // a kind not known counts as its text; it is not taken in before a person picked another
                CsvKind::Text | CsvKind::Unknown(_) => cell.text.len(),
                CsvKind::Number
                | CsvKind::IsoDate
                | CsvKind::DayFirstDate
                | CsvKind::MonthFirstDate
                | CsvKind::UnixSeconds
                | CsvKind::UnixMillis => NUMBER_BYTES,
            });
        }
        let (read, stored) = (u128::try_from(read).ok()?, u128::try_from(stored).ok()?);
        let whole = u128::from(size.get()).checked_mul(stored)?.checked_div(read)?;
        u64::try_from(whole).ok().map(Bytes::new)
    }
}

/// How many bytes `text` has in a file of `encoding`.
fn len_in_file(encoding: CsvEncoding, text: &str) -> usize {
    match encoding {
        CsvEncoding::Utf16Le | CsvEncoding::Utf16Be => text.encode_utf16().count().saturating_mul(2),
        CsvEncoding::Windows1252 => text.chars().count(),
        CsvEncoding::Utf8 | CsvEncoding::Unknown(_) => text.len(),
    }
}

/// The reasons `preview` gives.
fn guesses(preview: &ImportPreviewOwned) -> BTreeMap<Part, Guess> {
    let shown = |text: &str| sw_panels::shown(text.trim_end_matches('.'));
    let guess = |guess: &sw_data_api::GuessWhyOwned| {
        let other = guess.other.as_ref().map(|other| shown(other.as_str()));
        Some((Part::of(guess.of)?, Guess { why: shown(guess.why.as_str()), sure: guess.sure, other }))
    };
    preview.guesses.iter().filter_map(guess).collect()
}

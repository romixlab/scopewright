//! What a cell says, and how wide the cells of a column are.

use egui_tabular::ColumnInfo;
use egui_tabular::rvariant::{NumberTy, VariantTy};
use eventfull_dataset::{Cell, Column, ColumnKind, Date, Role};
use sw_api::sw_api_types::SessionTime;
use sw_panels::clock::date_text;
use ww_si::Nanos;

/// What a cell says where nothing was measured or written.
pub(super) const MISSING: &str = "missing";
/// The digits of a number that are shown; its tooltip and a copy have all of them.
const SIGNIFICANT: i32 = 6;
/// The most decimals a column shows.
const DECIMALS_MAX: i32 = 6;
/// Numbers from here on are written with a power of ten.
const PLAIN_BELOW: f64 = 1e12;
/// So are numbers nearer to zero than this.
const PLAIN_FROM: f64 = 1e-4;
/// The most characters of a cell that are laid out. The tooltip has [WHOLE_CHARS_MAX].
const CELL_CHARS_MAX: usize = 120;
/// The most characters of a text that a tooltip shows.
const WHOLE_CHARS_MAX: usize = 1_000;
/// The most characters of a name and unit in a head; the tooltip has all.
const TITLE_CHARS_MAX: usize = 32;
/// The most characters a column makes room for by itself; a person can drag it wider.
const WIDTH_CHARS_MAX: usize = 32;
/// The characters a column has room for before any of its cells was read.
const WIDTH_CHARS_MIN: usize = 8;
/// The nanoseconds of a day: a date without a time of day is shown as the day alone.
const DAY_NANOS: i64 = 86_400_000_000_000;
/// The nanoseconds that [date_text] leaves out: those below a thousandth of a second.
const BELOW_MILLI: i64 = 1_000_000;

/// How the cells of a column are written, so that they keep their width and their digits stand under each other. It
/// only grows as more of the column is read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Form {
    /// Characters before the decimal point, with the sign.
    whole: usize,
    /// Digits after it.
    decimals: usize,
    /// Characters of the widest cell that is no plain number.
    other: usize,
}

impl Form {
    /// Makes room for `cell`.
    pub(super) fn see(&mut self, cell: Cell<'_>) {
        match cell {
            Cell::Number(v) if is_plain(v) => {
                self.decimals = self.decimals.max(decimals_of(v));
                self.whole = self.whole.max(format!("{v:.0}").chars().count());
            }
            other => self.other = self.other.max(self.text(other).chars().count()),
        }
    }

    /// Makes room for all that `more` has room for.
    pub(super) fn join(&mut self, more: Self) {
        self.whole = self.whole.max(more.whole);
        self.decimals = self.decimals.max(more.decimals);
        self.other = self.other.max(more.other);
    }

    /// The characters of its widest cell, at most [WIDTH_CHARS_MAX].
    pub(super) fn chars(self) -> usize {
        let point = usize::from(self.decimals > 0);
        (self.whole + point + self.decimals).max(self.other).clamp(WIDTH_CHARS_MIN, WIDTH_CHARS_MAX)
    }

    /// What `cell` says in the column. Plain numbers all have the same decimals, so at the right edge of the column
    /// their digits stand under each other.
    pub(super) fn text(self, cell: Cell<'_>) -> String {
        match cell {
            Cell::Missing => MISSING.to_owned(),
            Cell::Number(v) if is_plain(v) => format!("{v:.*}", self.decimals),
            Cell::Number(v) if v.is_finite() => powers(v),
            Cell::Number(v) => format!("{v}"),
            Cell::Date(date) => date_words(date),
            Cell::Time(tick) => tick.0.to_string(),
            Cell::Text(text) => bounded(text, CELL_CHARS_MAX),
        }
    }

    /// What stands in a cell that is not read yet, as wide as the cells of the column.
    pub(super) fn placeholder(self) -> String {
        "·".repeat(self.chars())
    }
}

/// All of `cell`, for its tooltip and for a copy: every digit of a number, a date to its nanosecond. A text comes as it
/// is, from whoever wrote it.
pub(super) fn whole(cell: Cell<'_>) -> String {
    match cell {
        Cell::Missing => MISSING.to_owned(),
        Cell::Number(v) if is_plain(v) => format!("{v}"),
        Cell::Number(v) if v.is_finite() => format!("{v:e}"),
        Cell::Number(v) => format!("{v}"),
        Cell::Date(date) => date_words(date),
        Cell::Time(tick) => tick.0.to_string(),
        Cell::Text(text) => text.to_owned(),
    }
}

/// [whole] as a tooltip shows it: no hidden character, and an end.
pub(super) fn whole_shown(cell: Cell<'_>) -> String {
    match cell {
        Cell::Text(text) => bounded(text, WHOLE_CHARS_MAX),
        other => whole(other),
    }
}

/// What the table widget calls a column of numbers: it puts them at the right edge of their cells, and everything
/// else at the left.
pub(super) fn number_type() -> VariantTy {
    VariantTy::Number(NumberTy::F64)
}

/// The head of `column`: its name and unit as far as they fit, and what it is in the tooltip.
pub(super) fn head(column: &Column) -> ColumnInfo {
    let ty = if column.is_number() { number_type() } else { VariantTy::Str };
    let what = [
        sw_panels::shown(&full_title(column)),
        role_words(&column.role),
        kind_words(column),
        "Drag the head onto an axis of the plot, or beside another column. A right click hides the column.".to_owned(),
    ];
    ColumnInfo::new(title(column), Some(ty)).description(what.join("\n")).sortable(false)
}

/// The name and unit of `column` as its head shows them.
fn title(column: &Column) -> String {
    bounded(&full_title(column), TITLE_CHARS_MAX)
}

/// The name and unit; the ticks of a clock are the unit of times.
pub(super) fn full_title(column: &Column) -> String {
    match column.kind {
        ColumnKind::Time(_) => format!("{} (ticks)", column.name),
        _ => column.title(),
    }
}

fn role_words(role: &Role) -> String {
    match role {
        Role::Independent => "Set by whoever measured; the others follow it.".to_owned(),
        Role::Measured => "Measured, or computed from what was.".to_owned(),
        Role::ErrorOf(of) => format!("How far {} may be off, plus and minus.", bounded(of, TITLE_CHARS_MAX)),
        Role::Label => "Names the row.".to_owned(),
    }
}

fn kind_words(column: &Column) -> String {
    match column.kind {
        ColumnKind::Number { .. } if column.unit.is_none() => "Numbers without a unit.".to_owned(),
        ColumnKind::Number { .. } => format!("Numbers in {}.", bounded(column.unit.symbol(), TITLE_CHARS_MAX)),
        ColumnKind::Date => "Dates in UTC.".to_owned(),
        ColumnKind::Time(_) => "Times of a recording, in ticks of its clock.".to_owned(),
        ColumnKind::Text => "Texts.".to_owned(),
        ColumnKind::Choice(_) => "One of a fixed list of texts.".to_owned(),
    }
}

/// `text` with what would not show written out, cut with `…` after `chars_max` characters.
fn bounded(text: &str, chars_max: usize) -> String {
    let cut = |text: &str| text.char_indices().nth(chars_max).map(|(at, _)| at);
    let end = cut(text);
    let shown = sw_panels::shown(end.and_then(|at| text.get(..at)).unwrap_or(text));
    match cut(&shown) {
        Some(at) => format!("{}…", shown.get(..at).unwrap_or_default()),
        None if end.is_some() => format!("{shown}…"),
        None => shown,
    }
}

/// Whether `v` is written without a power of ten.
fn is_plain(v: f64) -> bool {
    v == 0.0 || (PLAIN_FROM..PLAIN_BELOW).contains(&v.abs())
}

/// The power of ten of the first digit of `v`: 2 for 340.
fn power_of(v: f64) -> i32 {
    format!("{v:e}").rsplit_once('e').and_then(|(_, power)| power.parse().ok()).unwrap_or(0)
}

/// The decimals `v` needs to show [SIGNIFICANT] digits, without zeros at the end.
fn decimals_of(v: f64) -> usize {
    let most = usize::try_from((SIGNIFICANT - 1 - power_of(v)).clamp(0, DECIMALS_MAX)).unwrap_or(0);
    let text = format!("{v:.most$}");
    text.split_once('.').map_or(0, |(_, decimals)| decimals.trim_end_matches('0').len())
}

/// `v` with a power of ten and [SIGNIFICANT] digits, without zeros at the end: `3.2e-9`.
fn powers(v: f64) -> String {
    let digits = usize::try_from(SIGNIFICANT - 1).unwrap_or(0);
    let text = format!("{v:.digits$e}");
    match text.split_once('e') {
        Some((number, power)) => format!("{}e{power}", number.trim_end_matches('0').trim_end_matches('.')),
        None => text,
    }
}

/// `date` in UTC, exact: `2026-03-02`, `2026-03-02 09:30:00.000`, and the digits below a thousandth where it has some.
fn date_words(date: Date) -> String {
    let nanos = date.raw();
    let text = date_text(SessionTime::new(Nanos::new(nanos)), Nanos::new(0));
    if nanos.rem_euclid(DAY_NANOS) == 0 {
        return text.split(' ').next().unwrap_or_default().to_owned();
    }
    match nanos.rem_euclid(BELOW_MILLI) {
        0 => text,
        rest => format!("{text}{rest:06}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(cells: &[f64]) -> Form {
        let mut form = Form::default();
        cells.iter().for_each(|v| form.see(Cell::Number(*v)));
        form
    }

    #[test]
    fn the_numbers_of_a_column_have_the_same_decimals() {
        let cells = [1.5, -20.25, 300.0];
        let form = form(&cells);
        let texts: Vec<_> = cells.iter().map(|v| form.text(Cell::Number(*v))).collect();
        assert_eq!(texts, ["1.50", "-20.25", "300.00"]);
    }

    #[test]
    fn whole_numbers_have_no_decimals_and_the_width_only_grows() {
        let mut wide = form(&[7.0, 1_200_000_000.0]);
        assert_eq!(wide.text(Cell::Number(7.0)), "7");
        assert_eq!(wide.chars(), 10);
        wide.join(form(&[1.0]));
        assert_eq!(wide.chars(), 10);
        assert_eq!(wide.placeholder().chars().count(), 10, "a cell not read yet is as wide");
    }

    #[test]
    fn the_smallest_and_the_largest_numbers_have_a_power_of_ten() {
        let form = form(&[3.2e-9, 1.0]);
        assert_eq!(form.text(Cell::Number(3.2e-9)), "3.2e-9");
        assert_eq!(form.text(Cell::Number(-1e300)), "-1e300");
        assert_eq!(form.text(Cell::Number(f64::INFINITY)), "inf");
        assert_eq!(whole(Cell::Number(1e300)), "1e300");
    }

    #[test]
    fn six_digits_are_shown_and_all_are_kept_for_the_tooltip() {
        let v = 1.0 / 3.0;
        assert_eq!(form(&[v]).text(Cell::Number(v)), "0.333333");
        assert_eq!(whole(Cell::Number(v)), "0.3333333333333333");
    }

    #[test]
    fn a_date_is_a_day_of_the_calendar() {
        let words = |nanos| date_words(Date::from_raw(nanos));
        assert_eq!(words(0), "1970-01-01");
        assert_eq!(words(-DAY_NANOS), "1969-12-31");
        assert_eq!(words(1_500_000_000), "1970-01-01 00:00:01.500");
        assert_eq!(words(1_500_000_001), "1970-01-01 00:00:01.500000001");
    }

    #[test]
    fn a_text_of_a_stranger_has_an_end_and_hides_nothing() {
        let form = Form::default();
        let long = "x".repeat(1 << 20);
        assert_eq!(form.text(Cell::Text(&long)).chars().count(), CELL_CHARS_MAX + 1);
        assert!(
            !form.text(Cell::Text("safe\u{202e}exe")).contains('\u{202e}'),
            "the turn of the text is written out"
        );
        assert!(!form.text(Cell::Text("two\nlines")).contains('\n'));
    }

    #[test]
    fn a_head_has_the_name_and_unit_and_says_its_role() {
        let info = head(&Column::number("load current", "A").role(Role::Independent));
        assert_eq!(info.name, "load current (A)");
        let what = info.description.unwrap_or_default();
        assert!(what.contains("Set by whoever measured"), "{what}");
        assert!(what.contains("Numbers in A."), "{what}");
    }
}

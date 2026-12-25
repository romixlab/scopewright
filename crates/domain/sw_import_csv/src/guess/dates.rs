//! Cells that are moments, and in which form.

use exact_units::origins::UnixNanos;
use jiff::Timestamp;

use super::Reason;
use super::names::Named;
use crate::date::{Moment, date};
use crate::{DateForm, Dialect, Kind};

/// Counts since 1970 are taken for dates from 2000 to 2100, in nanoseconds since 1970.
const COUNTED: std::ops::Range<i64> = 946_684_800_000_000_000..4_102_444_800_000_000_000;

/// The words in the name of a column that counts time.
const TIME_WORDS: [&str; 10] = ["time", "timestamp", "date", "datetime", "epoch", "unix", "ts", "t", "zeit", "datum"];

/// Whether a cell is a date as a person writes it.
pub(super) fn is_date(text: &str, dialect: &Dialect) -> bool {
    let forms = [DateForm::Iso, DateForm::DayFirst, DateForm::MonthFirst];
    forms.into_iter().any(|form| date(text, form, dialect, None).is_some())
}

/// Whether a column's name says that it counts time.
fn is_time_name(name: &str) -> bool {
    let name = name.to_lowercase();
    name.split(|c: char| !c.is_alphanumeric()).any(|word| TIME_WORDS.contains(&word))
}

/// The moments of all cells in one form; None if one is no date in it, or there is none.
fn all_in<'a>(cells: impl Iterator<Item = &'a str>, form: DateForm, dialect: &Dialect) -> Option<Vec<Moment>> {
    let moments: Option<Vec<_>> = cells.map(|cell| date(cell, form, dialect, None)).collect();
    moments.filter(|moments| !moments.is_empty())
}

fn day(at: UnixNanos<i64>) -> String {
    Timestamp::from_nanosecond(i128::from(at.raw())).map_or_else(|_| "another time".into(), |at| at.strftime("%-d %b %Y").to_string())
}

/// The one form in which every cell is a date as a person writes it, and why.
pub(super) fn dates_of<'a, I: Iterator<Item = &'a str>>(cells: impl Fn() -> I, dialect: &Dialect) -> Option<(Kind, Reason)> {
    let all = |form| all_in(cells(), form, dialect);
    let (form, moments, other) = match (all(DateForm::Iso), all(DateForm::DayFirst), all(DateForm::MonthFirst)) {
        (Some(moments), ..) => (DateForm::Iso, moments, None),
        (_, Some(day_first), None) => (DateForm::DayFirst, day_first, None),
        (_, None, Some(month_first)) => (DateForm::MonthFirst, month_first, None),
        (_, Some(day_first), Some(month_first)) => day_or_month(cells(), day_first, month_first),
        (None, None, None) => return None,
    };
    let count = moments.len();
    let zone = match moments.iter().filter(|moment| !moment.zoned).count() {
        0 => String::new(),
        bare if bare == count => ", without a zone".into(),
        bare => format!(", {bare} of them without a zone"),
    };
    let text = format!("all {count} values in the first lines are dates{zone}");
    // between points the day comes first everywhere
    let points = cells().all(|cell| cell.split([' ', 'T']).next().is_some_and(|day| day.contains('.')));
    let reason = match other {
        None => Reason::sure(text),
        Some(other) if points => Reason::likely(text).or(Some(other)),
        Some(other) => Reason::open(text, other),
    };
    Some((Kind::Date(form), reason))
}

/// Of dates that read with the day and with the month first, the likelier, and what the other makes of a cell.
fn day_or_month<'a>(
    cells: impl Iterator<Item = &'a str>,
    day_first: Vec<Moment>,
    month_first: Vec<Moment>,
) -> (DateForm, Vec<Moment>, Option<String>) {
    let cells: Vec<_> = cells.collect();
    // a clock of 12 hours goes with the month before the day
    let twelve = cells.iter().any(|cell| cell.trim_end_matches('.').ends_with(['m', 'M']));
    let (form, chosen, unchosen, first) = if twelve {
        (DateForm::MonthFirst, month_first, day_first, "day")
    } else {
        (DateForm::DayFirst, day_first, month_first, "month")
    };
    let differs = cells.iter().zip(&chosen).zip(&unchosen).find(|((_, this), that)| this.at != that.at);
    let other = differs.map(|((cell, _), that)| format!("{cell:?} is {} with the {first} first", day(that.at)));
    (form, chosen, other)
}

/// Numbers that may count from 1970: dates where the column's name says so, else numbers with the other reading.
pub(super) fn counted<'a, I: Iterator<Item = &'a str>>(cells: impl Fn() -> I, named: &Named, dialect: &Dialect) -> Option<(Kind, Reason)> {
    let (form, unit, first) = [(DateForm::UnixSeconds, "s"), (DateForm::UnixMillis, "ms")].into_iter().find_map(|(form, unit)| {
        let moments = all_in(cells(), form, dialect)?;
        let fits = (named.unit.is_empty() || named.unit == unit) && moments.iter().all(|m| COUNTED.contains(&m.at.raw()));
        fits.then_some((form, unit, moments.first()?.at))
    })?;
    let unit = if unit == "s" { "seconds" } else { "milliseconds" };
    let as_date = format!("{unit} since 1970, the first on {}", day(first));
    Some(if is_time_name(&named.head) {
        (
            Kind::Date(form),
            Reason::likely(format!("the values are {as_date}")).or(Some("plain numbers".into())),
        )
    } else {
        (Kind::Number, Reason::open("all values in the first lines are numbers", as_date))
    })
}

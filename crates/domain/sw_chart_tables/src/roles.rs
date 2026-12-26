//! Which column takes which role: by its unit, its name, and what the table says it is for.

use crate::names::{Likeness, likeness};
use eventfull_dataset::{Column, Columns, Role};
use ve_chart_doc::{Field, FieldUnit, Kind, Takes};

/// Whether `field` takes a column of numbers.
pub(crate) fn is_column(field: &Field) -> bool {
    matches!(field.takes(), Takes::Column | Takes::Measured)
}

/// The columns of numbers of a table that hold values, not how far others may be off.
pub(crate) fn numbers(columns: &Columns) -> impl Iterator<Item = &Column> {
    columns.iter().filter(|column| column.is_number() && !matches!(column.role, Role::ErrorOf(_)))
}

/// A column for each role that `kind` cannot do without, in the order of its fields; `None` for one that no free column
/// fits.
pub(crate) fn needed<'c>(kind: &Kind, columns: &'c Columns) -> Vec<(Field, Option<&'c Column>)> {
    let fields: Vec<Field> = kind.fields().filter(|field| field.is_required() && is_column(field)).collect();
    chosen(&fields, columns)
}

/// A column for each of `fields`, none twice. The field that the fewest columns fit chooses first.
pub(crate) fn chosen<'c>(fields: &[Field], columns: &'c Columns) -> Vec<(Field, Option<&'c Column>)> {
    let leads = |at: usize| at == 0 && fields.len() > 1;
    let fits = |at: usize, column: &Column| fields.get(at).and_then(|field| fit(field, column, leads(at)));
    let mut order: Vec<usize> = (0..fields.len()).collect();
    order.sort_by_key(|at| numbers(columns).filter(|column| fits(*at, column).is_some()).count());
    let mut out: Vec<(Field, Option<&Column>)> = fields.iter().map(|field| (*field, None)).collect();
    for at in order {
        let is_free = |column: &&Column| out.iter().all(|(_, taken)| taken.is_none_or(|taken| taken.name != column.name));
        let free = numbers(columns).filter(is_free).enumerate();
        // of two that fit as well the first one
        let best = free.filter_map(|(place, column)| Some(((fits(at, column)?, core::cmp::Reverse(place)), column)));
        let best = best.max_by_key(|(fit, _)| *fit).map(|(_, column)| column);
        if let Some((_, taken)) = out.get_mut(at) {
            *taken = best;
        }
    }
    out
}

/// How well a column fits a field, the first thing first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Fit {
    likeness: Likeness,
    /// Whether its unit says what it is.
    is_told: bool,
    /// Whether the table has it along what was set where the field goes across, or measured where it goes up.
    is_side: bool,
}

/// How well `column` fits `field`, which `leads` where the others follow it; `None` where it does not.
fn fit(field: &Field, column: &Column, leads: bool) -> Option<Fit> {
    let unit = column.unit.symbol();
    if !field.takes_unit(unit) {
        return None;
    }
    let is_told = match field.unit() {
        FieldUnit::Of(_) => !unit.is_empty(),
        FieldUnit::None => unit == field.name(),
        FieldUnit::OfValues => false,
    };
    Some(Fit {
        likeness: likeness(&column.name, field),
        is_told,
        is_side: (column.role == Role::Independent) == leads,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn columns(columns: Vec<Column>) -> Columns {
        Columns::new(columns).expect("columns")
    }

    fn names(kind: &str, columns: &Columns) -> Vec<Option<String>> {
        let kind = Kind::named(kind).expect("a kind");
        needed(kind, columns)
            .into_iter()
            .map(|(_, column)| column.map(|column| column.name.clone()))
            .collect()
    }

    fn some(names: &[&str]) -> Vec<Option<String>> {
        names.iter().map(|name| Some((*name).to_owned())).collect()
    }

    #[test]
    fn units_choose_where_names_say_nothing() {
        let table = columns(vec![Column::number("b", "mA"), Column::number("a", "mV")]);
        assert_eq!(names("voltammogram", &table), some(&["a", "b"]));
    }

    #[test]
    fn names_choose_among_columns_of_one_unit() {
        let table = columns(vec![
            Column::number("-Z''", "\u{3a9}"),
            Column::number("Z'", "\u{3a9}"),
            Column::number("f", "kHz"),
        ]);
        assert_eq!(names("impedance", &table), some(&["f", "Z'", "-Z''"]));
    }

    #[test]
    fn what_was_set_goes_across_and_errors_stay_out() {
        let table = columns(vec![
            Column::number("off", "V").role(Role::ErrorOf("drop".to_owned())),
            Column::number("drop", "V"),
            Column::number("load", "A").role(Role::Independent),
        ]);
        assert_eq!(names("fit", &table), some(&["load", "drop"]));
    }

    #[test]
    fn a_role_that_nothing_fits_stays_empty() {
        let table = columns(vec![Column::number("t", "s"), Column::number("counts", "")]);
        assert_eq!(names("decay", &table), [Some("t".to_owned()), None, Some("counts".to_owned())]);
    }
}

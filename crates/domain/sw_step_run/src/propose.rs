//! Which columns of a table suit the needs of a step, by role and kind.

use eventfull_dataset::{Column, ColumnIndex, ColumnKind, Columns, Role};
use eventfull_step_api::{KindNeeded, NeedOwned, RoleNeeded};

/// The needs in the order they choose: what is set first, an error after what it is of, and what takes any column last.
const fn turn(role: RoleNeeded) -> u8 {
    match role {
        RoleNeeded::Independent => 0,
        RoleNeeded::Measured => 1,
        RoleNeeded::Label => 2,
        RoleNeeded::ErrorOf => 3,
        RoleNeeded::Any => 4,
        RoleNeeded::Unknown(_) => 5,
    }
}

/// The columns that suit each of `needs` best, in the order of the needs. No column is proposed twice, and a need that finds
/// too few has those there are.
///
/// A column with the name of a need goes to it before any role counts, also where the need can do without: a step that asks for
/// `Height` and `Height error` finds them among other measured columns and other errors.
#[must_use]
pub fn proposed(needs: &[NeedOwned], columns: &Columns) -> Vec<Vec<ColumnIndex>> {
    let mut picks: Vec<Vec<ColumnIndex>> = Vec::with_capacity(needs.len());
    for need in needs {
        let named = named_as(need, columns).filter(|at| !picks.iter().flatten().any(|used| used == at));
        picks.push(named.into_iter().collect());
    }
    let mut turns: Vec<_> = needs.iter().enumerate().collect();
    turns.sort_by_key(|(_, need)| turn(need.role));
    for (at, need) in turns {
        let used: Vec<ColumnIndex> = picks.iter().flatten().copied().collect();
        if let Some(picks) = picks.get_mut(at).filter(|picks| picks.is_empty()) {
            *picks = proposed_for(need, columns, &used);
        }
    }
    picks
}

/// The first column whose name is the label of `need`, where one column is all it needs. Upper and lower case are one.
fn named_as(need: &NeedOwned, columns: &Columns) -> Option<ColumnIndex> {
    if need.columns_min > 1 || need.columns_max == 0 {
        return None;
    }
    let is_it = |at: &ColumnIndex| {
        let column = columns.get(*at);
        column.is_ok_and(|column| has_kind(column, need.kind) && column.name.to_lowercase() == need.label.to_lowercase())
    };
    columns.places().into_iter().find(is_it)
}

/// Those of the need's role first, then others of its kind where it can't do without. An error column is proposed also where
/// it is not required: it is there to be used.
fn proposed_for(need: &NeedOwned, columns: &Columns, used: &[ColumnIndex]) -> Vec<ColumnIndex> {
    let least = usize::from(need.columns_min);
    let is_error = matches!(need.role, RoleNeeded::ErrorOf);
    let wanted = if is_error {
        least.max(1).min(usize::from(need.columns_max))
    } else {
        least
    };
    let named = |at: &ColumnIndex| columns.get(*at).ok().map(|column| column.name.as_str());
    let of_used: Vec<&str> = used.iter().filter_map(named).collect();
    let free = |at: &ColumnIndex| !used.contains(at) && columns.get(*at).is_ok_and(|column| has_kind(column, need.kind));
    let free: Vec<_> = columns.places().into_iter().filter(free).collect();
    let is_of_role = |at: &ColumnIndex| columns.get(*at).is_ok_and(|column| has_role(column, need.role, &of_used));
    let (first, rest): (Vec<_>, Vec<_>) = free.into_iter().partition(is_of_role);
    let mut picked: Vec<_> = first.into_iter().take(wanted).collect();
    let lacking = least.saturating_sub(picked.len());
    picked.extend(rest.into_iter().take(lacking));
    picked
}

/// Whether the cells of `column` are what a need of `kind` takes.
#[must_use]
pub fn has_kind(column: &Column, kind: KindNeeded) -> bool {
    match kind {
        KindNeeded::Number => column.is_number(),
        KindNeeded::Date => matches!(column.kind, ColumnKind::Date),
        KindNeeded::Text => matches!(column.kind, ColumnKind::Text | ColumnKind::Choice(_)),
        KindNeeded::Unknown(_) => false,
    }
}

fn has_role(column: &Column, role: RoleNeeded, used: &[&str]) -> bool {
    match role {
        RoleNeeded::Any => true,
        RoleNeeded::Independent => column.role == Role::Independent,
        RoleNeeded::Measured => column.role == Role::Measured,
        RoleNeeded::ErrorOf => matches!(&column.role, Role::ErrorOf(of) if used.contains(&of.as_str())),
        RoleNeeded::Label => column.role == Role::Label,
        RoleNeeded::Unknown(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn need(role: RoleNeeded, least: u16) -> NeedOwned {
        NeedOwned {
            label: "Need".into(),
            kind: KindNeeded::Number,
            role,
            columns_min: least,
            columns_max: 1,
        }
    }

    fn columns(columns: Vec<Column>) -> Columns {
        Columns::new(columns).expect("columns of a table")
    }

    fn places(picks: &[Vec<ColumnIndex>]) -> Vec<Vec<u32>> {
        picks.iter().map(|need| need.iter().map(|at| at.get()).collect()).collect()
    }

    #[test]
    fn roles_choose_before_the_order_of_the_columns() {
        let columns = columns(vec![
            Column::label("board"),
            Column::number("counts", ""),
            Column::number("off by", "").role(Role::ErrorOf("counts".into())),
            Column::number("shift", "1/cm").role(Role::Independent),
        ]);
        let needs = [
            need(RoleNeeded::Any, 0),
            need(RoleNeeded::ErrorOf, 0),
            need(RoleNeeded::Measured, 1),
            need(RoleNeeded::Independent, 1),
        ];
        assert_eq!(places(&proposed(&needs, &columns)), [vec![], vec![2], vec![1], vec![3]]);
    }

    fn labelled(label: &str, role: RoleNeeded, least: u16) -> NeedOwned {
        NeedOwned { label: label.into(), ..need(role, least) }
    }

    #[test]
    fn a_column_named_as_a_need_goes_to_it_also_where_it_is_not_required() {
        let error = |name: &str, unit: &str, of: &str| Column::number(name, unit).role(Role::ErrorOf(of.into()));
        let columns = columns(vec![
            Column::number("Shift", "1/cm").role(Role::Independent),
            error("Place error", "1/cm", "Shift"),
            Column::number("Width", "1/cm"),
            Column::number("height", ""),
            error("Height error", "", "height"),
            Column::number("Height correlation", ""),
            Column::label("Area"),
        ]);
        let needs = [
            labelled("Place", RoleNeeded::Independent, 1),
            labelled("Height", RoleNeeded::Measured, 1),
            labelled("Height error", RoleNeeded::ErrorOf, 0),
            labelled("Height correlation", RoleNeeded::Any, 0),
            labelled("Area", RoleNeeded::Any, 0),
        ];
        assert_eq!(places(&proposed(&needs, &columns)), [vec![0], vec![3], vec![4], vec![5], vec![]]);
    }

    #[test]
    fn a_required_need_takes_another_column_of_its_kind_and_none_twice() {
        let columns = columns(vec![Column::label("board"), Column::number("a", ""), Column::number("b", "")]);
        let needs = [
            need(RoleNeeded::Independent, 1),
            need(RoleNeeded::Measured, 1),
            need(RoleNeeded::Any, 1),
        ];
        assert_eq!(places(&proposed(&needs, &columns)), [vec![1], vec![2], vec![]]);
    }
}

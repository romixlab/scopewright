//! A table to make: checked at once, opened where its rows are written.

use crate::convert::{exported, saved};
use crate::error::{Refusal, unknown_track};
use std::sync::Arc;
use sw_api_types::LimitError;
use sw_capture::Captures;
use sw_data::derive::HISTOGRAM_BINS_MAX;
use sw_data::seen::Mark;
use sw_data::tables::check_new;
use sw_data_api::{DataError, DeriveWhatOwned, NewDerivedOwned, TableError};
use sw_describe::Describers;
use sw_export::api::{ColumnOwned, Kind};
use sw_export::{OpenError, Opened, Origin};
use sw_items::derived_table::DerivedWhatOwned;
use sw_session_api::ExportWhatOwned;

/// A table to make from a track of a session.
pub struct Asked {
    /// The recordings of the session.
    pub captures: Captures,
    /// What tells the fields of its events.
    pub describers: Arc<Describers>,
    /// Where the data comes from.
    pub origin: Origin,
    /// What the caller asked for.
    pub new: NewDerivedOwned,
    /// What lay at its path as the caller was let: another thing there by then is not replaced.
    pub seen: Option<Mark>,
}

/// What [check] let through.
pub struct Checked {
    /// The export its rows are.
    pub(crate) rows: ExportWhatOwned,
    /// What its run keeps of what was asked.
    pub(crate) what: DerivedWhatOwned,
}

impl Checked {
    /// The rows it is made of, as an export of the track.
    pub fn rows(&self) -> &ExportWhatOwned {
        &self.rows
    }
}

/// Whether `new` can be made of `captures`, as far as that is known without reading the rows.
///
/// # Errors
///
/// [Refusal]: its path is in use or none where a table can lie, the track is unknown or of another kind, a field is none of its
/// events, or a number is out of its bounds.
pub fn check(captures: &Captures, describers: &Describers, new: &NewDerivedOwned) -> Result<Checked, Refusal> {
    let later = || Refusal::Argument("this version does not know what to make of the track".to_owned());
    check_new(captures.store(), new.path.0.as_str(), new.replace)?;
    let rows = exported(new).ok_or_else(later)?;
    let what = saved(&new.what).ok_or_else(later)?;
    check_bins(&new.what)?;
    let run = captures.store().described(new.track.run).ok();
    run.and_then(|run| run.track_by_id(new.track.track).map(|_def| ())).ok_or_else(unknown_track)?;
    sw_export::check(captures, &rows)?;
    if matches!(rows, ExportWhatOwned::Items(_)) {
        check_fields(&sw_export::fields(captures, new.track, describers)?, &new.what)?;
    }
    Ok(Checked { rows, what })
}

/// Whether a histogram has as many bins as it may.
fn check_bins(what: &DeriveWhatOwned) -> Result<(), Refusal> {
    let DeriveWhatOwned::Histogram { bins, .. } = what else {
        return Ok(());
    };
    if bins.get() == 0 {
        return Err(Refusal::Argument("a histogram has at least 1 bin".to_owned()));
    }
    if *bins > HISTOGRAM_BINS_MAX {
        let max = HISTOGRAM_BINS_MAX.get();
        return Err(DataError::Limit { limit: LimitError::TooMany { max } }.into());
    }
    Ok(())
}

/// Whether `columns`, those of the fields of a track's events, have what `what` names.
fn check_fields(columns: &[ColumnOwned], what: &DeriveWhatOwned) -> Result<(), DataError> {
    match what {
        DeriveWhatOwned::Events { fields } => fields.iter().try_for_each(|field| place_of(columns, field).map(|_at| ())),
        DeriveWhatOwned::Histogram { field: Some(field), .. } => {
            let column = place_of(columns, field)?;
            let is_number = columns.get(column).is_some_and(|column| is_number(column.kind));
            is_number.then_some(()).ok_or(DataError::WrongTrack)
        }
        _ => Ok(()),
    }
}

/// Whether the cells of a column of `kind` are numbers, or yes and no as 1 and 0.
pub(crate) fn is_number(kind: Kind) -> bool {
    !matches!(kind, Kind::Text { .. } | Kind::Bytes { .. } | Kind::Time)
}

/// The place among `columns` of the field `name`. `capture.fields` names some by a longer path, with what wraps the event: the
/// one column whose path ends that path, or that ends with `name`, is meant.
pub(crate) fn place_of(columns: &[ColumnOwned], name: &str) -> Result<usize, DataError> {
    let unknown = DataError::Table { why: TableError::UnknownColumn };
    if let Some(at) = columns.iter().position(|column| column.name == name) {
        return Ok(at);
    }
    let ends = |long: &str, short: &str| !short.is_empty() && long.strip_suffix(short).is_some_and(|before| before.ends_with('.'));
    let mut meant = columns
        .iter()
        .enumerate()
        .filter(|(_, column)| ends(name, &column.name) || ends(&column.name, name));
    match (meant.next(), meant.next()) {
        (Some((at, _)), None) => Ok(at),
        _ => Err(unknown),
    }
}

impl Asked {
    /// The rows it is made of, as a table.
    pub(crate) fn open(&self, what: &ExportWhatOwned) -> Result<Opened, OpenError> {
        sw_export::open(&self.captures, what, &self.origin, &self.describers)?.table()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_export::api::Role;

    fn columns(names: &[&str]) -> Vec<ColumnOwned> {
        let column = |name: &&str| ColumnOwned {
            name: (*name).to_owned(),
            unit: String::new(),
            description: String::new(),
            role: Role::Value,
            kind: Kind::F64,
        };
        names.iter().map(column).collect()
    }

    #[test]
    fn a_field_is_found_by_its_name_or_the_end_of_its_path() {
        let columns = columns(&["speed", "wheel.left", "wheel.right"]);
        assert_eq!(place_of(&columns, "speed"), Ok(0));
        assert_eq!(place_of(&columns, "Frame.speed"), Ok(0), "as capture.fields names it");
        assert_eq!(place_of(&columns, "right"), Ok(2));
    }

    #[test]
    fn a_field_that_is_none_or_could_be_several_is_refused() {
        let columns = columns(&["a.speed", "b.speed"]);
        let unknown = Err(DataError::Table { why: TableError::UnknownColumn });
        assert_eq!(place_of(&columns, "speed"), unknown);
        assert_eq!(place_of(&columns, "peed"), unknown);
        assert_eq!(place_of(&columns, ""), unknown);
    }
}

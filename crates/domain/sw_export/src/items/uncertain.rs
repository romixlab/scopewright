//! How far off the values of items may be, as a column of their table (TL-387): by the accuracy their device declares. A
//! track nothing is declared of has no such column.

use super::{FieldColumn, PlacedItem, Teller};
use eventfull_export_host::Cell;
use eventfull_export_host::api::{ColumnOwned, Kind, Role};
use sw_reader::{Accuracy, UncertaintyFrom};

/// The column of the accuracy `declared` for items with the fields `fields`, whose unit it has where they are one.
pub(super) fn column(declared: Accuracy, fields: &[FieldColumn]) -> ColumnOwned {
    let unit = match fields {
        [field] => field.unit.clone(),
        _ => String::new(),
    };
    let from = UncertaintyFrom::Declared(declared).words(&unit);
    ColumnOwned {
        name: "Uncertainty".to_owned(),
        description: format!("How far off the value may be, both ways. {from}."),
        unit,
        role: Role::Value,
        kind: Kind::F64,
    }
}

/// How far off the value of `item` may be, as the definition of its own run declares it; empty for no number.
pub(super) fn cell(teller: &Teller, item: &PlacedItem) -> Cell<'static> {
    let value = teller.decoder.decode(item);
    let number = value.whole_number().map(|number| number.number);
    let off = teller.decoder.accuracy().zip(number).and_then(|(accuracy, number)| accuracy.of(number));
    off.map_or(Cell::Empty, Cell::F64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::{Has, columns};
    use sw_reader::ColumnKind;

    #[test]
    fn a_declared_accuracy_has_a_column_behind_the_fields_and_none_is_made_up() {
        let field = FieldColumn {
            name: "value".to_owned(),
            unit: "V".to_owned(),
            about: String::new(),
            kind: ColumnKind::F64,
        };
        let declared = Accuracy { of_reading: 0.001, fixed: 0.002 };
        let names = |declared| {
            let has = Has { ends: false, flags: false, accuracy: declared };
            let columns = columns(has, core::slice::from_ref(&field));
            columns.into_iter().map(|column| column.name).collect::<Vec<_>>()
        };
        assert_eq!(names(Some(declared)), ["Start", "Text", "value", "Uncertainty", "Raw"]);
        assert_eq!(names(None), ["Start", "Text", "value", "Raw"]);
        let column = column(declared, &[field]);
        assert_eq!(column.unit, "V");
        assert!(column.description.contains("0.1 % of the reading + 2 mV"), "{}", column.description);
    }
}

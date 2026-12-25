//! A spectrum in the types of a table.

use eventfull_core::Element;
use eventfull_dataset::{Column, ColumnKind, Columns, Condition, Conditions, DatasetError, HeldTable, Role, Unit, Values};

use crate::{Curve, Spectrum};

impl Curve {
    fn column(&self, role: Role) -> Column {
        let kind = ColumnKind::Number { stored: Element::F32 };
        Column {
            unit: Unit::from(self.unit.as_str()),
            ..Column::new(&self.name, kind).role(role)
        }
    }

    fn cells(&self) -> Values {
        Values::Numbers(self.values.iter().copied().map(f64::from).collect())
    }
}

impl Spectrum {
    /// The curve as a table: the x axis set, the y axis measured, and [Self::conditions]. A value that is NaN is a
    /// missing cell.
    ///
    /// An error where a name of the file is none a table may have: empty, there twice, or with a control character.
    pub fn table(&self) -> Result<HeldTable, DatasetError> {
        let columns = Columns::new(vec![self.x.column(Role::Independent), self.y.column(Role::Measured)])?;
        HeldTable::new(columns, self.conditions()?, vec![self.x.cells(), self.y.cells()])
    }

    /// Every field that is filled in: a number in its unit, else a text without it.
    ///
    /// An error as for [Self::table].
    pub fn conditions(&self) -> Result<Conditions, DatasetError> {
        let fields = self.fields();
        let filled = fields.iter().filter(|field| !field.text.is_empty());
        let conditions = filled.map(|field| match field.number {
            Some(value) => Condition::number(&field.name, value, &field.unit),
            None => Condition::text(&field.name, &field.text),
        });
        Conditions::new(conditions.collect())
    }
}

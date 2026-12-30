//! Wavelength to Raman shift and back.

use crate::input::{NANOMETRES, PLACE, SHIFT, info, is_shift};
use crate::laser::{Laser, LaserSettings};
use crate::words::{note, number};
use eventfull_step_module::api::{
    FindingsOwned, OutputColumnOwned, OutputOwned, PlanOwned, Relation, RequestOwned, RoleNeeded, Rows, StepInfoOwned,
};
use eventfull_step_module::tables::{CellsOwned, ColumnOwned, KindOwned, NoteLevel, Place, Role, Stored};
use eventfull_step_module::{Desk, Group, Refused, Result, Step, Work, column, need, unfit};

/// The most rows of an axis a step takes.
pub(crate) const ROWS_MAX: u64 = 1 << 20;
/// So many nm are 1 cm.
const NANOMETRES_IN_CENTIMETRE: f64 = 1e7;

/// The step.
pub(crate) struct Convert;

/// Which way an axis is turned.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    ToShift,
    ToWavelength,
}

impl Way {
    fn of(axis: &ColumnOwned) -> Result<Self> {
        if axis.unit == NANOMETRES {
            return Ok(Self::ToShift);
        }
        if is_shift(&axis.unit) {
            return Ok(Self::ToWavelength);
        }
        let why = format!("It takes wavelengths in {NANOMETRES} or Raman shifts in {SHIFT}, and the unit of this axis is another.");
        Err(unfit(Place::Column(PLACE), why))
    }

    const fn column(self) -> (&'static str, &'static str) {
        match self {
            Self::ToShift => ("Raman shift", SHIFT),
            Self::ToWavelength => ("Wavelength", NANOMETRES),
        }
    }

    /// `value` turned, for a laser of this wavelength in nm. NaN for a wavelength or a shift that no light has.
    fn turn(self, value: f64, laser: f64) -> f64 {
        let turned = match self {
            Self::ToShift if value > 0.0 => NANOMETRES_IN_CENTIMETRE * (value - laser) / (value * laser),
            Self::ToWavelength if value * laser < NANOMETRES_IN_CENTIMETRE => {
                laser * NANOMETRES_IN_CENTIMETRE / (NANOMETRES_IN_CENTIMETRE - value * laser)
            }
            _ => f64::NAN,
        };
        if turned.is_finite() { turned } else { f64::NAN }
    }
}

/// The laser, which this step cannot do without.
fn laser(request: &RequestOwned) -> Result<(f64, Laser)> {
    let laser = Laser::of(request)?;
    let Some(wavelength) = laser.wavelength else {
        let why = "The table does not say the wavelength of the laser, and it is not set. Set it here.";
        return Err(Refused::of::<LaserSettings>("wavelength", why).into());
    };
    Ok((wavelength, laser))
}

impl Step for Convert {
    fn info(&self) -> StepInfoOwned {
        info(
            "convert",
            "Wavelength to Raman shift",
            "Turns an axis in nm into Raman shifts in 1/cm, or shifts into wavelengths. It misleads where the wavelengths are \
             those in air or the laser is off its line. Do it before the fit: widths are not turned.",
            &[LaserSettings::ID],
            vec![need("Axis", RoleNeeded::Independent)],
        )
    }

    fn check(&self, request: &RequestOwned) -> Result<PlanOwned> {
        let (name, unit) = Way::of(column(request, PLACE)?)?.column();
        laser(request)?;
        let axis = ColumnOwned {
            name: name.into(),
            unit: unit.into(),
            role: Role::Independent,
            kind: KindOwned::Number { stored: Stored::F64 },
        };
        let table = OutputOwned {
            name: name.into(),
            rows: Rows::Of { table: 0 },
            columns: vec![OutputColumnOwned { column: axis, relation: Relation::Replaces(PLACE) }],
            conditions: vec![],
        };
        Ok(PlanOwned { tables: vec![table], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<Result<FindingsOwned>> {
        Box::pin(async move {
            let way = Way::of(column(&request, PLACE)?)?;
            let (wavelength, Laser { mut notes, .. }) = laser(&request)?;
            let axis = desk.numbers(ROWS_MAX).await?.into_iter().next().and_then(|table| table.into_iter().next());
            let axis = axis.unwrap_or_default();
            let turned: Vec<f64> = axis.iter().map(|value| way.turn(*value, wavelength)).collect();
            let lost = axis.iter().zip(&turned).filter(|(before, after)| before.is_finite() && after.is_nan()).count();
            desk.give(0, vec![CellsOwned::numbers(turned)]).await;
            notes.push(note(
                NoteLevel::Told,
                format!(
                    "The shift is 1/laser - 1/wavelength, by its definition, for a laser of {} nm. Both count as wavelengths in vacuum: \
                     with those in air a shift is about 0.03 % too large.",
                    number(wavelength, 3)
                ),
            ));
            if lost > 0 {
                notes.push(note(
                    NoteLevel::Doubtful,
                    format!("{lost} rows have no value: no light has such a wavelength or shift."),
                ));
            }
            Ok(FindingsOwned { notes, ..FindingsOwned::default() })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Way;

    /// 1/500 nm is 20000 1/cm and 1/625 nm is 16000 1/cm.
    #[test]
    fn a_wavelength_becomes_a_shift_and_back() {
        assert!((Way::ToShift.turn(625.0, 500.0) - 4000.0).abs() < 1e-9);
        assert!((Way::ToWavelength.turn(4000.0, 500.0) - 625.0).abs() < 1e-9);
        assert!(Way::ToShift.turn(400.0, 500.0) < 0.0, "the other side of the laser");
        assert!((Way::ToShift.turn(500.0, 500.0)).abs() < 1e-9);
    }

    #[test]
    fn what_no_light_has_is_missing() {
        assert!(Way::ToShift.turn(0.0, 500.0).is_nan());
        assert!(Way::ToShift.turn(-3.0, 500.0).is_nan());
        assert!(Way::ToWavelength.turn(20000.0, 500.0).is_nan());
        assert!(Way::ToWavelength.turn(f64::NAN, 500.0).is_nan());
    }
}

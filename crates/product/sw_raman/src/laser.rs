//! The wavelength of the laser: from the table, else from the setting, never guessed.

use crate::input::NANOMETRES;
use crate::words::{note, number};
use eventfull_step_module::api::RequestOwned;
use eventfull_step_module::tables::{ConditionOwned, ConditionValueOwned, NoteLevel, NoteOwned};
use eventfull_step_module::{Group, Result as StepResult, settings};
use shrink_wrap::prelude::*;

/// The names of a condition that says the wavelength, in lower case.
const NAMES: [&str; 5] = ["laser", "laser wavelength", "laser line", "excitation", "excitation wavelength"];
/// The wavelengths a laser may have, from the deep ultraviolet to the near infrared.
const LEAST: f64 = 200.0;
/// The other end of them.
const MOST: f64 = 2000.0;
/// Two wavelengths that lie closer are the same line, written with more or fewer digits.
const SAME: f64 = 0.5;
/// The energy of a photon in eV times its wavelength in nm: the product of Planck's constant and the speed of light, both
/// exact in the SI.
const ENERGY_TIMES_WAVELENGTH: f64 = 1_239.841_984;

/// Settings of the laser.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Default))]
pub struct LaserSettings {
    /// The wavelength of the laser in nm, 200 to 2000. It counts only where the table does not say it itself, by a condition such
    /// as "Laser". Not set: what needs the wavelength is left out or refused.
    pub wavelength: Option<f64>,
}

impl Group for LaserSettings {
    const ID: &'static str = "tech.vhrd.scopewright-raman.laser";
    const LABEL: &'static str = "Laser";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::laser::LaserSettings);

    fn check(&self) -> Result<(), (&'static str, String)> {
        match self.wavelength {
            Some(wavelength) if !is_laser(wavelength) => {
                Err(("wavelength", format!("The wavelength is {wavelength} nm, it must be {LEAST} to {MOST} nm.")))
            }
            _ => Ok(()),
        }
    }
}

fn is_laser(wavelength: f64) -> bool {
    (LEAST..=MOST).contains(&wavelength)
}

/// The energy of a photon of this wavelength, in eV for one in nm.
pub(crate) fn energy(wavelength: f64) -> f64 {
    ENERGY_TIMES_WAVELENGTH / wavelength
}

/// The laser of a request.
pub(crate) struct Laser {
    /// Its wavelength in nm, where anyone said it.
    pub(crate) wavelength: Option<f64>,
    /// Where it is from, and what does not fit.
    pub(crate) notes: Vec<NoteOwned>,
}

impl Laser {
    /// The laser that the table of `request` names, else that of the setting.
    ///
    /// # Errors
    ///
    /// The setting cannot be used.
    pub(crate) fn of(request: &RequestOwned) -> StepResult<Self> {
        let own: LaserSettings = settings(&request.settings)?;
        let conditions = request.tables.first().map_or(&[][..], |table| &table.conditions[..]);
        let named: Vec<&ConditionOwned> = conditions.iter().filter(|c| NAMES.contains(&c.name.trim().to_lowercase().as_str())).collect();
        let said: Vec<f64> = named.iter().filter_map(|condition| wavelength(condition)).collect();
        let mut notes = Vec::new();
        let is_one = said.iter().all(|one| said.iter().all(|other| (one - other).abs() <= SAME));
        let from_table = said.first().copied().filter(|_| is_one);
        if from_table.is_none() && !named.is_empty() {
            let why = if is_one {
                "The table has a condition for the laser, but it is no wavelength in nm that a laser has."
            } else {
                "The table names two lasers, so neither is used."
            };
            notes.push(note(NoteLevel::Doubtful, why));
        }
        notes.extend(told(from_table, own.wavelength));
        Ok(Self { wavelength: from_table.or(own.wavelength), notes })
    }
}

/// The wavelength that `condition` says; None where it says none that can be one.
fn wavelength(condition: &ConditionOwned) -> Option<f64> {
    match &condition.value {
        ConditionValueOwned::Number { value, unit } if unit.trim() == NANOMETRES => Some(*value).filter(|value| is_laser(*value)),
        _ => None,
    }
}

/// Which of the two wavelengths is used: that of the table before that of the setting.
fn told(table: Option<f64>, set: Option<f64>) -> Option<NoteOwned> {
    let (level, text) = match (table, set) {
        (Some(table), Some(set)) if (table - set).abs() > SAME => (
            NoteLevel::Doubtful,
            format!(
                "The table says a laser of {} nm and the setting {} nm. That of the table is used.",
                number(table, 3),
                number(set, 3)
            ),
        ),
        (Some(table), _) => (NoteLevel::Told, format!("The table says a laser of {} nm.", number(table, 3))),
        (None, Some(set)) => (NoteLevel::Told, format!("The laser of {} nm is from the setting.", number(set, 3))),
        (None, None) => return None,
    };
    Some(note(level, text))
}

//! The line of silicon, and how far the axis is off by it.

use crate::input::{Bands, SHIFT, error_of, info, optional, places, shifts, with_errors};
use crate::sources::ITOH_2020;
use crate::words::{figure, measures, note, number, with_error};
use eventfull_step_module::api::{FindingsOwned, OutputOwned, PlanOwned, RequestOwned, RoleNeeded, Rows, StepInfoOwned};
use eventfull_step_module::tables::{Measure, NoteLevel, NoteOwned};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, settings};
use shrink_wrap::prelude::*;

/// The needs of the step, by their places.
const PLACES: u16 = 0;
const PLACE_ERRORS: u16 = 1;
/// The places a reference for the line can have: that of silicon, whatever the isotopes and the temperature.
const REFERENCES: [f64; 2] = [500.0, 540.0];
/// The farthest a band is looked for.
const REACH_MAX: f64 = 50.0;

/// Settings of the check against silicon.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq))]
pub struct SiliconSettings {
    /// Where the line of silicon is, in 1/cm, 500 to 540. 520.7 is a customary value; a measurement for a reference material
    /// gave 520.45 with an error of 0.28 at a coverage factor of 2 (doi:10.1002/jrs.6003).
    pub reference: f64,
    /// How far from it a band may be and still count as the line, in 1/cm, more than 0 and at most 50.
    pub reach: f64,
}

impl Default for SiliconSettings {
    fn default() -> Self {
        Self { reference: 520.7, reach: 10.0 }
    }
}

impl Group for SiliconSettings {
    const ID: &'static str = "tech.vhrd.scopewright-raman.silicon";
    const LABEL: &'static str = "Line of silicon";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::silicon::SiliconSettings);

    fn check(&self) -> Result<(), (&'static str, String)> {
        if !(REFERENCES[0]..=REFERENCES[1]).contains(&self.reference) {
            let why = format!("The place is {}, it must be {} to {} {SHIFT}.", self.reference, REFERENCES[0], REFERENCES[1]);
            return Err(("reference", why));
        }
        if self.reach > 0.0 && self.reach <= REACH_MAX {
            return Ok(());
        }
        Err((
            "reach",
            format!("The reach is {}, it must be more than 0 and at most {REACH_MAX} {SHIFT}.", self.reach),
        ))
    }
}

/// The step.
pub(crate) struct Silicon;

impl Step for Silicon {
    fn info(&self) -> StepInfoOwned {
        info(
            "silicon",
            "Check against silicon",
            "Gives how far the axis is off by the line of silicon near 520.7 1/cm. It changes nothing. It misleads where the silicon \
             is strained or hot, or where another band is near: the line moves then, and not the axis.",
            &[SiliconSettings::ID],
            vec![places(), optional("Place error", RoleNeeded::ErrorOf)],
        )
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        shifts(request)?;
        error_of(request, PLACE_ERRORS, PLACES)?;
        let _: SiliconSettings = settings(&request.settings)?;
        let columns = [with_errors("Silicon line", SHIFT, 0), with_errors("Offset", SHIFT, 2)];
        let table = OutputOwned {
            name: "Silicon".into(),
            rows: Rows::Own { rows: Some(1) },
            columns: columns.into_iter().flatten().collect(),
            conditions: vec![],
        };
        Ok(PlanOwned { tables: vec![table], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let own: SiliconSettings = settings(&request.settings)?;
            let bands = Bands::read(&request, &mut desk).await?;
            let off = |band: &Measure| (band.value - own.reference).abs();
            let near = bands.measures(PLACES, PLACE_ERRORS).into_iter().flatten().filter(|band| off(band) <= own.reach);
            let line = near.min_by(|a, b| off(a).total_cmp(&off(b)));
            let offset = line.map(|line| Measure { value: line.value - own.reference, ..line });
            let cells = [line, offset].iter().flat_map(|found| measures(&[*found])).collect();
            desk.give(0, cells).await;
            let figures = [figure("Silicon line", SHIFT, line), figure("Silicon offset", SHIFT, offset)];
            Ok(FindingsOwned {
                figures: figures.into_iter().flatten().collect(),
                notes: vec![said(&own, offset)],
                ..FindingsOwned::default()
            })
        })
    }
}

fn said(own: &SiliconSettings, offset: Option<Measure>) -> NoteOwned {
    let reference = number(own.reference, 3);
    let Some(offset) = offset else {
        let why = format!(
            "No band is within {} {SHIFT} of {reference} {SHIFT}, so nothing is known of the axis.",
            number(own.reach, 3)
        );
        return note(NoteLevel::Doubtful, why);
    };
    note(
        NoteLevel::Told,
        format!(
            "The axis reads {} too high at {reference} {SHIFT}, for silicon without strain at room temperature. The error is that of \
             the fit; the reference has its own: 520.45 ± 0.28 {SHIFT} at a coverage factor of 2 ({ITOH_2020}). \"Correct the axis\" \
             takes the offset away.",
            with_error(offset, SHIFT, 3)
        ),
    )
}

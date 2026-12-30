//! The axis moved by a known offset. It is off until an offset is set.

use crate::convert::ROWS_MAX;
use crate::input::{PLACE, SHIFT, info, shifts};
use crate::words::{note, number};
use eventfull_step_module::api::{
    FindingsOwned, OutputColumnOwned, OutputOwned, PlanOwned, Relation, RequestOwned, RoleNeeded, Rows, StepInfoOwned,
};
use eventfull_step_module::tables::{CellsOwned, KindOwned, NoteLevel, Stored};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, need, settings};
use shrink_wrap::prelude::*;

/// The greatest offset. An axis that is further off needs a calibration by several lines.
const OFFSET_MAX: f64 = 100.0;

/// Settings of the corrected axis.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Default))]
pub struct AxisSettings {
    /// How much too high the axis reads, in 1/cm, -100 to 100. "Check against silicon" gives it as the offset. It is taken from
    /// every place. Not set: the axis stays as it is.
    pub offset: Option<f64>,
}

impl Group for AxisSettings {
    const ID: &'static str = "tech.vhrd.scopewright-raman.axis";
    const LABEL: &'static str = "Offset of the axis";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::axis::AxisSettings);

    fn check(&self) -> Result<(), (&'static str, String)> {
        match self.offset {
            Some(offset) if !(-OFFSET_MAX..=OFFSET_MAX).contains(&offset) => {
                Err(("offset", format!("The offset is {offset} {SHIFT}, it must be -{OFFSET_MAX} to {OFFSET_MAX}.")))
            }
            _ => Ok(()),
        }
    }
}

/// The step.
pub(crate) struct Axis;

impl Step for Axis {
    fn info(&self) -> StepInfoOwned {
        info(
            "axis",
            "Correct the axis",
            "Takes a known offset from a Raman axis. It does nothing until the offset is set. It misleads where the spectrometer is \
             off by a different amount at each end: one line shows only the offset beside itself.",
            &[AxisSettings::ID],
            vec![need("Axis", RoleNeeded::Independent)],
        )
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let mut axis = shifts(request)?.clone();
        axis.kind = KindOwned::Number { stored: Stored::F64 };
        let _: AxisSettings = settings(&request.settings)?;
        let table = OutputOwned {
            name: "Corrected axis".into(),
            rows: Rows::Of { table: 0 },
            columns: vec![OutputColumnOwned { column: axis, relation: Relation::Replaces(PLACE) }],
            conditions: vec![],
        };
        Ok(PlanOwned { tables: vec![table], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let own: AxisSettings = settings(&request.settings)?;
            let axis = desk.numbers(ROWS_MAX).await?.into_iter().next().and_then(|table| table.into_iter().next());
            let mut axis = axis.unwrap_or_default();
            let said = match own.offset {
                Some(offset) => {
                    for place in &mut axis {
                        *place -= offset;
                    }
                    note(
                        NoteLevel::Told,
                        format!(
                            "{} {SHIFT} is taken from every place. This assumes that the axis is off by the same amount everywhere.",
                            number(offset, 3)
                        ),
                    )
                }
                None => note(NoteLevel::Told, "The axis is as it was: no offset is set."),
            };
            desk.give(0, vec![CellsOwned::numbers(axis)]).await;
            Ok(FindingsOwned { notes: vec![said], ..FindingsOwned::default() })
        })
    }
}

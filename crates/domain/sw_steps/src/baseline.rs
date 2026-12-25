//! Takes a smooth baseline away.

use crate::line::{ACROSS, Line, VALUES, columns, needs, refused, through};
use eventfull_curve::{BaselineSettings as Method, Region, remove_baseline_in_turns};
use eventfull_step_module::api::{
    DrawnAs, DrawnOwned, FindingsOwned, InputInfoOwned, OutputColumnOwned, OutputOwned, PlanOwned, Relation, RequestOwned, Rows,
    StepInfoOwned,
};
use eventfull_step_module::tables::{CellsOwned, ColumnOwned, DrawnRegionsOwned, NoteLevel, NoteOwned, Place};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, settings, unfit};
use shrink_wrap::prelude::*;

/// Settings of the baseline.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct BaselineSettings<'i> {
    /// How stiff the baseline is, 1 to 1e18. Too soft a one follows wide bands and takes a part of them away.
    pub stiffness: f64,
    /// Regions the baseline does not look at, such as wide bands. It is drawn across them.
    pub left_out: eventfull_step_module::tables::DrawnRegions<'i>,
}

impl Default for BaselineSettingsOwned {
    fn default() -> Self {
        Self { stiffness: 1e5, left_out: DrawnRegionsOwned::default() }
    }
}

impl Group for BaselineSettingsOwned {
    const ID: &'static str = "tech.vhrd.scopewright-steps.baseline";
    const LABEL: &'static str = "Baseline";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::baseline::BaselineSettings);

    fn check(&self) -> Result<(), (&'static str, String)> {
        Method::arpls(self.stiffness).map(drop).map_err(|error| ("stiffness", format!("{error}.")))
    }
}

/// The step.
pub(crate) struct Baseline;

impl Step for Baseline {
    fn info(&self) -> StepInfoOwned {
        StepInfoOwned {
            id: "baseline".into(),
            label: "Take the baseline away".into(),
            about: "Takes a smooth curve under the bands away. It misleads where a band is about as wide as the baseline bends: \
                    a part of the band goes with it."
                .into(),
            menu: "Baseline".into(),
            settings: vec![BaselineSettingsOwned::ID.into()],
            inputs: vec![InputInfoOwned {
                label: "Curve".into(),
                tables_min: 1,
                tables_max: 1,
                needs: needs(),
            }],
            drawn: vec![DrawnOwned {
                group: BaselineSettingsOwned::ID.into(),
                field: "left_out".into(),
                shape: DrawnAs::Regions,
                items_max: eventfull_curve::MASKS_MAX as u16,
                input: 0,
                across: 0,
            }],
        }
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let (across, values) = columns(request)?;
        method(request, &across)?;
        let baseline = ColumnOwned { name: format!("{} baseline", values.name), ..values.clone() };
        let made = |column, relation| OutputColumnOwned { column, relation };
        let table = OutputOwned {
            name: "Without baseline".into(),
            rows: Rows::Of { table: 0 },
            columns: vec![
                made(values, Relation::Replaces(VALUES)),
                made(baseline, Relation::TakenFrom(VALUES)),
            ],
            conditions: vec![],
        };
        Ok(PlanOwned { tables: vec![table], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let method = method(&request, &columns(&request)?.0)?;
            let line = Line::read(&mut desk).await?;
            let run = remove_baseline_in_turns(&line.curve()?, &method);
            let made = through(&mut desk, run).await?;
            let notes = vec![converged(made.converged, made.iterations)];
            let rows = [made.y, made.removed].map(|values| CellsOwned::numbers(line.as_rows(values)));
            desk.give(0, rows.into()).await;
            Ok(FindingsOwned { notes, ..FindingsOwned::default() })
        })
    }
}

/// The method the request's settings choose, over the column `across`.
fn method(request: &RequestOwned, across: &ColumnOwned) -> StepResult<Method> {
    let own: BaselineSettingsOwned = settings(&request.settings)?;
    let mut method = Method::arpls(own.stiffness).map_err(|error| refused(VALUES, error))?;
    if !own.left_out.regions.is_empty() && own.left_out.unit != across.unit {
        let why = format!("The regions left out are in \"{}\", and the axis is in \"{}\".", own.left_out.unit, across.unit);
        return Err(unfit(Place::Column(ACROSS), why));
    }
    for region in &own.left_out.regions {
        let region = Region::new(region.from, region.to).map_err(|error| refused(ACROSS, error))?;
        method = method.without(region).map_err(|error| refused(ACROSS, error))?;
    }
    Ok(method)
}

/// Whether the rounds came to an end by themselves.
fn converged(has: bool, rounds: usize) -> NoteOwned {
    let (level, text) = if has {
        (NoteLevel::Told, format!("The baseline settled after {rounds} rounds."))
    } else {
        (
            NoteLevel::Doubtful,
            format!("The baseline did not settle in {rounds} rounds. Look at it before you rely on it."),
        )
    };
    NoteOwned { level, place: Place::Table(0), text }
}

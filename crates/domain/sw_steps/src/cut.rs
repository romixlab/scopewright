//! Keeps one region of a curve.

use crate::drawn::{drawn, region};
use crate::line::{ACROSS, Field, Line, VALUES, columns, curve_in, made, refuse};
use crate::words::{digits, many, sentence, told, with_unit};
use eventfull_curve::{Region, cut};
use eventfull_step_module::api::{DrawnAs, FindingsOwned, OutputOwned, PlanOwned, Relation, RequestOwned, Rows, StepInfoOwned};
use eventfull_step_module::tables::{CellsOwned, ColumnOwned};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, settings};
use shrink_wrap::prelude::*;

/// Settings of the cut.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq, Default))]
pub struct CutSettings<'i> {
    /// The region to keep, both its ends included. The rows outside it do not come out.
    pub kept: eventfull_step_module::tables::DrawnRegions<'i>,
}

type Own = CutSettingsOwned;

impl Group for CutSettingsOwned {
    const ID: &'static str = "tech.vhrd.scopewright-steps.cut";
    const LABEL: &'static str = "Region";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::cut::CutSettings);

    fn check(&self) -> Result<(), Field> {
        // a region is drawn on an axis: the step checks it there
        Ok(())
    }
}

/// The step.
pub(crate) struct Cut;

impl Step for Cut {
    fn info(&self) -> StepInfoOwned {
        StepInfoOwned {
            id: "cut".into(),
            label: "Cut a region out".into(),
            about: "Keeps the rows of one region. It misleads later steps where it cuts close to a band: a baseline or a fit needs \
                    some of the curve on both sides of each band."
                .into(),
            menu: "Range".into(),
            settings: vec![Own::ID.into()],
            inputs: vec![curve_in()],
            drawn: vec![drawn::<Own>("kept", DrawnAs::Regions, 1)],
        }
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let (across, values) = columns(request)?;
        kept(request, &across)?;
        let table = OutputOwned {
            name: "Region".into(),
            rows: Rows::Own { rows: None },
            columns: vec![made(across, Relation::Replaces(ACROSS)), made(values, Relation::Replaces(VALUES))],
            conditions: vec![],
        };
        Ok(PlanOwned { tables: vec![table], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let across = columns(&request)?.0;
            let region = kept(&request, &across)?;
            let line = Line::read(&mut desk).await?;
            let made = cut(&line.curve()?, region).map_err(|error| refuse::<Own>(("kept", sentence(error))))?;
            let text = format!(
                "{} of {} kept, from {} to {}.",
                made.rows.len(),
                many(line.x.len(), "row"),
                digits(region.from()),
                with_unit(region.to(), &across.unit)
            );
            let rows = [made.x, made.y].map(|values| CellsOwned::numbers(line.as_rows(values)));
            desk.give(0, rows.into()).await;
            Ok(FindingsOwned { notes: vec![told(text)], ..FindingsOwned::default() })
        })
    }
}

/// The region to keep.
fn kept(request: &RequestOwned, across: &ColumnOwned) -> StepResult<Region> {
    let own: Own = settings(&request.settings)?;
    let kept = region::<Own>("kept", &own.kept, across)?;
    kept.ok_or_else(|| refuse::<Own>(("kept", "Draw the region to keep.".to_owned())))
}

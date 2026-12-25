//! Smooths a curve, or gives a derivative of the smooth curve.

use crate::line::{Field, Line, VALUES, at, columns, curve_in, made, refuse, taken_away, through};
use crate::units::derivative;
use crate::words::{doubtful, many, named, told};
use eventfull_curve::{SmoothSettings as Method, smooth_in_turns};
use eventfull_step_module::api::{FindingsOwned, OutputOwned, PlanOwned, Relation, RequestOwned, Rows, StepInfoOwned};
use eventfull_step_module::tables::{CellsOwned, ColumnOwned, NoteOwned};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, settings};
use exact_units::prefix::One;
use exact_units::units::{Ratio, Row};
use exact_units::{Count, Fixed, Range};
use shrink_wrap::prelude::*;

/// Settings of the smoothing.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct SmoothSettings {
    /// The rows a polynomial is laid through at a time, an odd number. A band keeps its height where this is no more than the
    /// rows it has at half its height.
    pub window: Count<Row, u16, Range<1, 1001>>,
    /// The highest power of the polynomial, less than the window. A higher one keeps narrow bands better and smooths less.
    pub degree: Fixed<Ratio, One, u8, Range<0, 8>>,
    /// The order of the derivative by the axis across, at most the degree: 0 gives the smooth curve itself, 1 its slope, 2
    /// its bend.
    pub derivative: Fixed<Ratio, One, u8, Range<0, 8>>,
}

impl Default for SmoothSettings {
    fn default() -> Self {
        Self {
            window: Count::<_, u16, _>::bounded(7),
            degree: Fixed::<_, _, u8, _>::bounded(2),
            derivative: Fixed::<_, _, u8, _>::bounded(0),
        }
    }
}

impl Group for SmoothSettings {
    const ID: &'static str = "tech.vhrd.scopewright-steps.smooth";
    const LABEL: &'static str = "Smoothing";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::smooth::SmoothSettings);

    fn check(&self) -> Result<(), Field> {
        self.method().map(drop)
    }
}

impl SmoothSettings {
    fn method(&self) -> Result<Method, Field> {
        let window = usize::from(self.window.get());
        Method::new(window, 0).map_err(at("window"))?;
        let method = Method::new(window, usize::from(self.degree.get())).map_err(at("degree"))?;
        method.derivative(self.order()).map_err(at("derivative"))
    }

    fn order(&self) -> usize {
        usize::from(self.derivative.get())
    }
}

/// The step.
pub(crate) struct Smooth;

impl Step for Smooth {
    fn info(&self) -> StepInfoOwned {
        StepInfoOwned {
            id: "smooth".into(),
            label: "Smooth".into(),
            about: "Lays a polynomial through a moving window (Savitzky-Golay), or gives its derivative. It misleads where the \
                    window is wider than a band: the band gets lower and wider. Errors of a fit to the result are too small."
                .into(),
            menu: "Clean".into(),
            settings: vec![SmoothSettings::ID.into()],
            inputs: vec![curve_in()],
            drawn: vec![],
        }
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let (across, values) = columns(request)?;
        let own: SmoothSettings = settings(&request.settings)?;
        let table = match own.order() {
            0 => taken_away("Smooth", values, "smoothed away"),
            order => slopes(&across, &values, order),
        };
        Ok(PlanOwned { tables: vec![table], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let own: SmoothSettings = settings(&request.settings)?;
            let method = own.method().map_err(refuse::<SmoothSettings>)?;
            let line = Line::read(&mut desk).await?;
            let made = through(&mut desk, smooth_in_turns(&line.curve()?, &method)).await?;
            let notes = notes(&own, &line, &made.y);
            let rows = [made.y, made.removed].map(|values| CellsOwned::numbers(line.as_rows(values)));
            desk.give(0, rows.into()).await;
            Ok(FindingsOwned { notes, ..FindingsOwned::default() })
        })
    }
}

/// The table of a derivative. It has another unit than the values, so it stands beside them.
fn slopes(across: &ColumnOwned, values: &ColumnOwned, order: usize) -> OutputOwned {
    let slope = ColumnOwned {
        name: named(&values.name, &format!("derivative {order}")),
        unit: derivative(&values.unit, &across.unit, order),
        ..values.clone()
    };
    let removed = ColumnOwned { name: named(&values.name, "smoothed away"), ..values.clone() };
    OutputOwned {
        name: format!("Derivative {order}"),
        rows: Rows::Of { table: 0 },
        columns: vec![made(slope, Relation::New), made(removed, Relation::TakenFrom(VALUES))],
        conditions: vec![],
    }
}

fn notes(own: &SmoothSettings, line: &Line, smooth: &[f64]) -> Vec<NoteOwned> {
    let window = many(usize::from(own.window.get()), "row");
    let mut notes = vec![told(format!(
        "Each value comes from {window}, so neighbouring rows are no longer independent: the errors of a fit to them are too \
         small. Fit the curve before it was smoothed."
    ))];
    let lost = line.y.iter().zip(smooth).filter(|(before, after)| !before.is_nan() && after.is_nan()).count();
    if lost > 0 {
        notes.push(doubtful(format!(
            "{} beside missing cells have no value now: too few rows of their window are there.",
            many(lost, "row")
        )));
    }
    notes
}

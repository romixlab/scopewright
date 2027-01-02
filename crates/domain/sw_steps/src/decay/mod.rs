//! Measures the bursts of a signal: how each decays, whether it rings, and how large it is.

mod found;
mod spans;

use crate::line::{ACROSS, Field, Line, ROWS_MAX, VALUES, columns, curve_in, made, same_unit};
use crate::units::{derivative, product};
use crate::words::{figure, many, measure, told};
use eventfull_step_module::api::{
    FigureOwned, FindingsOwned, InputInfoOwned, OutputColumnOwned, OutputOwned, PlanOwned, Relation, RequestOwned, RoleNeeded, Rows,
    StepInfoOwned,
};
use eventfull_step_module::tables::{ColumnAt, ColumnOwned, KindOwned, NoteOwned, Place, Role};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, column, need, settings, share, too_large, unfit};
use exact_units::Count;
use exact_units::units::Sample;
use found::{Found, cells};
use shrink_wrap::prelude::*;
use spans::{Span, spans, step_of};
use sw_burst_maths::{SHAPE_PARTS, Terms};

/// The starts of the bursts.
const STARTS: ColumnAt = ColumnAt { table: 1, column: 0 };
/// Their ends.
const ENDS: ColumnAt = ColumnAt { table: 1, column: 1 };
/// The most bursts of one table.
const BURSTS_MAX: usize = 100_000;
/// After so many samples the step rests, so that it can be stopped.
const TURN_SAMPLES: Count<Sample, u32> = Count::new(1 << 16);

/// Settings of the bursts.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Eq, Default))]
pub struct DecaySettings {
    /// Looks for a second exponential. It stays only where the envelope clearly has it.
    pub second: bool,
    /// Gives the shape of each burst too: its height in eight equal parts, the highest 1.
    pub shape: bool,
}

impl Group for DecaySettings {
    const ID: &'static str = "tech.vhrd.scopewright-steps.decay";
    const LABEL: &'static str = "Bursts";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::decay::DecaySettings);

    fn check(&self) -> Result<(), Field> {
        Ok(())
    }
}

/// The step.
pub(crate) struct DecayOfBursts;

impl Step for DecayOfBursts {
    fn info(&self) -> StepInfoOwned {
        StepInfoOwned {
            id: "decay".into(),
            label: "Decay of bursts".into(),
            about: "Fits a·exp(-t/tau) to the envelope of each burst after its peak. A second table gives where bursts start and end; \
                    without it the curve is one burst. It misleads where the next burst begins before one has faded."
                .into(),
            menu: "Bursts".into(),
            settings: vec![DecaySettings::ID.into()],
            inputs: vec![
                curve_in(),
                InputInfoOwned {
                    label: "Bursts".into(),
                    tables_min: 0,
                    tables_max: 1,
                    needs: vec![need("Start", RoleNeeded::Independent), need("End", RoleNeeded::Any)],
                },
            ],
            drawn: vec![],
        }
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let (across, values) = columns(request)?;
        let own: DecaySettings = settings(&request.settings)?;
        let rows = match request.tables.get(1) {
            Some(bursts) => {
                for at in [STARTS, ENDS] {
                    let places = column(request, at)?;
                    same_unit((&places.unit, &across.unit), at, |places, axis| {
                        format!("The bursts are placed in \"{places}\", and the axis is in \"{axis}\".")
                    })?;
                }
                Some(bursts.rows)
            }
            None => None,
        };
        let table = OutputOwned {
            name: "Bursts".into(),
            rows: Rows::Own { rows },
            columns: described(&across, &values, own.shape),
            conditions: vec![],
        };
        Ok(PlanOwned { tables: vec![table], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let (across, values) = columns(&request)?;
            let own: DecaySettings = settings(&request.settings)?;
            let mut tables = desk.numbers(2 * ROWS_MAX).await?.into_iter();
            let line = Line::of(tables.next().unwrap_or_default());
            line.curve()?;
            let step = step_of(&line.x).ok_or_else(uneven)?;
            let spans = match tables.next() {
                Some(bursts) => spans(&line.x, &bursts),
                None => vec![Span::whole(&line.x)],
            };
            if spans.len() > BURSTS_MAX {
                return Err(too_large(format!("The step takes {BURSTS_MAX} bursts at most, and the table has {}.", spans.len())));
            }
            let terms = if own.second { Terms::UpToTwo } else { Terms::One };
            let found = measured(&mut desk, &line, &spans, (step, terms)).await;
            desk.give(0, cells(&found, own.shape)?).await;
            Ok(FindingsOwned {
                figures: figures(&found, &across, &values),
                notes: notes(&found),
                ..FindingsOwned::default()
            })
        })
    }
}

/// What was measured of the bursts of `line` at `spans`, with a rest for `desk` now and then.
async fn measured(desk: &mut Desk, line: &Line, spans: &[Span], (step, terms): (f64, Terms)) -> Vec<Found> {
    let mut found = Vec::with_capacity(spans.len());
    let mut since = 0;
    for (span, done) in spans.iter().zip(1_usize..) {
        found.push(Found::of(span, &line.y, (step, terms)));
        since += span.samples.len();
        if since >= TURN_SAMPLES.get() as usize {
            since = 0;
            desk.rest(Some(share(done as f64 / spans.len() as f64))).await;
        }
    }
    found
}

fn uneven() -> eventfull_step_module::tables::JobErrorOwned {
    let why = "A decay needs at least 2 places at even distances. Read the curve at even places first.";
    unfit(Place::Column(ACROSS), why)
}

/// The unit of a frequency over an axis in `unit`.
fn per(unit: &str) -> String {
    if unit == "s" { "Hz".to_owned() } else { derivative("", unit, 1) }
}

/// The columns as they are planned, in the order of [cells].
fn described(across: &ColumnOwned, values: &ColumnOwned, has_shape: bool) -> Vec<OutputColumnOwned> {
    let x = across.unit.as_str();
    let y = values.unit.as_str();
    let column = |name: &str, unit: &str, role| ColumnOwned {
        name: name.to_owned(),
        unit: unit.to_owned(),
        role,
        kind: values.kind.clone(),
    };
    let power = product(&product(y, y), x);
    let rate = per(x);
    let measured = [
        ("End", x, Role::Measured),
        ("Length", x, Role::Measured),
        ("Peak", y, Role::Measured),
        ("Energy", power.as_str(), Role::Measured),
        ("Decay", x, Role::Measured),
        ("Decay error", x, Role::ErrorOf(5)),
        ("Second decay", x, Role::Measured),
        ("Second decay error", x, Role::ErrorOf(7)),
        ("Frequency", rate.as_str(), Role::Measured),
        ("Fit quality", "", Role::Measured),
        ("Spacing", x, Role::Measured),
    ];
    let mut columns = vec![made(column("Start", x, Role::Independent), Relation::Replaces(ACROSS))];
    columns.extend(measured.map(|(name, unit, role)| made(column(name, unit, role), Relation::New)));
    if has_shape {
        columns.extend((1..=SHAPE_PARTS).map(|part| made(column(&format!("Shape {part}"), "", Role::Measured), Relation::New)));
    }
    let why = ColumnOwned { kind: KindOwned::Text, ..column("No decay", "", Role::Label) };
    columns.push(made(why, Relation::New));
    columns
}

/// The numbers of the burst where it is the only one.
fn figures(found: &[Found], across: &ColumnOwned, values: &ColumnOwned) -> Vec<FigureOwned> {
    let [Found { measured: Some(one), step, .. }] = found else {
        return vec![];
    };
    let x = across.unit.as_str();
    let mut figures = vec![figure("Peak", &values.unit, Place::Column(VALUES), measure(one.peak, None))];
    if let Ok(decay) = &one.decay {
        for (name, term) in [("Decay", Some(decay.first)), ("Second decay", decay.second)] {
            let number = term.and_then(|term| measure(term.tau * step, Some(term.tau_error * step)));
            figures.push(figure(name, x, Place::All, number));
        }
        figures.push(figure("Fit quality", "", Place::All, measure(decay.quality, None)));
    }
    figures.push(figure("Frequency", &per(x), Place::All, one.ring.and_then(|ring| measure(ring / step, None))));
    figures.into_iter().flatten().collect()
}

fn notes(found: &[Found]) -> Vec<NoteOwned> {
    if found.is_empty() {
        return vec![told("The table of bursts has no rows.")];
    }
    let without: Vec<&str> = found.iter().filter_map(Found::why).collect();
    if without.is_empty() {
        return vec![told(format!("{}, and a decay was found in all.", many(found.len(), "burst")))];
    }
    let mut kinds: Vec<(&str, usize)> = Vec::new();
    for why in &without {
        match kinds.iter_mut().find(|(kind, _)| kind == why) {
            Some((_, times)) => *times += 1,
            None => kinds.push((why, 1)),
        }
    }
    let listed: Vec<String> = kinds.iter().map(|(why, times)| format!("{times} {why}")).collect();
    let all = many(found.len(), "burst");
    vec![told(format!("{} of {all} without a decay: {}.", without.len(), listed.join(", ")))]
}

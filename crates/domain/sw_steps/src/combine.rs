//! Makes one curve out of repeated scans, with the error of each point.

use crate::line::{ACROSS, Field, Line, ROWS_MAX, VALUES, at, columns, made, refuse, refused, turns};
use crate::words::{cut, digits, doubtful, figure, many, measure, named, told, with_unit};
use eventfull_curve::{
    CombineSettings as Method, Combined, Curve, CurveError, NOISE_WINDOW_MAX, SCANS_MAX, combine_scans_in_turns, noise_of,
};
use eventfull_step_module::api::{
    FigureOwned, FindingsOwned, InputInfoOwned, NeedOwned, OutputOwned, PlanOwned, Relation, RequestOwned, RoleNeeded, Rows, StepInfoOwned,
};
use eventfull_step_module::tables::{
    CellsOwned, ColumnAt, ColumnOwned, JobErrorOwned, KindOwned, MarkAt, MarkOwned, NAME_MAX, NoteOwned, Place, Role, Stored,
};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, column, need, settings, unfit};
use exact_units::prefix::One;
use exact_units::units::{Item, Ratio};
use exact_units::{Count, Fixed, Range};
use shrink_wrap::prelude::*;

/// The most values left out that get a mark each.
const MARKS_SHOWN_MAX: usize = 1000;
/// The share of values left out above which the scans differ by more than cosmic rays.
const DROPPED_SHARE: f64 = 0.01;
/// So many times the noise of a scan, and the scatter between scans is more than noise.
const APART_MIN: f64 = 1.5;

/// Settings of the scans.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq))]
pub struct CombineSettings {
    /// The highest power of what each scan has of its own beneath the curve: 0 a level, 1 a slope too. It is taken off, and the
    /// mean of all stays. Not set: the scans are taken as they are.
    pub level: Option<Fixed<Ratio, One, u8, Range<0, 8>>>,
    /// Lets each scan have a strength of its own, as where the light fades. Only for curves that stand far out of the noise.
    pub strength: bool,
    /// From how many times its noise off the other scans a value is left out, such as a cosmic ray, 3 to 100.
    pub threshold: f64,
    /// Over how many rows the noise is read, an odd number. Fewer follow a noise that changes along the curve, more read it
    /// better.
    pub window: Count<Item, u16, Range<5, 1001>>,
}

const _: () = assert!(NOISE_WINDOW_MAX == 1001, "the range of the window is that of the curve crate");

impl Default for CombineSettings {
    fn default() -> Self {
        Self {
            level: Some(Fixed::<_, _, u8, _>::bounded(1)),
            strength: false,
            threshold: 5.0,
            window: Count::<_, u16, _>::bounded(31),
        }
    }
}

type Own = CombineSettings;

impl Group for CombineSettings {
    const ID: &'static str = "tech.vhrd.scopewright-steps.combine";
    const LABEL: &'static str = "Repeated scans";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::combine::CombineSettings);

    fn check(&self) -> Result<(), Field> {
        self.method().map(|_| ())
    }
}

impl CombineSettings {
    fn method(&self) -> Result<Method, Field> {
        Method::default()
            .strength(self.strength)
            .level(self.level.map(|degree| usize::from(degree.get())))
            .map_err(at("level"))?
            .threshold(self.threshold)
            .map_err(at("threshold"))?
            .window(usize::from(self.window.get()))
            .map_err(at("window"))
    }
}

/// The step.
pub(crate) struct Combine;

impl Step for Combine {
    fn info(&self) -> StepInfoOwned {
        let scans = NeedOwned {
            columns_max: SCANS_MAX as u16,
            ..need("Values of each scan", RoleNeeded::Measured)
        };
        StepInfoOwned {
            id: "combine".into(),
            label: "Combine repeated scans".into(),
            about: "Makes one curve out of 3 or more scans of the same thing, with the error of each point. A cosmic ray in one scan is \
                    left out. It misleads where a ripple or a background is the same in each scan: it stays, and no error counts it."
                .into(),
            menu: "Clean".into(),
            settings: vec![Own::ID.into()],
            inputs: vec![InputInfoOwned {
                label: "Scans".into(),
                tables_min: 1,
                tables_max: SCANS_MAX as u16,
                needs: vec![need("Axis across", RoleNeeded::Independent), scans],
            }],
            drawn: vec![],
        }
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let (across, values) = columns(request)?;
        settings::<Own>(&request.settings)?.method().map_err(refuse::<Own>)?;
        same_units(request, &across, &values)?;
        let error = ColumnOwned {
            name: named(&values.name, "error"),
            role: Role::ErrorOf(1),
            kind: KindOwned::Number { stored: Stored::F64 },
            ..values.clone()
        };
        let table = OutputOwned {
            name: "Combined scans".into(),
            rows: Rows::Own { rows: request.tables.first().map(|table| table.rows) },
            columns: vec![
                made(across, Relation::Replaces(ACROSS)),
                made(values, Relation::Replaces(VALUES)),
                made(error, Relation::New),
            ],
            conditions: vec![],
        };
        Ok(PlanOwned { tables: vec![table], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let (across, values) = columns(&request)?;
            let own: Own = settings(&request.settings)?;
            let method = own.method().map_err(refuse::<Own>)?;
            let scans = scans(&request, &mut desk).await?;
            let curves = scans
                .iter()
                .map(|scan| Curve::new(&scan.line.x, &scan.line.y).map_err(|error| scan.line.no_curve(scan.across(), error)))
                .collect::<StepResult<Vec<_>>>()?;
            let run = combine_scans_in_turns(&curves, &method);
            let one = turns(&mut desk, run, [0.0, 1.0]).await.map_err(|error| uncombined(&scans, &across, error))?;
            let findings = findings(&own, &one, &scans, &curves, &across, &values);
            let Some(first) = scans.first() else { return Ok(findings) };
            let rows = [first.line.x.clone(), one.y, one.error];
            desk.give(0, rows.into_iter().map(|values| CellsOwned::numbers(first.line.as_rows(values))).collect())
                .await;
            Ok(findings)
        })
    }
}

/// Refuses scans whose axes or values are in different units.
fn same_units(request: &RequestOwned, across: &ColumnOwned, values: &ColumnOwned) -> StepResult<()> {
    for (input, table) in request.tables.iter().zip(0_u16..) {
        for place in (0..input.columns.len()).filter_map(|place| u16::try_from(place).ok()) {
            let at = ColumnAt { table, column: place };
            let first = if place == 0 { across } else { values };
            let unit = &column(request, at)?.unit;
            if *unit != first.unit {
                let why = format!("This column is in \"{unit}\", and that of the first scan in \"{}\".", first.unit);
                return Err(unfit(Place::Column(at), why));
            }
        }
    }
    Ok(())
}

/// One scan: a column of values over the axis of its table.
struct Scan {
    table: u16,
    name: String,
    line: Line,
}

impl Scan {
    const fn across(&self) -> ColumnAt {
        ColumnAt { table: self.table, column: 0 }
    }
}

/// The scans of all tables, in their order.
async fn scans(request: &RequestOwned, desk: &mut Desk) -> StepResult<Vec<Scan>> {
    let tables = desk.numbers(ROWS_MAX * request.tables.len() as u64).await?;
    let mut scans = Vec::new();
    for ((columns, input), table) in tables.into_iter().zip(&request.tables).zip(0_u16..) {
        let has_one = columns.len() == 2;
        let mut columns = columns.into_iter();
        let x = columns.next().unwrap_or_default();
        for (y, column) in columns.zip(input.columns.iter().skip(1)) {
            // a file for each scan has its name on the table, a file of all on the columns
            let name = if has_one && request.tables.len() > 1 {
                &input.name
            } else {
                &column.column.name
            };
            scans.push(Scan {
                table,
                name: format!("scan {} ({})", scans.len() + 1, cut(name, NAME_MAX / 2)),
                line: Line::of(vec![x.clone(), y]),
            });
        }
    }
    Ok(scans)
}

/// Why the scans make no curve.
fn uncombined(scans: &[Scan], across: &ColumnOwned, error: CurveError) -> JobErrorOwned {
    match error {
        CurveError::OtherPlaces { scan, row } => {
            let place = scans.first().and_then(|first| first.line.x.get(row));
            let place = place.map_or_else(|| "the end".to_owned(), |x| with_unit(*x, &across.unit));
            let at = scans.get(scan).map_or(ACROSS, Scan::across);
            unfit(
                Place::Column(at),
                format!("At {place} the rows are at other places than in the first scan. Read this scan at the places of the first one."),
            )
        }
        CurveError::Undetermined(_) => {
            let why = "The curve stands too little out of the noise to say how strong each scan is. Turn it off.";
            refuse::<Own>(("strength", why.to_owned()))
        }
        other => refused(VALUES, other),
    }
}

fn findings(own: &Own, one: &Combined, scans: &[Scan], curves: &[Curve<'_>], across: &ColumnOwned, values: &ColumnOwned) -> FindingsOwned {
    let name = |scan: usize| scans.get(scan).map_or("", |scan| scan.name.as_str());
    let marks = one.dropped.iter().take(MARKS_SHOWN_MAX).map(|dropped| MarkOwned {
        across: ACROSS,
        name: cut(&format!("Left out of {}", name(dropped.scan)), NAME_MAX).to_owned(),
        at: MarkAt::Point(dropped.x),
    });
    let mut figures: Vec<FigureOwned> = Vec::new();
    for (at, scan) in one.scans.iter().enumerate() {
        let mut add = |what: &str, unit: &str, value: f64| {
            figures.extend(figure(format!("{what} of {}", name(at)), unit, Place::Table(0), measure(value, None)));
        };
        add("Noise", &values.unit, scan.noise);
        if own.level.is_some() {
            add("Level", &values.unit, scan.level);
        }
        if own.strength {
            add("Strength", "", scan.strength);
        }
    }
    FindingsOwned {
        marks: marks.collect(),
        figures,
        notes: notes(one, curves, across, values),
        ..FindingsOwned::default()
    }
}

fn notes(one: &Combined, curves: &[Curve<'_>], across: &ColumnOwned, values: &ColumnOwned) -> Vec<NoteOwned> {
    let mut errors: Vec<f64> = one.error.iter().copied().filter(|error| !error.is_nan()).collect();
    errors.sort_by(f64::total_cmp);
    let usual = errors.get(errors.len() / 2).copied().unwrap_or(f64::NAN);
    let mut notes = vec![told(format!(
        "{} make one curve. Half of its points have an error of {} or less, taken from the scatter between the scans. What is the \
         same in each scan, such as a ripple or a background, stays, and the error does not count it.",
        many(curves.len(), "scan"),
        with_unit(usual, &values.unit)
    ))];
    if !one.dropped.is_empty() {
        let shown = if one.dropped.len() > MARKS_SHOWN_MAX {
            format!(" The first {MARKS_SHOWN_MAX} have a mark.")
        } else {
            String::new()
        };
        let text = format!(
            "{} left out: far off the other scans at the same place, as a cosmic ray is.{shown}",
            if one.dropped.len() == 1 {
                "1 value was".to_owned()
            } else {
                format!("{} values were", one.dropped.len())
            }
        );
        let all = curves.iter().map(Curve::len).sum::<usize>() as f64;
        notes.push(if one.dropped.len() as f64 > DROPPED_SHARE * all {
            doubtful(format!("{text} That is more than cosmic rays make: the scans differ in themselves."))
        } else {
            told(text)
        });
    }
    if let Some(x) = one.unsure.first().and_then(|row| curves.first()?.x().get(*row)) {
        notes.push(doubtful(format!(
            "At {} the scans disagree and none could be told to be the wrong one, first at {}. The error there is that of their \
             scatter.",
            many(one.unsure.len(), "place"),
            with_unit(*x, &across.unit)
        )));
    }
    notes.extend(apart(one, curves));
    notes
}

/// A warning where the scans lie farther apart than their noise explains.
fn apart(one: &Combined, curves: &[Curve<'_>]) -> Option<NoteOwned> {
    let ratios = one.scans.iter().zip(curves).filter_map(|(scan, curve)| {
        let own = noise_of(curve)? / scan.strength;
        (own > 0.0).then(|| scan.noise / own)
    });
    let mut ratios: Vec<f64> = ratios.collect();
    ratios.sort_by(f64::total_cmp);
    let ratio = *ratios.get(ratios.len() / 2)?;
    (ratio > APART_MIN).then(|| {
        doubtful(format!(
            "The scans lie {} times as far apart as their noise from row to row explains: something changes from scan to scan. The \
             error counts it. A higher power of the level may take it off.",
            digits((ratio * 10.0).round() / 10.0)
        ))
    })
}

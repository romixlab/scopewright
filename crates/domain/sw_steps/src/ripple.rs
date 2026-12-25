//! Takes a periodic ripple away.

use crate::drawn::{drawn, region};
use crate::line::{Field, Line, VALUES, at, columns, curve_in, refuse, refused, taken_away, turns};
use crate::words::{digits, figure, measure, sentence, told, with_unit};
use eventfull_curve::{CurveError, Region, Ripple, RippleSettings as Method, remove_ripple_in_turns};
use eventfull_step_module::api::{DrawnAs, FigureOwned, FindingsOwned, PlanOwned, RequestOwned, StepInfoOwned};
use eventfull_step_module::tables::{CellsOwned, ColumnOwned, DrawnRegionsOwned, JobErrorOwned, NoteOwned, Place};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, settings};
use exact_units::prefix::One;
use exact_units::units::Ratio;
use exact_units::{Fixed, Range};
use shrink_wrap::prelude::*;

/// Settings of the search for a ripple.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct RippleSettings<'i> {
    /// The shortest period looked for, more than 0, in the unit of the axis across. It must be at least four rows long. Read
    /// it off the plot, from one top of the ripple to the next, and allow some room.
    pub shortest: f64,
    /// The longest period looked for, in the unit of the axis across: more than the shortest, and at most a quarter of the
    /// region.
    pub longest: f64,
    /// Where the ripple is, best a stretch with few bands, at most 65536 rows. None drawn: the whole curve.
    pub region: eventfull_step_module::tables::DrawnRegions<'i>,
    /// How much the frequency may change from the middle of the region to an end, as a share, 0 to 0.8. With more than 0 the
    /// search takes up to 5 s on a long region. Leave it at 0 where the ripple is even.
    pub drift: f64,
    /// The highest power of the smooth curve beneath the ripple. Not set: it follows from the longest period.
    pub trend: Option<Fixed<Ratio, One, u8, Range<0, 20>>>,
    /// How the height of the ripple changes along the region: 0 not at all, 1 on a line, 2 on a parabola.
    pub envelope: Fixed<Ratio, One, u8, Range<0, 2>>,
    /// The least amplitude taken for a ripple, in times of the noise of single rows, 0 or more. Below 1 the feet of strong
    /// bands can pass for one.
    pub least: f64,
}

impl Default for RippleSettingsOwned {
    fn default() -> Self {
        Self {
            shortest: 0.0,
            longest: 0.0,
            region: DrawnRegionsOwned::default(),
            drift: 0.0,
            trend: None,
            envelope: Fixed::<_, _, u8, _>::bounded(1),
            least: 1.0,
        }
    }
}

type Own = RippleSettingsOwned;

impl Group for RippleSettingsOwned {
    const ID: &'static str = "tech.vhrd.scopewright-steps.ripple";
    const LABEL: &'static str = "Ripple";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::ripple::RippleSettings);

    fn check(&self) -> Result<(), Field> {
        // 0 is a period not given yet: the step asks for it
        for (field, given) in [("shortest", self.shortest), ("longest", self.longest)] {
            if !given.is_finite() || given < 0.0 {
                return Err((field, format!("The period is {given}, it must be more than 0.")));
            }
        }
        if self.shortest > 0.0 && self.longest > 0.0 && self.longest <= self.shortest {
            return Err(("longest", "The longest period must be more than the shortest.".to_owned()));
        }
        // the rest does not depend on the region and the periods
        let any = Region::new(0.0, 8.0).and_then(|region| Method::new(region, 1.0, 2.0)).map_err(at("region"))?;
        self.rest(any).map(drop)
    }
}

impl RippleSettingsOwned {
    /// The search in `region`.
    fn method(&self, region: Region) -> Result<Method, Field> {
        for (field, given) in [("shortest", self.shortest), ("longest", self.longest)] {
            if given <= 0.0 {
                return Err((
                    field,
                    format!("Give the {field} period of the ripple. Read it off the plot, from one top to the next."),
                ));
            }
        }
        self.rest(Method::new(region, self.shortest, self.longest).map_err(by_period)?)
    }

    fn rest(&self, method: Method) -> Result<Method, Field> {
        let method = method.drift(self.drift).map_err(at("drift"))?;
        let method = match self.trend {
            Some(degree) => method.trend(usize::from(degree.get())).map_err(at("trend"))?,
            None => method,
        };
        let method = method.envelope(usize::from(self.envelope.get())).map_err(at("envelope"))?;
        method.least(self.least).map_err(at("least"))
    }
}

/// The field of the period that `error` is about.
fn by_period(error: CurveError) -> Field {
    let field = match error {
        CurveError::Setting { name: "the shortest period", .. } => "shortest",
        _ => "longest",
    };
    (field, sentence(error))
}

/// The step.
pub(crate) struct Unripple;

impl Step for Unripple {
    fn info(&self) -> StepInfoOwned {
        StepInfoOwned {
            id: "ripple".into(),
            label: "Take a ripple away".into(),
            about: "Finds a wave of one period, such as interference in optics makes, and takes it away. It misleads where bands \
                    stand at even distances through the whole region: they are a ripple by every measure."
                .into(),
            menu: "Clean".into(),
            settings: vec![Own::ID.into()],
            inputs: vec![curve_in()],
            drawn: vec![drawn::<Own>("region", DrawnAs::Regions, 1)],
        }
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let (across, values) = columns(request)?;
        let own: Own = settings(&request.settings)?;
        // without a region the periods are held against the whole curve, whose length only the rows tell
        let any = Region::new(0.0, f64::MAX).map_err(|error| refused(VALUES, error))?;
        let within = region::<Own>("region", &own.region, &across)?.unwrap_or(any);
        own.method(within).map_err(refuse::<Own>)?;
        Ok(PlanOwned {
            tables: vec![taken_away("Without ripple", values, "ripple")],
            notes: vec![],
        })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let (across, values) = columns(&request)?;
            let own: Own = settings(&request.settings)?;
            let line = Line::read(&mut desk).await?;
            let curve = line.curve()?;
            let within = match region::<Own>("region", &own.region, &across)? {
                Some(region) => region,
                None => whole(&line)?,
            };
            let method = own.method(within).map_err(refuse::<Own>)?;
            let run = remove_ripple_in_turns(&curve, &method);
            let made = turns(&mut desk, run, [0.0, 1.0]).await.map_err(unfit_for)?;
            let findings = findings(&own, made.found.as_ref(), &across, &values);
            let rows = [made.y, made.removed].map(|values| CellsOwned::numbers(line.as_rows(values)));
            desk.give(0, rows.into()).await;
            Ok(findings)
        })
    }
}

/// From the first place to the last.
fn whole(line: &Line) -> StepResult<Region> {
    let ends = line.ends().filter(|(first, last)| last > first);
    let (first, last) = ends.ok_or_else(|| refused(VALUES, "the curve has too few rows for a ripple"))?;
    Region::new(first, last).map_err(|error| refused(VALUES, error))
}

/// Why the search did not start: the periods do not suit the rows, or the rows are too few.
fn unfit_for(error: CurveError) -> JobErrorOwned {
    match error {
        CurveError::Setting { .. } => refuse::<Own>(by_period(error)),
        CurveError::TooMany { what: "periods to try", .. } => refuse::<Own>((
            "shortest",
            format!("{} Bring the two periods nearer to each other, or allow less drift.", sentence(error)),
        )),
        other => refused(VALUES, other),
    }
}

/// What was found, in numbers and in words.
fn findings(own: &Own, found: Option<&Ripple>, across: &ColumnOwned, values: &ColumnOwned) -> FindingsOwned {
    let Some(ripple) = found else {
        return FindingsOwned { notes: vec![nothing(own, across)], ..FindingsOwned::default() };
    };
    let text = format!(
        "A ripple with a period of {} and a mean amplitude of {} was taken away. {} % of its periods show it.",
        with_unit(ripple.period, &across.unit),
        with_unit(ripple.amplitude, &values.unit),
        digits((ripple.seen * 100.0).round()),
    );
    FindingsOwned {
        figures: figures(own, ripple, across, values),
        notes: vec![told(text)],
        ..FindingsOwned::default()
    }
}

fn nothing(own: &Own, across: &ColumnOwned) -> NoteOwned {
    let (shortest, longest) = (digits(own.shortest), with_unit(own.longest, &across.unit));
    let advice = if own.drift > 0.0 {
        ""
    } else {
        " Allow some drift where its period changes along the curve."
    };
    told(format!(
        "No ripple with a period from {shortest} to {longest} was found, and nothing was taken away.{advice}"
    ))
}

fn figures(own: &Own, ripple: &Ripple, across: &ColumnOwned, values: &ColumnOwned) -> Vec<FigureOwned> {
    let one = |name: &str, unit: &str, number| figure(name, unit, Place::Table(0), measure(number, None));
    let [low, high] = ripple.period_at_ends;
    let ends = [("Period at the lower end", low), ("Period at the upper end", high)];
    let [first, last] = ripple.amplitude_at_ends;
    let mut figures = vec![one("Period", &across.unit, ripple.period)];
    // without drift all three are the same
    if own.drift > 0.0 {
        figures.extend(ends.map(|(name, number)| one(name, &across.unit, number)));
    }
    figures.extend([
        one("Mean amplitude", &values.unit, ripple.amplitude),
        one("Amplitude at the lower end", &values.unit, first),
        one("Amplitude at the upper end", &values.unit, last),
        one("Share of the periods that show it", "", ripple.seen),
    ]);
    figures.into_iter().flatten().collect()
}

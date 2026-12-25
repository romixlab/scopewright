//! Takes spikes away.

use crate::line::{ACROSS, Field, Line, at, columns, curve_in, refuse, taken_away, through};
use crate::words::{UNKNOWN, cut, digits, doubtful, figure, many, measure, told, with_unit};
use eventfull_curve::{Despiked, Direction, Spike, SpikeSettings as Method, remove_spikes_in_turns};
use eventfull_step_module::api::{FindingsOwned, PlanOwned, RequestOwned, StepInfoOwned};
use eventfull_step_module::tables::{CellsOwned, ColumnOwned, MarkAt, MarkOwned, NAME_MAX, NoteOwned, Place};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, settings};
use exact_units::units::Row;
use exact_units::{Count, Range};
use shrink_wrap::prelude::*;

/// The most spikes marked one by one, the highest first. The note counts them all.
const MARKED_MAX: usize = 1000;

/// Settings of the search for spikes.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq))]
pub struct SpikesSettings {
    /// The widest spike. A band must be at least one row wider at half its height to survive: with 2 rows, a band of 3
    /// rows stays and one of 2 rows goes. Take 1 where bands have few rows.
    pub width: Count<Row, u16, Range<1, 32>>,
    /// The least height of a spike in times of the noise around it, more than 0. A lower one takes noise for spikes.
    pub threshold: f64,
    /// How much of its height must be gone just beside a spike, 0.6 to 1. A lower share also takes spikes with a wide foot,
    /// and narrow bands with them.
    pub share: f64,
    /// Which way spikes point.
    pub direction: SpikeDirection,
}

/// Which way spikes point.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Eq, Default), ww_repr = unib32)]
pub enum SpikeDirection {
    /// Above the curve, as cosmic rays on a detector are.
    #[default]
    Up,
    /// Below the curve.
    Down,
    /// Both.
    Both,
}

impl Default for SpikesSettings {
    fn default() -> Self {
        Self {
            width: Count::<_, u16, _>::bounded(2),
            threshold: 8.0,
            share: 0.7,
            direction: SpikeDirection::Up,
        }
    }
}

impl Group for SpikesSettings {
    const ID: &'static str = "tech.vhrd.scopewright-steps.spikes";
    const LABEL: &'static str = "Spikes";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::spikes::SpikesSettings);

    fn check(&self) -> Result<(), Field> {
        self.method().map(drop)
    }
}

impl SpikesSettings {
    fn method(&self) -> Result<Method, Field> {
        let direction = match self.direction {
            SpikeDirection::Up => Direction::Up,
            SpikeDirection::Down => Direction::Down,
            SpikeDirection::Both => Direction::Both,
            SpikeDirection::Unknown(_) => return Err(("direction", UNKNOWN.to_owned())),
        };
        let method = Method::default().width(usize::from(self.width.get())).map_err(at("width"))?;
        let method = method.threshold(self.threshold).map_err(at("threshold"))?;
        Ok(method.share(self.share).map_err(at("share"))?.direction(direction))
    }
}

/// The step.
pub(crate) struct Spikes;

impl Step for Spikes {
    fn info(&self) -> StepInfoOwned {
        StepInfoOwned {
            id: "spikes".into(),
            label: "Take spikes away".into(),
            about: "Replaces a few rows far above their neighbours, such as cosmic rays, by a straight line. It misleads where a \
                    band is as narrow as a spike: the band goes too. Read the list of spikes before you rely on the result."
                .into(),
            menu: "Clean".into(),
            settings: vec![SpikesSettings::ID.into()],
            inputs: vec![curve_in()],
            drawn: vec![],
        }
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let (_, values) = columns(request)?;
        settings::<SpikesSettings>(&request.settings)?;
        Ok(PlanOwned {
            tables: vec![taken_away("Without spikes", values, "spikes")],
            notes: vec![],
        })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let (across, values) = columns(&request)?;
            let own: SpikesSettings = settings(&request.settings)?;
            let method = own.method().map_err(refuse::<SpikesSettings>)?;
            let line = Line::read(&mut desk).await?;
            let made = through(&mut desk, remove_spikes_in_turns(&line.curve()?, &method)).await?;
            let findings = findings(&own, &made, &across, &values);
            let rows = [made.y, made.removed].map(|values| CellsOwned::numbers(line.as_rows(values)));
            desk.give(0, rows.into()).await;
            Ok(findings)
        })
    }
}

/// A mark and a figure for each of the highest spikes, and what they are worth in words.
fn findings(own: &SpikesSettings, made: &Despiked, across: &ColumnOwned, values: &ColumnOwned) -> FindingsOwned {
    let mut highest: Vec<&Spike> = made.spikes.iter().collect();
    highest.sort_by(|a, b| b.height.abs().total_cmp(&a.height.abs()));
    highest.truncate(MARKED_MAX);
    highest.sort_by(|a, b| a.x.total_cmp(&b.x));
    let mark = |spike: &&Spike| MarkOwned {
        across: ACROSS,
        name: cut(&format!("Spike, height {}", with_unit(spike.height, &values.unit)), NAME_MAX).to_owned(),
        at: MarkAt::Point(spike.x),
    };
    let height = |spike: &&Spike| {
        let name = format!("Height of the spike at {}", with_unit(spike.x, &across.unit));
        figure(name, &values.unit, Place::Table(0), measure(spike.height, None))
    };
    FindingsOwned {
        marks: highest.iter().map(mark).collect(),
        figures: highest.iter().filter_map(height).collect(),
        notes: notes(own, made, values),
        ..FindingsOwned::default()
    }
}

fn notes(own: &SpikesSettings, made: &Despiked, values: &ColumnOwned) -> Vec<NoteOwned> {
    let noise = format!(
        "The noise of the whole curve is {}, from the scatter of neighbouring rows.",
        with_unit(made.noise, &values.unit)
    );
    if made.spikes.is_empty() {
        let height = digits(own.threshold);
        return vec![told(format!(
            "No spike was found: nothing this narrow stands out by {height} times the noise. {noise}"
        ))];
    }
    let survives = many(usize::from(own.width.get()) + 1, "row");
    let mut notes = vec![
        told(format!("{} replaced by a straight line. {noise}", taken(made.spikes.len()))),
        doubtful(format!(
            "A band less than {survives} wide at half its height looks the same as a spike and is taken away with them. Only a \
             second measurement tells the two apart."
        )),
    ];
    if made.spikes.len() > MARKED_MAX {
        notes.push(told(format!("Only the {MARKED_MAX} highest are marked.")));
    }
    notes
}

fn taken(spikes: usize) -> String {
    format!("{} {}", many(spikes, "spike"), if spikes == 1 { "was" } else { "were" })
}

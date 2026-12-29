//! Scales that make curves equally high, and shifts that stack them.

use crate::curves::{Lift, Which};
use crate::laid::{Laid, LaidCurve};
use eventfull_dataset::DatasetError;
use eventfull_dataset_view::Side;

/// The room between two curves that are stacked, as a share of the highest one.
const GAP: f64 = 0.05;

/// What is done to all curves at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Scales that bring the highest points of the curves of an axis to one height.
    SameHeight,
    /// Shifts that put the curves of an axis one above the other. Their scales stay.
    Stack,
}

/// How the curves are lifted then.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Leveled {
    /// The curves that change, each with its new lift.
    pub lifts: Vec<(Which, Lift)>,
    /// The names of those that can't be scaled, as they have no value above 0.
    pub stays: Vec<String>,
}

/// The least and the greatest value of a curve, in the unit of its axis.
struct Extent<'a> {
    curve: &'a LaidCurve,
    /// From the unit of the column into that of the axis.
    by: f64,
    least: f64,
    most: f64,
}

impl Laid {
    /// The lifts that `level` gives the curves, those of each axis among themselves. It may wait for a disk.
    ///
    /// A column that also lies across, and one without a value, keep what they have.
    pub fn level(&self, level: Level) -> Result<Leveled, DatasetError> {
        let mut leveled = Leveled::default();
        for side in [Side::Left, Side::Right] {
            let extents = self.extents(side)?;
            match level {
                Level::SameHeight => same_height(&extents, &mut leveled),
                Level::Stack => stack(&extents, &mut leveled),
            }
        }
        Ok(leveled)
    }

    fn extents(&self, side: Side) -> Result<Vec<Extent<'_>>, DatasetError> {
        let mut extents = Vec::new();
        let here = self.curves.iter().filter(|curve| curve.side == side);
        let unit = here.clone().next().map(|first| first.unit.clone()).unwrap_or_default();
        for curve in here {
            let Some(table) = self.tables.get(curve.table).filter(|table| table.across.as_ref() != Some(&curve.column)) else {
                continue;
            };
            let facts = table.plain.facts(table.plain.columns().find_number(&curve.column)?)?;
            if let (Some(by), Some(least), Some(most)) = (curve.unit.factor_to(&unit), facts.least, facts.most) {
                extents.push(Extent { curve, by, least: least * by, most: most * by });
            }
        }
        Ok(extents)
    }
}

fn same_height(extents: &[Extent<'_>], leveled: &mut Leveled) {
    let highest = extents.iter().map(|extent| extent.most).fold(0.0, f64::max);
    for Extent { curve, most, .. } in extents {
        let lift = Lift::new(highest / most, 0.0).filter(|_| *most > 0.0);
        if lift.is_none() {
            leveled.stays.push(curve.key.clone());
        }
        leveled.lifts.push((curve.which(), lift.unwrap_or_default()));
    }
}

fn stack(extents: &[Extent<'_>], leveled: &mut Leveled) {
    let scaled = |extent: &Extent<'_>| {
        let factor = extent.curve.lift.factor();
        (extent.least * factor, extent.most * factor)
    };
    let highest = extents.iter().map(scaled).map(|(least, most)| most - least).fold(0.0, f64::max);
    let gap = if highest > 0.0 { highest * GAP } else { 1.0 };
    let mut top = None;
    for extent in extents {
        let (least, most) = scaled(extent);
        let up = top.map_or(0.0, |top: f64| top + gap - least);
        top = Some(most + up);
        if let Some(lift) = Lift::new(extent.curve.lift.factor(), up / extent.by) {
            leveled.lifts.push((extent.curve.which(), lift));
        }
    }
}

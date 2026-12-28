//! A quick look at a long series: the least and the greatest sample of each part of a span.

use crate::notes::{Gap, Note};
use crate::samples::{fill_times, period};
use crate::{ProjectError, Samples};
use sw_reader::{PointAxis, Reach};
use ww_si::{Count, Nanos};

/// Most points of an overview.
pub const POINTS_MAX: usize = 1 << 20;

/// The least and the greatest sample of each part of a span, a row for each channel; NaN where a part has none.
#[derive(Clone, Debug)]
pub struct Overview {
    /// When the first part starts, from the start of the run.
    pub start: Nanos<i64>,
    /// How long a part lasts.
    pub step: Nanos<f64>,
    /// The names of the rows.
    pub lanes: Vec<String>,
    /// The symbol of the unit of the numbers; empty for none.
    pub unit: String,
    /// The least sample of each part.
    pub min: Vec<Vec<f64>>,
    /// The greatest.
    pub max: Vec<Vec<f64>>,
    /// What is missing in the span; the index of a gap counts samples, not parts.
    pub gaps: Vec<Gap>,
    /// What a caller has to know of it.
    pub notes: Vec<Note>,
}

impl Overview {
    /// Writes when each part starts into `seconds`, from the start of the run, as far as it has room.
    // spirit-level: allow(exact-units-quantity) the caller's own array of plain doubles, as numpy has them
    pub fn times_into(&self, seconds: &mut [f64]) {
        fill_times(seconds.iter_mut(), Nanos::<f64>::bounded(self.start.get() as f64), self.step);
    }
}

/// The overview of `samples` in at most `points` parts, one for each sample where they are fewer.
pub(crate) fn read(samples: &Samples, points: usize) -> Result<Overview, ProjectError> {
    if points == 0 {
        return Err(ProjectError::Refused("an overview has one point at least".to_owned()));
    }
    if points > POINTS_MAX {
        return Err(ProjectError::TooMuch { what: "points", max: POINTS_MAX as u64 });
    }
    let period = period(&samples.reader).get();
    let start = samples.pieces.first().map_or(samples.origin, |piece| piece.start);
    let end = samples.pieces.last().map_or(start, |piece| piece.end);
    // the samples the span would have without a gap
    let at = |tick: i64| (tick.saturating_sub(start.0) as f64 / period.max(f64::MIN_POSITIVE)).round() as u64;
    let last = samples.pieces.last().map_or(0, |piece| at(piece.start.0).saturating_add(piece.len));
    let frames = at(end.0).max(last);
    let points = usize::try_from(frames).unwrap_or(points).min(points);
    let mut reach: Reach = vec![vec![None; points]; samples.lanes.len()];
    if points > 0 {
        for piece in &samples.pieces {
            let axis = PointAxis {
                at: at(piece.start.0),
                frames: Count::new(frames),
                points,
                samples_a_point_max: None,
            };
            samples.reader.reach(piece, axis, &samples.lanes, &mut reach)?;
        }
    }
    let row = |of: fn((f64, f64)) -> f64| -> Vec<Vec<f64>> {
        let line = |line: &Vec<Option<(f64, f64)>>| line.iter().map(|point| point.map_or(f64::NAN, of)).collect();
        reach.iter().map(line).collect()
    };
    Ok(Overview {
        start: Nanos::new(start.0.saturating_sub(samples.origin.0)),
        step: Nanos::<f64>::bounded(frames as f64 * period / points.max(1) as f64),
        lanes: samples.lanes().to_vec(),
        unit: samples.unit().to_owned(),
        min: row(|(least, _)| least),
        max: row(|(_, most)| most),
        gaps: samples.gaps().to_vec(),
        notes: samples.notes().to_vec(),
    })
}

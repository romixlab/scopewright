//! The course of a sound over the span of its export, from the summaries the store keeps: a long one is not read through.

use super::{Layout, layout_of};
use crate::first::{bounded, first};
use crate::{OpenError, WriteError};
use eventfull_export_host::ExportError;
use sw_capture::Captures;
use sw_reader::{PointAxis, Reach};
use sw_session_api::{EXPORT_CHANNELS_MAX, EXPORT_WAVE_POINTS_MAX, ExportWaveOwned, ExportWavePoint, SeriesExportOwned};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Item;

/// Most frames read for one point where the store keeps no summary: of a longer part, its first ones.
const FRAMES_A_POINT_MAX: Count<Item, u64> = Count::new(4_096);
/// The greatest magnitude of a point.
const FULL: f64 = 127.0;

/// The course of each channel `asked` names in `captures`.
pub(crate) fn waves(
    captures: &Captures,
    asked: &SeriesExportOwned,
) -> Result<MaxLen<Vec<ExportWaveOwned>, EXPORT_CHANNELS_MAX>, WriteError> {
    let layout = layout_of(captures, asked)?;
    let points = usize::try_from(layout.frames.get()).map_or(EXPORT_WAVE_POINTS_MAX, |all| all.clamp(1, EXPORT_WAVE_POINTS_MAX));
    let mut reach: Reach = vec![vec![None; points]; layout.lanes().len()];
    for piece in &layout.pieces {
        let run = layout.runs.get(piece.run).ok_or(OpenError::NotSeries)?;
        let axis = PointAxis {
            at: piece.at,
            frames: layout.frames.get(),
            points,
            samples_a_point_max: Some(FRAMES_A_POINT_MAX),
        };
        let read = run.samples.reach(&piece.samples, axis, &layout.lanes(), &mut reach);
        read.map_err(|error| ExportError::Source(error.into()))?;
    }
    let ends = reach.iter().flatten().flatten().flat_map(|(least, most)| [least.abs(), most.abs()]);
    let largest = ends.filter(|end| end.is_finite()).fold(0.0, f64::max);
    let waves = layout.columns().into_iter().zip(&reach).map(|(channel, points)| ExportWaveOwned {
        name: bounded(&channel.name),
        points: first(points.iter().map(|point| scaled(*point, largest))),
    });
    Ok(first(waves))
}

/// `point` in steps of 1/127 of `largest`.
fn scaled(point: Option<(f64, f64)>, largest: f64) -> ExportWavePoint {
    let part = |value: f64| {
        let part = if largest > 0.0 { value / largest * FULL } else { 0.0 };
        #[expect(clippy::cast_possible_truncation, reason = "a float cast saturates, and the part is within 127")]
        let part = part.round() as i8;
        part
    };
    point.map_or_else(ExportWavePoint::default, |(least, most)| ExportWavePoint { least: part(least), most: part(most) })
}

//! The course of a sound over the span of its export, from the summaries the store keeps: a long one is not read through.

use super::{Layout, Piece, chain, doubles, layout_of};
use crate::first::{bounded, first};
use crate::{OpenError, WriteError};
use core::ops::Range;
use eventfull_export_host::ExportError;
use sw_capture::Captures;
use sw_session_api::{EXPORT_CHANNELS_MAX, EXPORT_WAVE_POINTS_MAX, ExportWaveOwned, ExportWavePoint, SeriesExportOwned};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Frame;

/// Most frames read for one point where the store keeps no summary: of a longer part, its first ones.
const FRAMES_A_POINT_MAX: Count<Frame, u64> = Count::new(4_096);
/// The greatest magnitude of a point.
const FULL: f64 = 127.0;

/// The least and the greatest sample of each part of the span, a list for each channel written.
type Reach = Vec<Vec<Option<(f64, f64)>>>;

/// The course of each channel `asked` names in `captures`.
pub(crate) fn waves(
    captures: &Captures,
    asked: &SeriesExportOwned,
) -> Result<MaxLen<Vec<ExportWaveOwned>, EXPORT_CHANNELS_MAX>, WriteError> {
    let layout = layout_of(captures, asked)?;
    let points = usize::try_from(layout.frames.get()).map_or(EXPORT_WAVE_POINTS_MAX, |all| all.clamp(1, EXPORT_WAVE_POINTS_MAX));
    let mut reach: Reach = vec![vec![None; points]; layout.lanes().len()];
    for piece in &layout.pieces {
        layout.reach_of(piece, &mut reach)?;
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

/// The points of `points` that frames `frames` of `all` lie in.
fn points_of(frames: &Range<u64>, (points, all): (usize, u64)) -> Range<usize> {
    let at = |frame: u64| {
        let point = u128::from(frame) * points as u128 / u128::from(all.max(1));
        usize::try_from(point).unwrap_or(points).min(points)
    };
    let last = at(frames.end.saturating_sub(1)).saturating_add(1).min(points);
    at(frames.start).min(last)..last
}

/// Widens point `at` of `line` to hold `least` and `most`.
fn widen(line: &mut [Option<(f64, f64)>], at: usize, (least, most): (f64, f64)) {
    if let Some(point) = line.get_mut(at).filter(|_| !least.is_nan() && !most.is_nan()) {
        *point = Some(point.map_or((least, most), |(low, high)| (low.min(least), high.max(most))));
    }
}

impl Layout {
    /// Adds what the samples of `piece` reach to `reach`.
    fn reach_of(&self, piece: &Piece, reach: &mut Reach) -> Result<(), WriteError> {
        let run = self.runs.get(piece.run).ok_or(OpenError::NotSeries)?;
        let grid = (reach.first().map_or(0, Vec::len), self.frames.get());
        let range = piece.first..piece.first.saturating_add(piece.len);
        let frame = |sample: u64| piece.at.saturating_add(sample.clamp(range.start, range.end) - range.start);
        let across = points_of(&(frame(range.start)..frame(range.end)), grid).len().max(1);
        let columns = chain(&run.held, self.track)
            .series_columns(self.track, range.clone(), across)
            .map_err(OpenError::Store)?;
        let zero = run.element.zero.map_or(0.0, |zero| {
            let (num, den) = zero.parts();
            num as f64 / den as f64 * piece.scale.to_f64()
        });
        let parts = self.parts();
        for (span, stats) in columns.spans.iter().zip(columns.stats.chunks(columns.channels.max(1))) {
            let frames = frame(span.start)..frame(span.end);
            for (lane, line) in self.lanes().into_iter().zip(reach.iter_mut()).filter(|_| !frames.is_empty()) {
                let Some(stats) = stats.get(lane / parts) else { continue };
                let (Some(least), Some(most)) = (stats.min.get(lane % parts), stats.max.get(lane % parts)) else {
                    continue;
                };
                for at in points_of(&frames, grid) {
                    widen(line, at, (least - zero, most - zero));
                }
            }
        }
        for bare in columns.uncovered {
            let bare = bare.start.max(range.start)..bare.end.min(range.end);
            self.read_reach(piece, bare, reach)?;
        }
        Ok(())
    }

    /// Adds what the samples `bare` of `piece` reach to `reach`, read from the samples themselves.
    fn read_reach(&self, piece: &Piece, bare: Range<u64>, reach: &mut Reach) -> Result<(), WriteError> {
        let (points, all) = (reach.first().map_or(0, Vec::len), self.frames.get());
        let a_point = all.div_ceil(points.max(1) as u64).max(1);
        // Values that go out scaled are scaled as they are read.
        let (factor, zero) = match (self.scaling.rounded, self.scaling.scale) {
            (false, Some(scale)) => (scale.factor_num as f64 / scale.factor_den as f64, scale.offset_num as f64 / scale.offset_den as f64),
            _ => (1.0, 0.0),
        };
        let lanes = self.lanes().len().max(1);
        let mut from = bare.start;
        while from < bare.end {
            let frame = piece.at.saturating_add(from.saturating_sub(piece.first));
            let next = from.saturating_add(a_point - frame % a_point).min(bare.end);
            let read = from..next.min(from.saturating_add(FRAMES_A_POINT_MAX.get()));
            let values = doubles(self.read(piece, read).map_err(ExportError::Source)?);
            let at = points_of(&(frame..frame.saturating_add(1)), (points, all)).start;
            for frame in values.chunks_exact(lanes) {
                for (value, line) in frame.iter().zip(reach.iter_mut()) {
                    let value = value * factor + zero;
                    widen(line, at, (value, value));
                }
            }
            from = next;
        }
        Ok(())
    }
}
